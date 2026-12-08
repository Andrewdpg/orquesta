use super::control::mark_interrupted;
use super::operation::Operation;
use super::types::Lock;
use crate::R;
use orquesta_core::JobId;
use orquesta_core::{Discard, Discardable};
use orquesta_env::container;
use orquesta_env::origin::Origin;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the owner publishes about a job operation while it runs (`en-curso`): who, which step and since
/// when. It does not exclude: the exclusion is the owner's registry (12b-6). The flock it holds is the
/// liveness signal for whoever reads it from another process (`orquesta status`, the UI). On release it
/// empties it: a file with content and no flock belongs to an owner that died without cleaning up.
pub struct LockGuard {
    file: fs::File,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        // First it is emptied and then released: the other way around, another process could grab it in
        // the middle and end up with its record erased.
        // ignored: on release, clearing the content and the unlock are best-effort.
        self.file.set_len(0).ignore(Discard::Cleanup);
        self.file.unlock().ignore(Discard::Cleanup);
    }
}

pub(super) fn in_progress_path(root: &Path, id: &JobId) -> PathBuf {
    orquesta_core::paths::Project::new(root)
        .job(id)
        .in_progress()
}

pub(super) fn read_lock(path: &Path) -> Option<Lock> {
    serde_json::from_str(&orquesta_core::file::read_text(path).for_view()?).discard(Discard::View)
}

/// If the operation flock is taken, whatever the content looks like. It serves to decide without a race
/// when whoever asks cannot take `en-curso` (for example, a decision made under the data lock): between
/// taking the flock and writing the `Lock` there is a window in which the file is empty and
/// `in_progress` cannot say who it is.
pub(crate) fn has_operation(root: &Path, id: &JobId) -> bool {
    taken(&in_progress_path(root, id))
}

/// The live lock of a job, if there is one. The UI uses it to not offer actions that the engine is
/// going to reject. What counts is the flock, not the content: that of a dead process does not count.
pub fn in_progress(root: &Path, id: &JobId) -> Option<Lock> {
    let path = in_progress_path(root, id);
    if taken(&path) { read_lock(&path) } else { None }
}

/// The only probe of the operation lock. With `flock` there is no way to look without taking: the probe
/// takes a shared lock and releases it in the same call, before any other I/O, so that it lasts as
/// little as possible. Whoever really takes it ([`take_in_progress`]) tolerates a probe in flight.
/// That the file does not exist is "not taken". That it exists and cannot be opened or probed counts as
/// taken: [`has_operation`] decides with this answer, and the safe side is that someone is running.
fn taken(path: &Path) -> bool {
    let f = match orquesta_core::file::open_if_exists(path).discard(Discard::SafeSide) {
        Some(Some(f)) => f,
        Some(None) => return false,
        None => return true,
    };
    let free = shared_probe(&f).discard(Discard::SafeSide).is_some();
    drop(f);
    !free
}

/// The shared lock of the probe, taken and released (when the `File` is dropped) by [`taken`].
#[expect(
    clippy::disallowed_methods,
    reason = "the operation-lock probe is the only one that takes a shared lock on `in-progress`"
)]
fn shared_probe(f: &fs::File) -> Result<(), fs::TryLockError> {
    f.try_lock_shared()
}

/// How long [`take_in_progress`] waits for a probe to release before declaring the job busy. A probe
/// lasts microseconds; a real owner, minutes or hours. The margin only delays the real error.
const PROBE_WAIT: Duration = Duration::from_millis(100);

/// Tries the exclusive flock; if it is taken, retries during [`PROBE_WAIT`] in case whoever holds it
/// is only a probe. Returns the last error.
fn try_take(file: &fs::File) -> Result<(), fs::TryLockError> {
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < PROBE_WAIT => {
                std::thread::sleep(Duration::from_millis(1));
            }
            r => return r,
        }
    }
}

