//! Control mutations of a run in progress.

use orquesta_core::JobId;
use std::path::{Path, PathBuf};

use crate::R;
use crate::job;

/// The pause request of the control of an operation in progress. It does not validate the reason:
/// the control never validated it, and `cases::Pause` does, for the CLI and the pause action.
pub fn pause(root: &Path, id: &JobId, reason: Option<&str>) -> R<PathBuf> {
    job::pause(root, id, reason)
}

pub fn stop(root: &Path, id: &JobId, reason: Option<&str>) -> R<PathBuf> {
    job::stop(root, id, reason)
}

pub fn mark_interrupted(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    reason: Option<&str>,
) -> R<()> {
    job::mark_interrupted(owner, root, id, reason)
}

pub fn clear_interruption(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    job::clear_interruption(owner, root, id)
}

pub fn clear_run_interruption(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    name: &str,
) -> R<()> {
    job::clear_run_interruption(owner, root, id, name)
}
