//! A job is the flow measured by our eval: author, reviewer with a new session, resumed
//! author that verifies and fixes, and human approval. Everything stays in
//! `.orquesta/jobs/<id>/`: `job.yaml` and one log per run (`NN-paso.jsonl` and `.err`).
//! Cost, time and rejections are derived from the logs; they are not stored separately.

pub mod error;
pub use error::Error;
mod agent;
mod approval;
mod assemble;
mod control;
mod cycle;
mod growth;
mod lock;
mod operation;
pub mod queries;
pub(crate) use progress::DagState;
mod accept;
mod dag_run;
mod divergence;
mod instructions;
mod logs;
mod map_edit;
mod measurement;
mod needs;
pub(crate) mod persistence;
mod plan;
mod prepare;
mod progress;
mod prompts;
pub(crate) use prompts::with_language;
mod questions;
mod read;
mod registry;
mod research;
mod rounds;
mod scheduler;
mod scope;
mod snapshots;
mod space;
mod step;
mod steps;
mod types;
mod verification;

pub(crate) use approval::reject;
pub use approval::waiting_step;

pub use accept::accepted_bases;
pub(crate) use accept::{accept_base, revoke_base};
pub(crate) use control::pause;
pub use control::{
    clear_control, clear_interruption, clear_run_interruption, mark_interrupted, stop,
};
pub use control::{effective_parallel, pause_file, read_interruption};
pub(crate) use cycle::normalize_context;
#[cfg(test)]
pub(crate) use cycle::reopen_under_decisions;
pub(crate) use cycle::reopen_under_decisions_in;
pub(crate) use cycle::{
    NewRequest, approve, archive, archive_under, catch_up, close, fix, follow_up, link_existing,
    new, open, reopen, review,
};
pub(crate) use cycle::{set_agent, set_max_cost, validate_max_cost};
pub use lock::LockGuard;
pub use lock::in_progress;
pub use lock::recover_without_owner;
pub use lock::take_in_progress;
pub use logs::{log_harness, log_owner, runs};
pub use map_edit::{Edited, MapEdit, MapEditing, edit_map, editing, map_digest, marked_areas};
pub use operation::Operation;
pub use orquesta_domain::job::Provenance;
pub(crate) use plan::{
    NewPlanRequest, add_step, module, new_plan, new_plan_from_text, propose, propose_from_intent,
    propose_with_module, set_scope,
};
pub(crate) use plan::{edit_dependencies, edit_models, edit_plan};
pub(crate) use prepare::{preparation_proposals, proposal_errors, propose_preparation};
pub(crate) use questions::research_question;
pub use read::approved_plan;
pub use read::verify_id;
pub use read::{load, require_approved};
pub use rounds::exhausted_text as rounds_exhausted;
pub use rounds::observations;
pub use rounds::release as release_rounds;
pub(crate) use scheduler::run_combination;
pub(crate) use scope::ack_scope;
pub use scope::affected_steps;
pub use types::{
    BaselineFailure, CombinationChanged, Element, Environment, Gate, Halt, InProgress, Lock,
    PauseCause, QuestionCause, Row, Stoppage, Which,
};
pub(crate) use verification::check;

/// The error codes of the job's modules (see [`crate::error_codes`]).
pub(crate) fn error_codes() -> Vec<(&'static str, Option<crate::Kind>)> {
    [
        error::Error::CODES,
        types::Halt::CODES,
        agent::error::Error::CODES,
        approval::error::Error::CODES,
        assemble::error::Error::CODES,
        cycle::error::Error::CODES,
        growth::error::Error::CODES,
        dag_run::error::Error::CODES,
        research::error::Error::CODES,
        plan::error::Error::CODES,
    ]
    .concat()
}
