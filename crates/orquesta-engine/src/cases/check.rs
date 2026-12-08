//! Use case for checking a job's baselines.

use orquesta_core::JobId;
use orquesta_domain::baselines::Outcome;
use orquesta_env::environment::Environment;

use crate::R;
use crate::job;

pub struct CheckBaselines {
    pub job: JobId,
}

impl CheckBaselines {
    pub fn execute(self, environment: &Environment) -> R<Outcome> {
        job::check(
            environment.owner(),
            &environment.root,
            &self.job,
            &environment.origin,
        )
    }
}

/// Grants a job more reviews once it ran out of the ones it is allowed.
pub struct Rounds {
    pub job: JobId,
    pub extra: u32,
    pub note: String,
}

impl Rounds {
    pub fn execute(self, environment: &Environment) -> R<()> {
        let (owner, root, origin) = (environment.owner(), &environment.root, &environment.origin);
        job::release_rounds(owner, root, &self.job, self.extra, &self.note, origin)
    }
}

/// Accepts (or takes back) the red of one baseline check for a job, then measures the baselines again
/// without it so a job halted by that red goes back to ready.
pub struct AcceptBase {
    pub job: JobId,
    pub check: String,
    pub note: String,
    pub revoke: bool,
}

impl AcceptBase {
    pub fn execute(self, environment: &Environment) -> R<Outcome> {
        let (owner, root, origin) = (environment.owner(), &environment.root, &environment.origin);
        if self.revoke {
            job::revoke_base(owner, root, &self.job, &self.check, origin)?;
        } else {
            job::accept_base(owner, root, &self.job, &self.check, &self.note, origin)?;
        }
        job::check(owner, root, &self.job, origin)
    }
}