/// Takes the job's lock once per command. It is a flock on `en-curso`: the kernel releases it when the
/// process dies, so there is no expired lock to guess by pid nor a race when replacing it. The file is
/// never deleted: deleting it would leave another process with a flock on an inode that nobody sees
/// anymore.
pub fn take_in_progress(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    step: Operation,
    origin: &Origin,
) -> R<LockGuard> {
    let path = in_progress_path(root, id);
    let mut file = orquesta_core::file::open_lock(&path)?;
    let now = orquesta_core::now_unix();
    if let Err(e) = try_take(&file) {
        return Err(match (e, read_lock(&path)) {
            (fs::TryLockError::WouldBlock, Some(c)) => crate::job::error::Error::JobInProgress {
                id: id.to_string(),
                step: c.step,
                origin: c.origin.clone(),
                ago: orquesta_core::duration(now.saturating_sub(c.from)),
                pid: c.pid,
            }
            .into(),
            // Whoever holds it has not written who it is yet.
            (fs::TryLockError::WouldBlock, None) => {
                crate::job::error::Error::StepInProgress { id: id.to_string() }.into()
            }
            (fs::TryLockError::Error(source), _) => crate::Error::from(orquesta_core::Error::Io {
                path: path.clone(),
                source,
            }),
        });
    }
    if let Some(c) = read_lock(&path) {
        // The process died, but its agent may still be running in its container: it is stopped before
        // launching another one on top.
        let stopped = container::stop(root, &[format!("label=orquesta.job={id}")]);
        let reason = crate::job::error::Error::RunInterrupted {
            step: c.step,
            origin: c.origin.clone(),
            pid: c.pid,
            agent_stopped: crate::job::error::Stopped(stopped > 0),
        };
        // `new` may have logs but not `job.yaml` yet; there is no job to mark then.
        let reason_text = reason.to_string();
        // ignored: the requested result is returned anyway; marking the interruption does not change it.
        mark_interrupted(owner, root, id, Some(&reason_text)).ignore(Discard::Accessory);
    }
    let lock = Lock {
        pid: std::process::id(),
        origin: origin.name().to_string(),
        step,
        from: now,
    };
    let text = serde_json::to_string(&lock).map_err(|source| {
        crate::job::error::Error::LockNotSerialized {
            id: id.to_string(),
            source,
        }
    })?;
    orquesta_core::io(file.set_len(0), &path)?;
    orquesta_core::io(file.write_all(text.as_bytes()), &path)?;
    Ok(LockGuard { file })
}

