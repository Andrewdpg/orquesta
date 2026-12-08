//! The validated step: a `StepData` that passed the reading rules.

use super::types::{RawStep, StepData};
use crate::error::R;
use serde::Serialize;

/// A step validated with the same rules as [`read`](super::read): name, paths inside the project,
/// shape, session, gates. Its only public constructor is [`Step::validate`]; there is no way to build
/// one that the reading would reject, so a combination made of `Step`s is always read again (review 8,
/// A2). It is read as [`StepData`] (`Deref`), but it is not written: without `DerefMut`, `p.nombre = …`
/// does not compile. The only changes are the ones that do not break those rules:
/// [`Step::set_dependencies`] (the graph is validated again when the combination is edited) and
/// [`Step::set_model`].
#[derive(Debug, Clone, PartialEq)]
pub struct Step(StepData);

impl std::ops::Deref for Step {
    type Target = StepData;

    fn deref(&self) -> &StepData {
        &self.0
    }
}

impl Step {
    /// Only for the validated conversion in `validacion.rs`.
    pub(super) fn already_validated(data: StepData) -> Step {
        Step(data)
    }

    /// Validates the data of a step with the reading rules. `prior` are the steps that come before it
    /// in the combination (for the references to instruments, maps, structure and `session: author`), and
    /// `roles`, the ones from the project's catalog.
    pub fn validate(data: StepData, prior: &[Step], roles: &[String]) -> R<Step> {
        let prior: Vec<RawStep> = prior.iter().map(|p| p.to_raw()).collect();
        Step::try_from((&data.to_raw(), prior.as_slice(), roles))
    }

    /// Changes the dependencies. It is not a rule of the step but of the graph, which
    /// [`Combination::edit_steps`](super::Combination::edit_steps) validates again.
    pub fn set_dependencies(&mut self, depends_on: Option<Vec<String>>) {
        self.0.depends_on = depends_on;
    }

    /// For the domain tests that build on purpose a step that the reading would reject (for example,
    /// to check that the floor rejects it too).
    #[cfg(test)]
    pub(crate) fn data_unvalidated(&mut self) -> &mut StepData {
        &mut self.0
    }

    /// Changes the model of an agent step and, if given, its harness (neither of the two has a reading
    /// rule). `false` if the step does not run an agent.
    pub fn set_model(&mut self, harness: Option<crate::harness::Harness>, model: &str) -> bool {
        match self.0.agent_mut() {
            Some(a) => {
                if let Some(harness) = harness {
                    a.harness = harness;
                }
                a.model = model.into();
                true
            }
            None => false,
        }
    }
}

impl Serialize for Step {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.0.serialize(serializer)
    }
}
