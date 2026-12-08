//! What a change of the job's scope does to the steps already done.

use super::lock::take_in_progress;
use super::persistence::with_section;
use super::read::load;
use crate::R;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_env::origin::Origin;
use std::path::Path;

/// The agent steps already done under an older scope than the current one. They are the ones whose
/// report may cover what the scope now leaves out: the person can redo them or keep them as they are.
/// A step done before any scope existed runs under revision 0, so it is affected by the first scope.
pub fn affected_steps(root: &Path, id: &JobId) -> R<Vec<String>> {
    let job = load(root, id)?;
    if job.scope.revision == 0 {
        return Ok(Vec::new());
    }
    let paths = Project::new(root).job(id);
    let Some(text) = crate::store::plan(&paths, crate::store::Plan::Approved)? else {
        return Ok(Vec::new());
    };
    let plan = crate::combination::read(root, &text)?;
    let progress = crate::store::progress_of(&paths.dir());
    Ok(plan
        .steps()
        .iter()
        .filter(|s| s.agent().is_some())
        .filter(|s| {
            progress
                .dag
                .nodes
                .get(&s.name)
                .is_some_and(|n| n.state == orquesta_domain::progress::NodeState::Done)
        })
        .filter(|s| {
            progress.scope_revisions.get(&s.name).copied().unwrap_or(0) < job.scope.revision
        })
        .map(|s| s.name.clone())
        .collect())
}

/// Keeps the listed steps as they are under the job's current scope: each one that is affected now
/// records the current revision, so it is no longer affected. Steps that are not affected are ignored.
pub fn ack_scope(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    steps: &[String],
    origin: &Origin,
) -> R<()> {
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Scope, origin)?;
    let affected = affected_steps(root, id)?;
    with_section(owner, root, id, |s| {
        let revision = s.load_job()?.scope.revision;
        s.progress(|p| {
            for step in steps.iter().filter(|step| affected.contains(step)) {
                p.scope_revisions.insert(step.clone(), revision);
            }
        });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_done_under_an_older_scope_is_affected_until_it_reruns() {
        let d = tempfile::tempdir().unwrap();
        let id = JobId::new("t").unwrap();
        let t = Project::new(d.path()).job(&id);
        let plan = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: a, writes: [docs/]}\n";
        let c = crate::combination::read(d.path(), plan).unwrap();
        let mut job = orquesta_domain::job::Job::new(
            orquesta_domain::harness::Harness::Claude,
            "m".into(),
            "task".into(),
            String::new(),
            orquesta_domain::job::RunStage::Run,
        );
        let owner = orquesta_core::Owner::for_test();
        crate::job::persistence::save(&owner, d.path(), &id, &job).unwrap();
        crate::store::test_support::edit(&t, |e| {
            e.plans.put(crate::store::Plan::Approved, Some(plan.into()));
            e.progress.dag.meet(&c, "author");
        });
        assert!(
            affected_steps(d.path(), &id).unwrap().is_empty(),
            "no scope yet"
        );
        job.scope = job.scope.changed(&["docs".into()], &[], &[]).unwrap();
        crate::job::persistence::save(&owner, d.path(), &id, &job).unwrap();
        assert_eq!(affected_steps(d.path(), &id).unwrap(), ["author"]);
        crate::store::test_support::edit(&t, |e| {
            e.progress.scope_revisions.insert("author".into(), 1);
        });
        assert!(affected_steps(d.path(), &id).unwrap().is_empty());
    }

    #[test]
    fn acknowledged_steps_are_no_longer_affected_and_others_are_ignored() {
        let d = tempfile::tempdir().unwrap();
        let id = JobId::new("t").unwrap();
        let t = Project::new(d.path()).job(&id);
        let plan = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: a, writes: [docs/]}\n";
        let c = crate::combination::read(d.path(), plan).unwrap();
        let mut job = orquesta_domain::job::Job::new(
            orquesta_domain::harness::Harness::Claude,
            "m".into(),
            "task".into(),
            String::new(),
            orquesta_domain::job::RunStage::Run,
        );
        let owner = orquesta_core::Owner::for_test();
        crate::job::persistence::save(&owner, d.path(), &id, &job).unwrap();
        crate::store::test_support::edit(&t, |e| {
            e.plans.put(crate::store::Plan::Approved, Some(plan.into()));
            e.progress.dag.meet(&c, "author");
        });
        job.scope = job.scope.changed(&["docs".into()], &[], &[]).unwrap();
        crate::job::persistence::save(&owner, d.path(), &id, &job).unwrap();
        assert_eq!(affected_steps(d.path(), &id).unwrap(), ["author"]);
        let origin = Origin::cli();
        ack_scope(&owner, d.path(), &id, &["unknown".into()], &origin).unwrap();
        assert_eq!(affected_steps(d.path(), &id).unwrap(), ["author"]);
        ack_scope(&owner, d.path(), &id, &["author".into()], &origin).unwrap();
        assert!(affected_steps(d.path(), &id).unwrap().is_empty());
    }
}