/// The project's jobs whose operation was left written without a live owner (the process died): they
/// are taken and released, which is what recovers them (their agent is stopped and they are marked
/// interrupted). What has a live owner is not touched. Returns the recovered ones.
pub fn recover_without_owner(owner: &orquesta_core::Owner, root: &Path) -> Vec<String> {
    let ids = orquesta_core::file::list(orquesta_core::paths::Project::new(root).jobs())
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| JobId::new(n).discard(Discard::NotTheShape))
        });
    let mut recovered = Vec::new();
    for id in ids {
        let path = in_progress_path(root, &id);
        if read_lock(&path).is_none() || taken(&path) {
            continue;
        }
        if take_in_progress(owner, root, &id, Operation::Recover, &Origin::ui("startup"))
            .discard(Discard::Accessory)
            .is_some()
        {
            // The spaces of its runs were left without an owner: what was worth keeping had already been integrated.
            let spaces = orquesta_core::paths::Project::new(root).job(&id).space("");
            // ignored: if it is missing or not deleted, it only takes up disk.
            fs::remove_dir_all(&spaces).ignore(Discard::Cleanup);
            recovered.push(id.to_string());
        }
    }
    recovered
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use orquesta_core::paths::Project;

    /// Review 11, F3: at server startup, an operation written by a process that died is recovered; one
    /// with a live owner (another process, for example the CLI) is not touched.
    #[test]
    fn on_startup_recovers_what_was_left_ownerless_not_live() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let write = |name: &str| {
            let path = in_progress_path(root, &id(name));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let c = Lock {
                pid: 999_999_999,
                origin: "cli".into(),
                step: Operation::Run,
                from: 0,
            };
            fs::write(&path, serde_json::to_string(&c).unwrap()).unwrap();
            path
        };
        let dead = write("dead");
        let alive = write("alive");
        let f = orquesta_core::file::open_lock(&alive).unwrap();
        f.lock().unwrap();
        let space = Project::new(root).job(&id("dead")).space("01-author");
        fs::create_dir_all(&space).unwrap();
        assert_eq!(
            recover_without_owner(&orquesta_core::Owner::for_test(), root),
            ["dead"]
        );
        assert!(!space.exists(), "the space without an owner is deleted");
        assert!(read_lock(&dead).is_none(), "it was left empty");
        assert!(read_lock(&alive).is_some(), "the live one was not touched");
        assert!(recover_without_owner(&orquesta_core::Owner::for_test(), root).is_empty());
    }

    #[test]
    fn lock_says_whether_cli_or_server_took_it_and_only_counts_while_alive() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let lock = take_in_progress(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Operation::Review,
            &Origin::cli(),
        )
        .unwrap();
        let c = in_progress(root.path(), &id("t")).unwrap();
        assert_eq!(
            (c.origin.as_str(), c.step, c.pid),
            ("cli", Operation::Review, std::process::id())
        );
        drop(lock);
        assert!(in_progress(root.path(), &id("t")).is_none());

        let lock = take_in_progress(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Operation::Run,
            &Origin::ui("op"),
        )
        .unwrap();
        assert_eq!(in_progress(root.path(), &id("t")).unwrap().origin, "ui");
        drop(lock);
    }

    #[test]
    fn two_takes_on_same_job_do_not_coexist_even_in_same_process() {
        // The UI runs its operations in threads of one same process: the flock has to separate them anyway.
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(Project::new(root.path()).job(&id("t")).dir()).unwrap();
        let guard = take_in_progress(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Operation::Review,
            &Origin::cli(),
        )
        .unwrap();
        let Err(err) = take_in_progress(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Operation::Fix,
            &Origin::cli(),
        ) else {
            panic!("the second one cannot take a lock that is taken");
        };
        assert!(
            err.message(orquesta_core::Locale::En)
                .contains("`t` has review in progress"),
            "{err}"
        );
        drop(guard);
        assert_eq!(
            fs::read_to_string(in_progress_path(root.path(), &id("t"))).unwrap(),
            "",
            "left empty on release"
        );
        take_in_progress(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Operation::Fix,
            &Origin::cli(),
        )
        .unwrap();
    }

    /// Looking whether a job is in progress (each view does it) cannot make whoever takes it fail at
    /// that instant: the probe is not an operation (review 8, A1).
    #[test]
    fn probing_in_progress_does_not_fail_the_taker() {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(Project::new(root.path()).job(&id("t")).dir()).unwrap();
        drop(
            take_in_progress(
                &orquesta_core::Owner::for_test(),
                root.path(),
                &id("t"),
                Operation::Run,
                &Origin::cli(),
            )
            .unwrap(),
        );
        let stop = AtomicBool::new(false);
        let mut failures = Vec::new();
        std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(Relaxed) {
                    let _ = in_progress(root.path(), &id("t"));
                    let _ = has_operation(root.path(), &id("t"));
                }
            });
            for _ in 0..500 {
                match take_in_progress(
                    &orquesta_core::Owner::for_test(),
                    root.path(),
                    &id("t"),
                    Operation::Run,
                    &Origin::cli(),
                ) {
                    Ok(g) => drop(g),
                    Err(e) => failures.push(e.to_string()),
                }
            }
            stop.store(true, Relaxed);
        });
        assert!(
            failures.is_empty(),
            "{} of 500 takes failed with nobody running: {:?}",
            failures.len(),
            failures.first()
        );
    }

    /// An `en-curso` that exists and cannot be opened is not "nobody runs": whoever decides with
    /// `has_operation` (under the data lock) has to see the safe side (review 9, A3).
    /// Before, the probe discarded the error as accessory and answered "free".
    #[test]
    fn an_in_progress_that_cannot_be_opened_counts_as_taken() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(Project::new(root.path()).job(&id("t")).dir()).unwrap();
        drop(
            take_in_progress(
                &orquesta_core::Owner::for_test(),
                root.path(),
                &id("t"),
                Operation::Run,
                &Origin::cli(),
            )
            .unwrap(),
        );
        let path = in_progress_path(root.path(), &id("t"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        let taken = has_operation(root.path(), &id("t"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(taken, "an unreadable `en-curso` was treated as free");
    }
}
