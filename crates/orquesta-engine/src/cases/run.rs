//! Use cases for executing, resuming and advancing runs.

use orquesta_core::JobId;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::config;
use orquesta_env::environment::Environment;

use crate::cases::task::Task;
use crate::cases::{Error, MAX_FOCUS, MAX_MESSAGE, MAX_REASON};
use crate::job::{self, Halt, Stoppage};

fn cap_not_applied(e: impl Into<crate::Error>) -> Halt {
    Halt::Stopped(Stoppage::CostCap(Box::new(e.into())))
}

pub struct RunJob {
    pub job: JobId,
    pub parallel: Option<usize>,
    pub max_cost: Option<f64>,
    /// The reason for the request: the engine does not store it, but its length is validated.
    pub reason: Option<String>,
}

impl RunJob {
    pub fn validate(&self) -> Result<(), Error> {
        if self.parallel == Some(0) {
            return Err(Error::ParallelZero);
        }
        if let Some(m) = &self.reason
            && m.chars().count() > MAX_REASON
        {
            return Err(Error::ReasonTooLong);
        }
        Ok(())
    }

    pub fn execute(self, environment: &Environment) -> Result<Run, Halt> {
        self.validate().map_err(Halt::failure)?;
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )
        .map_err(cap_not_applied)?;
        job::clear_control(environment.owner(), &environment.root, &self.job)
            .map_err(cap_not_applied)?;
        job::run_combination(&environment.root, &self.job, self.parallel, environment)
    }
}

/// A finished review: the run and the path of the file it left.
pub struct ReviewOutcome {
    pub run: Run,
    pub path: String,
}

pub struct Review {
    pub job: JobId,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub focus: Option<Task>,
    pub seen: bool,
    pub max_cost: Option<f64>,
}

impl Review {
    pub fn validate(&self) -> Result<(), Error> {
        let Some(focus) = &self.focus else {
            return Ok(());
        };
        let text = match focus {
            Task::Request(t) | Task::Text(t) => t,
        };
        if text.trim().is_empty() {
            return Err(Error::EmptyFocus);
        }
        if text.chars().count() > MAX_FOCUS {
            return Err(Error::FocusTooLong);
        }
        Ok(())
    }

    pub fn execute(self, environment: &Environment) -> Result<ReviewOutcome, Halt> {
        self.validate().map_err(Halt::failure)?;
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        let focus = self
            .focus
            .map(|f| f.resolve(&environment.root))
            .transpose()
            .map_err(Halt::failure)?;
        let (run, path) = job::review(
            &environment.root,
            &self.job,
            self.harness,
            self.model.as_deref(),
            focus.as_deref(),
            self.seen,
            environment,
        )?;
        Ok(ReviewOutcome { run, path })
    }
}

pub struct Fix {
    pub job: JobId,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub message: Option<String>,
    pub decision: Option<String>,
    pub seen: bool,
    pub max_cost: Option<f64>,
}

impl Fix {
    pub fn validate(&self) -> Result<(), Error> {
        if let Some(d) = &self.decision
            && d.trim().is_empty()
        {
            return Err(Error::EmptyDecision);
        }
        if let Some(m) = &self.message {
            if m.trim().is_empty() {
                return Err(Error::EmptyFixMessage);
            }
            if m.chars().count() > MAX_MESSAGE {
                return Err(Error::FixMessageTooLong);
            }
        }
        Ok(())
    }

    pub fn execute(self, environment: &Environment) -> Result<Run, Halt> {
        self.validate().map_err(Halt::failure)?;
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        job::set_agent(
            environment.owner(),
            &environment.root,
            &self.job,
            self.harness,
            self.model.as_deref(),
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        job::fix(
            &environment.root,
            &self.job,
            self.message.as_deref(),
            self.decision.as_deref(),
            self.seen,
            environment,
        )
    }
}

pub struct FollowUp {
    pub job: JobId,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub message: Option<String>,
    pub seen: bool,
    pub max_cost: Option<f64>,
}

impl FollowUp {
    pub fn execute(self, environment: &Environment) -> Result<Run, Halt> {
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        job::set_agent(
            environment.owner(),
            &environment.root,
            &self.job,
            self.harness,
            self.model.as_deref(),
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        job::follow_up(
            &environment.root,
            &self.job,
            self.message.as_deref(),
            self.seen,
            environment,
        )
    }
}

pub struct CatchUp {
    pub job: JobId,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub seen: bool,
    pub max_cost: Option<f64>,
}

impl CatchUp {
    pub fn execute(self, environment: &Environment) -> Result<Run, Halt> {
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        job::set_agent(
            environment.owner(),
            &environment.root,
            &self.job,
            self.harness,
            self.model.as_deref(),
            &environment.origin,
        )
        .map_err(Halt::failure)?;
        job::catch_up(&environment.root, &self.job, self.seen, environment)
    }
}

pub struct AddStep {
    pub job: JobId,
    pub task: Task,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub max_cost: Option<f64>,
}

impl AddStep {
    pub fn execute(self, environment: &Environment) -> Result<(), Halt> {
        job::set_max_cost(
            environment.owner(),
            &environment.root,
            &self.job,
            self.max_cost,
            &environment.origin,
        )?;
        let (harness, model) = config::resolve(self.harness, self.model.as_deref())?;
        let task = self.task.resolve_task(&environment.root)?;
        job::add_step(
            &environment.root,
            &self.job,
            &task,
            harness,
            &model,
            environment,
        )
    }
}
