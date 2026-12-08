use super::logs::runs;
use super::read::load;
use crate::R;
use orquesta_core::JobId;
use orquesta_core::file::write_atomic;
use orquesta_core::paths::{OpenJob, Project};
use orquesta_core::{Discard, Discardable};
use orquesta_env::config;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

/// How many agents of a fan-out run at once if nobody configures it.
pub(super) const DEFAULT_PARALLEL: usize = 4;

/// The pause request of a run: `pause` writes it from another process, and the fan-out checks it
/// before launching each agent, without cutting off those already in flight.
pub fn pause_file(root: &Path, id: &JobId) -> PathBuf {
    Project::new(root).job(id).pause_file()
}

/// The stop request: it is stronger than the pause. The server writes it and also kills the
/// containers labeled with the operation.
pub(super) fn stop_path(root: &Path, id: &JobId) -> PathBuf {
    Project::new(root).job(id).stop()
}

/// What the steps of a run share: how many agents at once, and whether anyone asked for a pause.
pub(super) struct Control {
    pub(super) cap: usize,
    pub(super) pause_file: PathBuf,
    pub(super) stop: PathBuf,
}

impl Control {
    pub(super) fn paused(&self) -> bool {
        self.pause_file.exists()
    }

    /// Stopping the current agent was requested. The cooperative pause lets it finish; this also kills
    /// the operation's containers from the server.
    pub(super) fn stopped(&self) -> bool {
        self.stop.exists()
    }
}

/// The concurrency cap: `--parallel`, then `ORQUESTA_PARALLEL`, then the global config, and if none
/// of them says so, the default. The cap is what keeps a provider with a usage limit from cutting the
/// whole run in the middle of a fan-out of twenty agents.
pub(super) fn parallel_cap(_root: &Path, request: Option<usize>) -> R<usize> {
    let valid = |n: usize, origin: &str| {
        if n == 0 {
            Err(crate::job::error::Error::ParallelCap {
                origin: origin.to_string(),
            }
            .into())
        } else {
            Ok(n)
        }
    };
    if let Some(n) = request {
        return valid(n, "--parallel");
    }
    if let Some(v) = orquesta_env::config::parallel_env() {
        let n = v
            .trim()
            .parse::<usize>()
            .map_err(|_| crate::job::error::Error::ParallelNotNumber { value: v.clone() })?;
        return valid(n, "ORQUESTA_PARALLEL");
    }
    let path = config::path()?;
    match config::parallel_in(&path)? {
        Some(n) => valid(n, "`parallel` in the global config"),
        None => Ok(DEFAULT_PARALLEL),
    }
}

/// How many agents a fan-out runs at once when the person gave no `--parallel`: what the page tells them
/// before they approve. `None` if the environment variable or the config cannot be read (the run says why).
pub fn effective_parallel(root: &Path) -> Option<usize> {
    parallel_cap(root, None).discard(Discard::View)
}

/// Records that element `element` of the fan-out of `step` was already verified with exactly this
/// request. The fingerprint ties it to the request: if the task, the area or the approach changes,
/// it is not valid.
pub(super) fn mark_done(
    owner: &orquesta_core::Owner,
    t: &OpenJob,
    step: &str,
    element: &str,
    fingerprint: u64,
) -> R<()> {
    super::persistence::with_section(owner, t.root(), t.id(), |s| {
        s.progress(|p| {
            p.elements
                .entry(step.to_string())
                .or_default()
                .insert(element.to_string(), fingerprint)
        });
        Ok(())
    })
}

pub(super) fn already_done(t: &OpenJob, step: &str, element: &str, fingerprint: u64) -> bool {
    crate::store::progress_of(&t.dir()).done_element(step, element, fingerprint)
}

/// Requests an orderly pause: the fan-out stops launching agents and finishes those already in flight.
/// What is done stays on disk with its mark, and the next run keeps it. Writing the request is all
/// that is needed: the run checks it between one agent and the next.
pub fn pause(root: &Path, id: &JobId, reason: Option<&str>) -> R<PathBuf> {
    load(root, id)?;
    let p = pause_file(root, id);
    let unix = orquesta_core::now_unix();
    let by = orquesta_env::origin::user().unwrap_or_else(|| "unknown".into());
    write_atomic(
        &p,
        &format!("{by} {unix}\n{}\n", reason.unwrap_or("").trim()),
    )?;
    Ok(p)
}

/// Requests a stop. The server also kills the labeled containers; this is what keeps the loop from
/// launching the next step if the cut arrives between two steps.
pub fn stop(root: &Path, id: &JobId, reason: Option<&str>) -> R<PathBuf> {
    load(root, id)?;
    let p = stop_path(root, id);
    let unix = orquesta_core::now_unix();
    let by = orquesta_env::origin::user().unwrap_or_else(|| "unknown".into());
    write_atomic(
        &p,
        &format!("{by} {unix}\n{}\n", reason.unwrap_or("").trim()),
    )?;
    Ok(p)
}

