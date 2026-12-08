use super::super::lock::{LockGuard, take_in_progress};
use super::super::persistence::modify;
use super::super::read::load;
use crate::R;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_env::origin::Origin;
use std::path::Path;

/// Hides a job from the lists and pending items without deleting its history. The UI uses it to
/// clean up finished jobs; its files stay intact.
pub fn archive(owner: &orquesta_core::Owner, root: &Path, id: &JobId, origin: &Origin) -> R<()> {
    // It is read before the lock only to keep the error for a job that does not exist; the state
    // being modified is read again under the lock.
    let _ = load(root, id)?;
    let lock = take_in_progress(owner, root, id, Operation::Archive, origin)?;
    archive_under(owner, root, id, &lock)
}

/// Archives with the operation lock already taken: whoever checked something about the job under
/// that lock (for example, that the proposal is not running) archives without releasing it in between.
pub(crate) fn archive_under(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    _lock: &LockGuard,
) -> R<()> {
    modify(owner, root, id, |t| {
        if !t.archived {
            t.archived = true;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use orquesta_domain::job::Job;

    use super::*;
    use orquesta_core::paths::Project;
    use orquesta_domain::harness::Harness;
    use std::fs;

    #[test]
    fn archive_hides_job_without_deleting_it() {
        let root = tempfile::tempdir().unwrap();
        let mut t = Job::new(
            Harness::Claude,
            "m".into(),
            "t".into(),
            String::new(),
            orquesta_domain::job::RunStage::Run,
        );
        t.approve(orquesta_domain::job::Approval {
            by: "ana".into(),
            unix: 1,
            failing_baselines: None,
            unconfirmed: vec![],
        });
        t.close();
        fs::create_dir_all(Project::new(root.path()).job(&id("viejo")).dir()).unwrap();
        crate::job::persistence::save(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("viejo"),
            &t,
        )
        .unwrap();
        archive(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("viejo"),
            &Origin::cli(),
        )
        .unwrap();
        assert!(load(root.path(), &id("viejo")).unwrap().archived);
    }
}
