use super::approval::combination_changed;
use super::control::{Control, parallel_cap, pause_file, stop_path};
use super::dag_run;
use super::lock::take_in_progress;
use super::persistence::modify;
use super::read::load;
use super::read::read_approved;
use super::types::{CombinationChanged, Halt};
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_domain::job::RunStage;
#[cfg(test)]
use std::fs;

use crate::R;
use crate::baselines;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::roles;
use orquesta_domain::run::Run;
use orquesta_env::environment::Environment;
use std::path::Path;

/// Runs the approved combination, alone, until the end or until something halts it. Every plan goes
/// through the DAG scheduler: a chain without `depends_on` is the linear case. `parallel` limits how
/// many agents of a fan-out run at once (see `parallel_cap`).
pub fn run_combination(
    root: &Path,
    id: &JobId,
    parallel: Option<usize>,
    environment: &Environment,
) -> Result<Run, Halt> {
    // It is read before the lock only to keep the error of a job that does not exist; the state
    // passed to the run is read again already under the lock, so as not to overwrite what another
    // process has archived or changed in the meantime.
    let _ = load(root, id)?;
    let _lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::Run,
        &environment.origin,
    )?;
    let t = load(root, id)?;
    // An archived job does not run: the mark hides it from the lists and a decision about it reopens
    // it. Running or resuming it would skip it without the person seeing it.
    if t.archived {
        return Err(crate::job::error::Error::JobArchived { id: id.to_string() }.into());
    }
    // Editing the combination after a complete run has to ask for approval again. In `ready`, `halted`
    // and `paused` it is also checked: the cursor may be at the end and the loop would not see the
    // change, and if reapproving saved the state but did not manage to write the approval, neither.
    // A closed one is not reopened and one waiting keeps waiting: there the usual stage control applies.
    if t.stage().running() && combination_changed(root, id)? {
        return Err(changed(environment.owner(), root, id)?);
    }
    if t.allows(&orquesta_domain::verb::Verb::Run)
        .discard(Discard::NotTheShape)
        .is_none()
    {
        let e = t.stage().name().to_string();
        return Err(crate::job::error::Error::RunInStage {
            id: id.to_string(),
            stage: e,
        }
        .into());
    }
    let control = Control {
        cap: parallel_cap(root, parallel)?,
        pause_file: pause_file(root, id),
        stop: stop_path(root, id),
    };
    // The control requests of the previous run are cleared by the caller **before** publishing this
    // operation; deleting them here would lose a just-requested pause/stop.
    // An unreadable `baselines.yaml` is detected before spending on the agents.
    baselines::read(root)?;
    let catalog: Vec<roles::Role> = orquesta_env::roles::catalog(root)?
        .roles()
        .cloned()
        .collect();
    let mut total = Run::default();
    loop {
        // A run can last hours: what is decided on each turn is reread from disk, not from the copy
        // that was loaded at the start.
        let t = load(root, id)?;
        // A growth may have written the approved one; if the person edited in the meantime, their edit
        // wins and the job goes back to proposal instead of overwriting it with the old plan.
        if combination_changed(root, id)? {
            return Err(changed(environment.owner(), root, id)?);
        }
        let ta = Project::new(root).job(id);
        let approved = crate::store::plan(&ta, crate::store::Plan::Approved)?
            .ok_or_else(|| crate::job::error::Error::NoApproved { id: id.to_string() })?
            .into_bytes();
        let c = crate::combination::read(root, &String::from_utf8_lossy(&approved))?;
        let dag_env = dag_run::DagEnv {
            root,
            id,
            c: &c,
            approved: &approved,
            control: &control,
            catalog: &catalog,
            environment,
        };
        // The runner never approves or closes: a job approved or closed does not run.
        RunStage::try_from(t.stage()).map_err(|stage| {
            crate::job::error::Error::StageDisallows {
                step: orquesta_domain::verb::Verb::Run.cycle_name().to_string(),
                id: id.to_string(),
                stage: stage.name().to_string(),
            }
        })?;
        match dag_run::run_dag(environment.owner(), &dag_env, &mut total) {
            Ok(true) => continue,
            Ok(false) => return Ok(total),
            Err(f) => return Err(f),
        }
    }
}

fn changed(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<Halt> {
    // Only the stage changes, on the reread document: it does not overwrite an external field (for
    // example `max_cost` or `archived`).
    modify(owner, root, id, |t| {
        t.propose();
        Ok(())
    })?;
    let cause = match read_approved(root, &Project::new(root).job(id)).discard(Discard::Accessory) {
        Some(Some(_)) => CombinationChanged::Changed { id: id.to_string() },
        Some(None) => CombinationChanged::Absent { id: id.to_string() },
        None => CombinationChanged::Unreadable { id: id.to_string() },
    };
    Ok(Halt::combination_changed(cause))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_does_not_overwrite_field_runner_does_not_own() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let id = &JobId::new("x").unwrap();
        let dir = Project::new(root).job(id).dir();
        fs::create_dir_all(&dir).unwrap();
        let ta = Project::new(root).job(id);
        let yaml = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: \"\"\n";
        crate::store::test_support::write_old(&ta, "job.yaml", yaml);
        // Another process adds `max_cost` after the run read the job.
        let external = format!("{yaml}max_cost: 9.5\n");
        crate::store::test_support::write_old(&ta, "job.yaml", &external);

        assert!(matches!(
            changed(&orquesta_core::Owner::for_test(), root, id).unwrap(),
            Halt::Stopped(crate::job::Stoppage::CombinationChanged(_))
        ));
        let saved_entry = crate::store::test_support::job_yaml(&ta);
        assert!(saved_entry.contains("max_cost: 9.5"), "{saved_entry}");
        assert!(saved_entry.contains("stage: proposal"), "{saved_entry}");
    }
}
