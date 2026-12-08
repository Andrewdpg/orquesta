//! A job's combination: proposing it from a file.

use super::read;
use crate::cli::Edit;
use crate::error::R;
use orquesta_engine::job;
use std::path::Path;

/// The new plan: the one from the `@archivo`, or what the person left in the editor. `None` if it did not change.
pub(crate) fn edited_text(root: &Path, a: &Edit) -> R<Option<String>> {
    if let Some(file) = &a.file {
        return read(
            file.strip_prefix('@').unwrap_or(file),
            crate::error::Readable::Plan,
        )
        .map(Some);
    }
    let id = job::verify_id(&a.job)?;
    let current = job::queries::plan_text(root, &id, "combination.yaml")?.unwrap_or_default();
    let new = orquesta_env::editor::edit(&current, ".yaml")?;
    Ok((new != current).then_some(new))
}
