//! The engine's use cases: each one exposes `execute(self, &Environment)`.

pub mod control;
pub mod error;

mod approval;
mod check;
mod cycle;
mod decisions;
mod new;
mod plan;
mod preparation;
mod project;
mod run;
mod task;

pub use approval::{Approve, Reject};
pub use check::{AcceptBase, CheckBaselines, Rounds};
pub use cycle::{Archive, Close, Open, Pause, Reopen};
pub use decisions::{Decide, ResearchQuestion};
pub use error::Error;
pub use new::{Degraded, Failure, NewJob, NewJobOutcome, Shape};
pub use plan::{EditDependencies, EditMap, EditModels, EditPlan, Propose};
pub use preparation::{
    AcceptPreparation, PreparePropose, PrepareTest, RecreateService, SavePreparation,
};
pub use project::{
    AckScope, AdoptScope, ArchiveProject, CreateProject, CreateWorktree, Link, Module, SetScope,
    WorktreeCreated, resolve_origins,
};
pub use run::{AddStep, CatchUp, Fix, FollowUp, Review, ReviewOutcome, RunJob};
pub use task::{ReadScope, Task, read_task};

/// The maximum length of a task read from an `@file` of the project by the server. The one written
/// in the request is bounded by the body cap of each transport. It is a limit of the edge, not of the
/// task: the CLI sends longer tasks through the socket.
pub const MAX_TASK: usize = 200_000;

/// The rule for a task, for any edge: it cannot be empty. HTTP checks it early to respond in the
/// request; the case requires it again over the resolved text.
pub fn validate_task(text: &str) -> Result<(), Error> {
    if text.trim().is_empty() {
        return Err(Error::EmptyTask);
    }
    Ok(())
}

/// The UI's length limit (`MAX_TASK`), with the case's error.
pub fn validate_ui_length(text: &str) -> Result<(), Error> {
    if text.chars().count() > MAX_TASK {
        return Err(Error::TaskTooLong);
    }
    Ok(())
}

/// Maximum lengths of the texts of a request. Each case validates them in `validate`.
const MAX_REASON: usize = 10_000;
const MAX_MESSAGE: usize = 10_000;
const MAX_FOCUS: usize = 200_000;
