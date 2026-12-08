//! Baseline checks the person accepted as red for one job.

use super::lock::take_in_progress;
use super::persistence::with_section;
use super::read::load;
use crate::R;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_domain::baselines::Accepted;
use orquesta_env::origin::Origin;
use std::path::Path;

/// Accepts the red of `check` for the job: it is not run to judge it and no agent is sent to fix it.
/// The check must be declared by the project; accepting twice replaces the earlier record.
pub fn accept_base(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    check: &str,
    note: &str,
    origin: &Origin,
) -> R<()> {
    let _ = load(root, id)?;
    let declared =
        crate::baselines::read(root)?.is_some_and(|b| b.checks.iter().any(|c| c.name == check));
    if !declared {
        return Err(crate::job::error::Error::UnknownBaselineCheck {
            id: id.to_string(),
            check: check.to_string(),
        }
        .into());
    }
    let _lock = take_in_progress(owner, root, id, Operation::Accept, origin)?;
    let record = Accepted {
        check: check.to_string(),
        by: orquesta_env::origin::user().unwrap_or_else(|| "unknown".into()),
        unix: orquesta_core::now_unix(),
        note: note.trim().to_string(),
    };
    with_section(owner, root, id, |s| {
        s.with_state(|st| {
            st.accepted_bases.retain(|a| a.check != check);
            st.accepted_bases.push(record);
        });
        Ok(())
    })
}

/// Takes the acceptance back: the check is run and judged again. Revoking what is not accepted is a no-op.
pub fn revoke_base(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    check: &str,
    origin: &Origin,
) -> R<()> {
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Accept, origin)?;
    with_section(owner, root, id, |s| {
        s.with_state(|st| st.accepted_bases.retain(|a| a.check != check));
        Ok(())
    })
}

/// The red checks accepted for the job, for whoever shows them.
pub fn accepted_bases(root: &Path, id: &JobId) -> Vec<Accepted> {
    crate::store::accepted_bases_of(&orquesta_core::paths::Project::new(root).job(id).dir())
}
