//! The actions a person can launch from the UI. Validation uses the same model as `pending`;
//! execution calls the same functions as the CLI, on a separate thread.
//!
//! One action per project at a time: the engine's operation registry (one per server) prevents
//! two UI operations on the same project, and the engine's `en-curso` lock also covers the CLI,
//! job by job.

mod action;
mod adopt_scope;
mod baselines;
mod conversion;
mod job_requests;
mod json_response;
mod new_intent;
mod operations;
mod reopen;
mod rounds;
mod scope;
mod scope_ack;
mod types;
mod validation;

pub use action::*;
pub(crate) use json_response::{operation, operations};
#[cfg(test)]
pub(crate) use operations::launch;
pub(crate) use operations::{apply_control, launch_json, root_of};
pub use types::*;

#[cfg(test)]
pub(crate) use conversion::prepare;
#[cfg(test)]
pub(crate) use operations::{resolve_origins, running_progress};

/// Extracts the label that serde does not know, to keep the "unknown action" message without
/// maintaining a list of labels again (the tag of `Action` is the only place that knows them).
/// Why it reads serde's message: serde reports an unknown tag only there. Tests
/// (`unknown_action_does_not_reach_launch`, `unknown_action_with_backticks_keeps_full_label`) pin the
/// wording, so a serde change fails them instead of degrading silently.
pub(crate) fn unknown_variant(e: &serde_json::Error) -> Option<String> {
    let message = e.to_string();
    let rest = message.split_once("unknown variant `")?.1;
    // The label may contain backticks: serde's message closes it before "`, expected one of".
    let name = rest
        .rsplit_once("`, expected one of")
        .map(|(name, _)| name)
        .or_else(|| rest.split_once('`').map(|(name, _)| name))?;
    Some(name.to_string())
}

#[cfg(test)]
mod tests;