fn interruptions(t: &OpenJob) -> Option<crate::store::Interruptions> {
    crate::store::read(t)
        .discard(Discard::View)
        .map(|e| e.interruptions)
}

/// The job's current interruption. It is cleared when the next action is launched.
pub fn read_interruption(t: &OpenJob) -> Option<String> {
    interruptions(t)?.current.map(|i| i.reason)
}

/// The mark of one specific run. It is not cleared on resume: the cut run is still part of the
/// history, and the UI must not show it as a valid run of zero seconds.
pub fn read_run_interruption(t: &OpenJob, name: &str) -> Option<String> {
    interruptions(t)?.runs.get(name).map(|i| i.reason.clone())
}

/// Clears the mark of a run that finished well. It is not used for the historical marks of cut runs:
/// those are kept.
pub fn clear_run_interruption(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    name: &str,
) -> R<()> {
    super::persistence::with_section(owner, root, id, |s| {
        s.with_state(|e| e.interruptions.runs.remove(name));
        Ok(())
    })
}

/// The interruption mark belongs to the previous run. The UI clears it before each action; in the CLI
/// `run` clears it, and `review`/`fix`/`follow_up` keep it as a record that the previous run was cut.
pub fn clear_interruption(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    super::persistence::with_section(owner, root, id, |s| {
        s.with_state(|e| e.interruptions.current = None);
        Ok(())
    })
}

/// Clears the control requests of the previous run. It is called **before** publishing the
/// operation: if it were done afterwards, a pause/stop just requested would be lost in the race.
pub fn clear_control(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    for p in [pause_file(root, id), stop_path(root, id)] {
        orquesta_core::file::delete_if_exists(&p)?;
    }
    clear_interruption(owner, root, id)
}

/// An interruption: who asked for it, when, and the reason.
pub(super) fn interruption(reason: &str) -> crate::store::Interruption {
    crate::store::Interruption {
        by: orquesta_env::origin::user().unwrap_or_else(|| "unknown".into()),
        unix: orquesta_core::now_unix(),
        reason: reason.trim().to_string(),
    }
}

/// Marks the interruption so the UI does not show the cut run as a valid run of zero seconds. The UI
/// removes it before the next action, and so does the next `run` from the CLI. Every run that was
/// left open (including those of a fan-out) is marked; that mark survives resuming, the job's does not.
pub fn mark_interrupted(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    reason: Option<&str>,
) -> R<()> {
    load(root, id)?;
    let content = interruption(reason.unwrap_or(""));
    let open_links: Vec<String> = runs(root, id)
        .into_iter()
        .filter(|(_, c)| !c.closed)
        .map(|(n, _)| n)
        .collect();
    super::persistence::with_section(owner, root, id, |s| {
        s.with_state(|e| {
            e.interruptions.current = Some(content.clone());
            for n in open_links {
                e.interruptions.runs.insert(n, content.clone());
            }
        });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use crate::job::persistence::save;

    use orquesta_domain::harness::Harness;

    #[test]
    fn run_mark_survives_job_interruption() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "something".into(),
                "s".into(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        save(&orquesta_core::Owner::for_test(), root.path(), &id("t"), &t).unwrap();
        fs::write(
            d.join("01-first.jsonl"),
            "{\"type\":\"system\",\"subtype\":\"init\"}\n",
        )
        .unwrap();
        mark_interrupted(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Some("cut"),
        )
        .unwrap();
        assert_eq!(
            read_interruption(&Project::new(root.path()).job(&id("t"))).as_deref(),
            Some("cut")
        );
        assert_eq!(
            read_run_interruption(&Project::new(root.path()).job(&id("t")), "01-first").as_deref(),
            Some("cut")
        );
        clear_interruption(&orquesta_core::Owner::for_test(), root.path(), &id("t")).unwrap();
        assert!(read_interruption(&Project::new(root.path()).job(&id("t"))).is_none());
        assert_eq!(
            read_run_interruption(&Project::new(root.path()).job(&id("t")), "01-first").as_deref(),
            Some("cut"),
            "the cut run stays in the history"
        );
        clear_run_interruption(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            "01-first",
        )
        .unwrap();
        assert!(
            read_run_interruption(&Project::new(root.path()).job(&id("t")), "01-first").is_none()
        );
    }

    #[test]
    fn a_cap_of_zero_is_not_accepted() {
        let root = tempfile::tempdir().unwrap();
        assert!(parallel_cap(root.path(), Some(0)).is_err());
        assert_eq!(parallel_cap(root.path(), Some(3)).unwrap(), 3);
    }
}
