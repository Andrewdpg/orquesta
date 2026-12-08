//! The transaction over a job's state (`state.json`, see [`crate::store`]): a short lock to read,
//! change and write the document. It is not the operation lock (`en-curso`), which says who is running
//! the job and lives for hours.

use orquesta_core::JobId;
use orquesta_domain::decisions::Decision;
use orquesta_domain::job::Job;
#[cfg(test)]
pub(crate) use orquesta_store::FAIL_ON_CONFIRM;
pub(crate) use orquesta_store::{Confirmed, Section, exists, require_job, transaction};
use std::path::Path;

/// Runs a closure as a transaction over the job's state: if it returns `Ok`, what changed is written at
/// once; if it returns `Err`, nothing is written.
pub(crate) fn with_section<T>(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    f: impl FnOnce(&Section) -> crate::R<T>,
) -> crate::R<T> {
    transaction(owner, root, id, f)
}

/// Rereads the job, applies `f` and saves only if `f` returned `Ok`.
pub(crate) fn modify<T>(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    f: impl FnOnce(&mut Job) -> crate::R<T>,
) -> crate::R<T> {
    // It is read before creating the lock file: a job that does not exist fails without leaving a new
    // folder behind.
    let _ = super::read::load(root, id)?;
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        let r = f(&mut t)?;
        s.save_job(&t)?;
        Ok(r)
    })
}

/// Rereads `decisions.yaml`, applies `f` and saves only if `f` returned `Ok`.
pub(crate) fn modify_decisions<T>(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    f: impl FnOnce(&mut Vec<Decision>) -> crate::R<T>,
) -> crate::R<T> {
    with_section(owner, root, id, |s| {
        let mut d = s.load_decisions()?;
        let r = f(&mut d)?;
        s.save_decisions(&d)?;
        Ok(r)
    })
}

/// Tests only: leaves a job in place without going through a mutation.
#[cfg(test)]
pub(crate) fn save(owner: &orquesta_core::Owner, root: &Path, id: &JobId, t: &Job) -> crate::R<()> {
    with_section(owner, root, id, |s| Ok(s.save_job(t).map(|_| ())?))
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;

    fn job(root: &Path) -> Job {
        let t = crate::store::test_support::job_from_yaml(
            "harness: claude\nmodel: m\ntask: t\nstage: ready\nauthor_session: s\n",
        );
        save(&orquesta_core::Owner::for_test(), root, &id("t"), &t).unwrap();
        t
    }

    #[test]
    fn two_threads_modifying_distinct_fields_do_not_lose_changes() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().to_path_buf();
        job(&root);
        std::thread::scope(|s| {
            let r = &root;
            s.spawn(|| {
                for _ in 0..100 {
                    modify(&orquesta_core::Owner::for_test(), r, &id("t"), |t| {
                        t.up_to_date_unix += 1;
                        Ok(())
                    })
                    .unwrap();
                }
            });
            s.spawn(|| {
                for _ in 0..100 {
                    modify(&orquesta_core::Owner::for_test(), r, &id("t"), |t| {
                        t.self_grown += 1;
                        Ok(())
                    })
                    .unwrap();
                }
            });
        });
        let t = super::super::read::load(&root, &id("t")).unwrap();
        assert_eq!(t.up_to_date_unix, 100);
        assert_eq!(t.self_grown, 100);
    }
}
