//! Use cases for the job lifecycle: pause, close, open, reopen, archive.

use orquesta_core::JobId;
use std::path::PathBuf;
use std::process::Command;

use orquesta_env::environment::Environment;

use crate::R;
use crate::cases::MAX_REASON;
use crate::job;

pub struct Pause {
    pub job: JobId,
    pub reason: Option<String>,
}

impl Pause {
    pub fn validate(&self) -> Result<(), crate::cases::Error> {
        if let Some(m) = &self.reason
            && m.chars().count() > MAX_REASON
        {
            return Err(crate::cases::Error::ReasonTooLong);
        }
        Ok(())
    }

    pub fn execute(self, environment: &Environment) -> R<PathBuf> {
        self.validate()?;
        job::pause(&environment.root, &self.job, self.reason.as_deref())
    }
}

pub struct Close {
    pub job: JobId,
}

impl Close {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::close(environment.owner(), &environment.root, &self.job)
    }
}

pub struct Open {
    pub job: JobId,
}

impl Open {
    /// Only reads: it builds the interactive command of the author's session. It does not ask the owner.
    pub fn execute(
        self,
        root: &std::path::Path,
        origin: &orquesta_env::origin::Origin,
    ) -> R<Command> {
        job::open(root, &self.job, origin)
    }
}

pub struct Reopen {
    pub job: JobId,
    pub reason: String,
}

impl Reopen {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::reopen(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.reason,
            &environment.origin,
        )
    }
}

pub struct Archive {
    pub job: JobId,
}

impl Archive {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::archive(
            environment.owner(),
            &environment.root,
            &self.job,
            &environment.origin,
        )
    }
}
