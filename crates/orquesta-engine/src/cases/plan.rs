//! Use cases for editing and proposing plans.

use orquesta_core::JobId;
use std::collections::BTreeMap;

use orquesta_env::environment::Environment;

use crate::R;
use crate::job;

pub struct EditModels {
    pub job: JobId,
    pub models: BTreeMap<String, String>,
}

impl EditModels {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::edit_models(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.models,
            &environment.origin,
        )
    }
}

/// Replaces the research map (areas removed, merged, added or reassigned) while it waits for approval,
/// or after it while nothing runs.
pub struct EditMap {
    pub job: JobId,
    pub map: orquesta_domain::research::Map,
    /// The person confirmed the models of an approved map that the policy marks.
    pub confirm_models: bool,
    /// The fingerprint of the map the person was looking at (`job::map_digest`).
    pub expected: String,
}

impl EditMap {
    pub fn execute(self, environment: &Environment) -> R<job::Edited> {
        job::edit_map(
            environment.owner(),
            &environment.root,
            &self.job,
            job::MapEdit {
                map: &self.map,
                confirm: self.confirm_models,
                expected: &self.expected,
            },
            &environment.origin,
        )
    }
}

pub struct EditDependencies {
    pub job: JobId,
    pub dependencies: BTreeMap<String, Vec<String>>,
}

impl EditDependencies {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::edit_dependencies(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.dependencies,
            &environment.origin,
        )
    }
}

pub struct EditPlan {
    pub job: JobId,
    pub combination: String,
}

impl EditPlan {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::edit_plan(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.combination,
            &environment.origin,
        )
    }
}

pub struct Propose {
    pub job: JobId,
    pub combination: String,
    pub module: Option<String>,
}

impl Propose {
    pub fn execute(self, environment: &Environment) -> R<()> {
        match self.module.as_deref() {
            Some(module) => Ok(job::propose_with_module(
                environment.owner(),
                &environment.root,
                &self.job,
                &self.combination,
                Some(module),
            )?),
            None => Ok(job::propose(
                environment.owner(),
                &environment.root,
                &self.job,
                &self.combination,
            )?),
        }
    }
}
