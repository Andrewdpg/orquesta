use super::super::lock::{LockGuard, has_operation, take_in_progress};
use super::super::persistence::{Section, with_section};
use super::super::read::load;
use super::super::registry::register;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_domain::job::Job;

use crate::R;
use orquesta_env::origin::Origin;
use std::path::Path;

/// A decision on an approved or closed job reopens it: the previous approval stays in the history
/// and the job goes back to `run`, ready for the person to add the fix. An archived job is also
/// unarchived.
pub fn reopen(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    reason: &str,
    origin: &Origin,
) -> R<()> {
    // It is read before the lock only to keep the error of a job that does not exist; the state
    // that is modified is read again already under the lock.
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Reopen, origin)?;
    reopen_with(owner, root, id, reason, &_lock)
}

/// `reopen` for whoever already holds the job lock: the guard is the proof that its state can be
/// read and written without another run overwriting it.
pub(crate) fn reopen_with(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    reason: &str,
    _lock: &LockGuard,
) -> R<()> {
    reopen_now(owner, root, id, reason)
}

/// Reopening under the decisions lock, without the job lock: the decision can be taken while a run
/// is alive. It only writes when the stage is approved, closed or archived. An archived job can still
/// be in an executable stage: if there is also a live run, `job.yaml` is not touched, because the
/// runner's next `save` would overwrite the reopening (Q-1: deciding does not wait for the job lock).
/// Approved or closed cannot be running.
#[cfg(test)]
pub(crate) fn reopen_under_decisions(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    reason: &str,
) -> R<()> {
    with_section(owner, root, id, |s| {
        reopen_under_decisions_in(s, root, id, reason)
    })?;
    Ok(())
}

/// Reopening under a data section already taken. It can be answered while a run is alive; it only
/// writes when the stage is approved, closed or archived. An archived job can still be in an
/// executable stage: if there is also a live run, `job.yaml` is not touched. The check of the
/// operation lock is non-blocking and happens inside the data lock: if an operation starts later, it
/// waits for the data lock and rereads the state already reopened; if it was already alive, its
/// `modify` also rereads, so it does not overwrite the reopening.
pub(crate) fn reopen_under_decisions_in(
    s: &Section,
    root: &Path,
    id: &JobId,
    reason: &str,
) -> crate::R<()> {
    let mut t = s.load_job()?;
    if t.archived && !t.stage().finished() && has_operation(root, id) {
        return Ok(());
    }
    reopen_loaded(s, reason, &mut t)
}

fn reopen_now(owner: &orquesta_core::Owner, root: &Path, id: &JobId, reason: &str) -> R<()> {
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        reopen_loaded(s, reason, &mut t)
    })?;
    Ok(())
}

fn reopen_loaded(s: &Section, reason: &str, t: &mut Job) -> crate::R<()> {
    let closed = t.archived || t.stage().finished();
    if !closed {
        return Ok(());
    }
    t.reopen();
    // The registry entry goes after `job.yaml`, which is the file that confirms the reopening.
    let confirmed = s.save_job(t)?;
    register(&confirmed, "reopened", "reopened", 0, Some(reason))
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use orquesta_domain::job::Approval;

    use super::*;
    use orquesta_core::paths::Project;
    use orquesta_domain::harness::Harness;
    use std::fs;

    #[test]
    fn reopening_an_approved_combination_returns_it_to_run() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("c1")).dir();
        fs::create_dir_all(&d).unwrap();
        let mut t = Job::new(
            Harness::Claude,
            "m".into(),
            "t".into(),
            String::new(),
            orquesta_domain::job::RunStage::Run,
        );
        t.approve(Approval {
            by: "ann".into(),
            unix: 1,
            failing_baselines: None,
            unconfirmed: vec![],
        });
        crate::job::persistence::save(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("c1"),
            &t,
        )
        .unwrap();
        crate::store::test_support::write_to(&d, orquesta_core::paths::COMBINATION, "steps: []\n");
        reopen(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("c1"),
            "x",
            &orquesta_env::origin::Origin::cli(),
        )
        .unwrap();
        let t = load(root.path(), &id("c1")).unwrap();
        assert_eq!(t.stage(), orquesta_domain::job::Stage::Run);
        assert!(t.approval().is_none());
        assert_eq!(t.previous_approvals().len(), 1);
    }
    #[test]
    fn a_just_taken_operation_still_without_lock_counts_as_in_progress() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        let d = Project::new(r).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "t".into(),
                String::new(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = true;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        crate::job::persistence::save(&orquesta_core::Owner::for_test(), r, &id("t"), &t).unwrap();
        // The flock taken while the file is still empty: `in_progress` sees no content, but the
        // operation exists.
        let p = Project::new(r).job(&id("t")).in_progress();
        let file = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&p)
            .unwrap();
        file.lock().unwrap();
        let yaml = crate::store::path(&Project::new(r).job(&id("t")));
        let before = fs::read_to_string(&yaml).unwrap();
        reopen_under_decisions(&orquesta_core::Owner::for_test(), r, &id("t"), "decision").unwrap();
        assert_eq!(
            fs::read_to_string(&yaml).unwrap(),
            before,
            "with the operation taken it is not reopened"
        );
        drop(file);
    }
}
