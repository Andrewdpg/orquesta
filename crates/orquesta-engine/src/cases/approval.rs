//! Use cases for approving and rejecting jobs.

use orquesta_core::Discardable;
use orquesta_core::JobId;
use orquesta_domain::job::Stage;
use orquesta_env::environment::Environment;
use std::path::Path;

use crate::R;
use crate::cases::{Error, MAX_REASON};
use crate::job;

pub struct Approve {
    pub job: JobId,
    pub seen: bool,
    /// The person confirmed the models of the plan that the policy marks as expensive or outside it.
    pub confirm_models: bool,
}

impl Approve {
    /// The rules that do not depend on the lock: a plan with models that require confirmation is not
    /// approved without it, whether the CLI or the UI asks for it.
    pub fn validate(&self, root: &Path) -> R<()> {
        model_confirmation(root, &self.job, self.confirm_models)
    }

    pub fn execute(self, environment: &Environment) -> R<Stage> {
        job::approve(
            environment.owner(),
            &environment.root,
            &self.job,
            self.seen,
            &environment.origin,
            || self.validate(&environment.root),
        )?;
        Ok(job::load(&environment.root, &self.job)?.stage())
    }
}

pub struct Reject {
    pub job: JobId,
    pub reason: String,
}

impl Reject {
    pub fn validate(&self) -> Result<(), Error> {
        let trimmed = self.reason.trim();
        if trimmed.is_empty() {
            return Err(Error::RejectionWithoutReason);
        }
        if trimmed.chars().count() > MAX_REASON {
            return Err(Error::ReasonTooLong);
        }
        Ok(())
    }

    pub fn execute(self, environment: &Environment) -> R<()> {
        self.validate()?;
        job::reject(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.reason,
        )
    }
}

/// What waits for approval has models that require confirmation, and the person did not confirm
/// them: the plan of a proposal, or the agents the map gives to its areas.
fn model_confirmation(root: &Path, job: &JobId, confirm_models: bool) -> crate::R<()> {
    let Some(t) = crate::job::load(root, job).discard(orquesta_core::Discard::Accessory) else {
        return Ok(());
    };
    match t.stage() {
        Stage::Proposal => plan_confirmation(root, job, confirm_models),
        Stage::Wait => map_confirmation(root, job, confirm_models),
        _ => Ok(()),
    }
}

fn plan_confirmation(root: &Path, job: &JobId, confirm_models: bool) -> crate::R<()> {
    let Some(text) = crate::store::plan(
        &orquesta_core::paths::Project::new(root).job(job),
        crate::store::Plan::Draft,
    )?
    else {
        return Ok(());
    };
    let c = crate::combination::read(root, &text)?;
    let policy = orquesta_env::models::read(root);
    if orquesta_domain::models::requires_confirmation(&policy, c.steps()) && !confirm_models {
        return Err(Error::PlanNeedsConfirmation.into());
    }
    Ok(())
}

/// The gate waits for a research map: an area whose agent the policy marks is not approved without
/// the person confirming it. A map that does not read is refused by the approval itself.
fn map_confirmation(root: &Path, job: &JobId, confirm_models: bool) -> crate::R<()> {
    let step = crate::job::waiting_step(root, job)?;
    let Some(file) = step.map_file() else {
        return Ok(());
    };
    let path = orquesta_core::paths::Project::new(root)
        .job(job)
        .output(&step.name)
        .join(file);
    let Some(text) = orquesta_core::file::read_text(&path).if_exists()? else {
        return Ok(());
    };
    let Some(map) =
        orquesta_domain::research::read_map(&text).discard(orquesta_core::Discard::Accessory)
    else {
        return Ok(());
    };
    let marked = job::marked_areas(root, &map);
    if marked.is_empty() || confirm_models {
        return Ok(());
    }
    Err(Error::MapNeedsConfirmation {
        areas: marked.join(", "),
    }
    .into())
}
