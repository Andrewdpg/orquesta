//! Use cases for preparing the run environment: image, services, baselines and recreation.
use orquesta_core::JobId;

use orquesta_domain::baselines::Outcome;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::config;
use orquesta_env::environment::Environment;
use orquesta_env::services;

use crate::R;
use crate::job::{self, Halt};
use crate::preparation;

/// Saves the project's preparation pieces. The UI offers it as its own action.
pub struct SavePreparation {
    pub save: preparation::Save,
}

impl SavePreparation {
    pub fn execute(self, environment: &Environment) -> R<()> {
        // A Dockerfile the agent proposed is built before it is accepted: the person sees the build's
        // error now, not on every later run.
        if self.save.proposal.is_some()
            && let Some(d) = self
                .save
                .dockerfile
                .as_deref()
                .filter(|d| !d.trim().is_empty())
        {
            orquesta_env::container::try_build(&environment.root, d)?;
        }
        preparation::save(
            environment.owner(),
            &environment.root,
            &self.save,
            &environment.origin,
        )
    }
}

/// Accepts the on-disk version of the `Dockerfile` and of `services.yaml` (the ones that came with
/// the repo or were edited by hand). Returns the accepted pieces with their content.
pub struct AcceptPreparation;

impl AcceptPreparation {
    pub fn execute(self, environment: &Environment) -> R<Vec<(String, String)>> {
        preparation::accept(&environment.root)
    }
}

type OnCreate = Box<dyn FnOnce(&JobId) + Send>;
type Notice = Box<dyn FnMut(orquesta_core::Text) + Send>;

pub struct PreparePropose {
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub on_create: Option<OnCreate>,
}

impl PreparePropose {
    pub fn on_create(mut self, f: impl FnOnce(&JobId) + Send + 'static) -> Self {
        self.on_create = Some(Box::new(f));
        self
    }
}

impl PreparePropose {
    pub fn execute(self, environment: &Environment) -> Result<(JobId, Run), Halt> {
        let (harness, model) = config::resolve(self.harness, self.model.as_deref())?;
        let on_create = self.on_create.unwrap_or_else(|| Box::new(|_| {}));
        job::propose_preparation(&environment.root, harness, &model, on_create, environment)
    }
}

#[derive(Default)]
pub struct PrepareTest {
    pub notify: Option<Notice>,
}

impl PrepareTest {
    pub fn with_notice(mut self, f: impl FnMut(orquesta_core::Text) + Send + 'static) -> Self {
        self.notify = Some(Box::new(f));
        self
    }
}

impl PrepareTest {
    pub fn execute(mut self, environment: &Environment) -> R<Outcome> {
        let notify = self.notify.take().unwrap_or_else(|| Box::new(|_| {}));
        let o = crate::lease::ProjectLease::take(&environment.root)?;
        preparation::probe(&o, notify, &environment.origin)
    }
}

pub struct RecreateService {
    pub service: String,
}

impl RecreateService {
    /// The recreated services.
    pub fn execute(self, environment: &Environment) -> R<Vec<String>> {
        // Recreating deletes the service's data: nobody can be running against it.
        let o = crate::lease::ProjectLease::take(&environment.root)?;
        Ok(services::recreate(o.root(), &self.service)?)
    }
}
