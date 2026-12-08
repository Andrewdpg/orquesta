use super::super::persistence::modify;
use super::super::read::require;
use orquesta_core::JobId;

use crate::R;
use orquesta_domain::verb::Verb;
use std::path::Path;

/// Closing does not delete: the folder stays as a record, and what comes next starts from the artifacts.
pub fn close(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    modify(owner, root, id, |t| {
        require(Verb::Close, t, id)?;
        t.close();
        Ok(())
    })?;
    Ok(())
}
