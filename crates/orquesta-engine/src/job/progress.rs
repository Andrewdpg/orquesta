//! The per-node progress of the approved plan and its pure transitions (review 11, step 7). It lives
//! in `state.json` (`store::Progress`): there are no loose marks or reconciliation on load. A done
//! node stores the fingerprint of the declaration that left it done; re-approving compares against it.

use orquesta_core::JobId;
use orquesta_domain::job::RunStage;

use crate::R;
use crate::job::persistence::{Section, with_section};
use orquesta_core::paths::OpenJob;
use orquesta_core::paths::Project;
use orquesta_domain::combination::Combination;
use std::collections::BTreeSet;
use std::path::Path;

pub(crate) use orquesta_domain::progress::*;

/// Saves the progress in its own transaction.
pub(in crate::job) fn save_alone(
    owner: &orquesta_core::Owner,
    dag: &DagState,
    t: &OpenJob,
) -> R<()> {
    with_section(owner, t.root(), t.id(), |s| {
        s.save_dag(dag);
        Ok(())
    })
}

/// The steps done according to the document on disk, plus those in flight and `extra`.
pub(super) fn started_of(
    c: &Combination,
    d: &Path,
    active: &BTreeSet<usize>,
    extra: Option<&str>,
) -> BTreeSet<String> {
    let dag = crate::store::progress_of(d).dag;
    let mut started: BTreeSet<String> = c
        .steps()
        .iter()
        .filter(|p| dag.done(&p.name))
        .map(|p| p.name.clone())
        .collect();
    for &i in active {
        if let Some(p) = c.steps().get(i) {
            started.insert(p.name.clone());
        }
    }
    if let Some(name) = extra {
        started.insert(name.to_string());
    }
    started
}

/// With the growth proposal approved, the retained dependents are dispatched again.
pub(crate) fn release_retained(s: &Section) {
    let mut state = s.dag();
    if state.retained.is_empty() {
        return;
    }
    state.retained.clear();
    s.save_dag(&state);
}

/// Clears the red baselines once they pass, or once no pending step can be blamed for them, and
/// returns the stage that matches the DAG's state: run if nothing is left to do, ready if steps remain.
pub(crate) fn reconcile_baselines(
    s: &Section,
    root: &Path,
    id: &JobId,
    green: bool,
) -> R<Option<RunStage>> {
    let mut state = s.dag();
    if state.pending_baselines.is_empty() {
        return Ok(None);
    }
    // What ran is the approved plan, not the draft the person may be editing: with the draft,
    // "all steps ran" was decided with steps nobody approved (review 11, C3.1).
    // An unreadable plan is not "nothing to reconcile": it is reported (8s).
    let combination = super::read::require_approved(root, &Project::new(root).job(id))?;
    // A pending step that is no longer in the approved plan (the person edited it) cannot hold the red:
    // a red that only such steps await is the project's, not this job's.
    let writers = state.pending_baselines.iter().any(|n| {
        combination
            .steps()
            .iter()
            .any(|p| &p.name == n && super::read::is_writer(p))
    });
    if !green && writers {
        return Ok(Some(RunStage::Halted));
    }
    state.pending_baselines.clear();
    s.save_dag(&state);
    let all = combination
        .steps()
        .iter()
        .all(|p| state.nodes.get(&p.name).map(|n| n.state) == Some(NodeState::Done));
    Ok(Some(if all { RunStage::Run } else { RunStage::Ready }))
}

/// The person added a step: the baselines of an earlier batch cannot halt the new step, which may
/// be exactly the one that fixes them. They are measured again when that step finishes.
pub(crate) fn forget_pending_baselines(s: &Section) {
    let mut state = s.dag();
    if state.pending_baselines.is_empty() {
        return;
    }
    state.pending_baselines.clear();
    s.save_dag(&state);
}

/// Leaves gate `name` of `c` approved: the scheduler does not halt on it again, and if it is
/// re-approved afterwards without changing it, it stays approved.
pub(crate) fn approve_gate(s: &Section, c: &Combination, name: &str) {
    let mut state = s.dag();
    state.meet(c, name);
    state.wait = None;
    s.save_dag(&state);
}

#[cfg(test)]
mod read_tests {
    use super::*;

    /// With the baselines green and an unreadable plan, "nothing to reconcile" is not decided (8s).
    /// Review 11, C3.1: a step added to the draft (not approved) does not change the stage that the
    /// reconciliation leaves: the approved plan decides, which is the one that ran.
    #[test]
    fn reconcile_baselines_decides_with_approved_plan_not_draft() {
        let d = tempfile::tempdir().unwrap();
        let id = JobId::new("t").unwrap();
        let t = Project::new(d.path()).job(&id);
        let approved = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: a, writes: [docs/]}\n";
        let c = crate::combination::read(d.path(), approved).unwrap();
        crate::store::test_support::edit(&t, |e| {
            e.plans
                .put(crate::store::Plan::Approved, Some(approved.into()));
            e.plans.put(
                crate::store::Plan::Draft,
                Some(format!("{approved}  - {{name: extra, harness: claude, model: m, session: new, task: b, writes: [docs/]}}\n")),
            );
            e.progress.dag.meet(&c, "author");
            e.progress.dag.pending_baselines.push("author".into());
        });
        assert_eq!(
            with_section(&orquesta_core::Owner::for_test(), d.path(), &id, |s| {
                reconcile_baselines(s, d.path(), &id, true)
            })
            .unwrap(),
            Some(RunStage::Run)
        );
    }

    #[test]
    fn red_baselines_awaited_only_by_own_folder_steps_do_not_halt() {
        let d = tempfile::tempdir().unwrap();
        let id = JobId::new("t").unwrap();
        let t = Project::new(d.path()).job(&id);
        let approved = "steps:\n  - {name: audit, harness: claude, model: m, session: new, task: a, writes: [.orquesta-audit/]}\n";
        let c = crate::combination::read(d.path(), approved).unwrap();
        crate::store::test_support::edit(&t, |e| {
            e.plans
                .put(crate::store::Plan::Approved, Some(approved.into()));
            e.progress.dag.meet(&c, "audit");
            e.progress.dag.pending_baselines.push("audit".into());
        });
        assert_eq!(
            with_section(&orquesta_core::Owner::for_test(), d.path(), &id, |s| {
                reconcile_baselines(s, d.path(), &id, false)
            })
            .unwrap(),
            Some(RunStage::Run)
        );
    }

    #[test]
    fn reconcile_baselines_with_unreadable_plan_is_error() {
        let d = tempfile::tempdir().unwrap();
        let id = JobId::new("t").unwrap();
        let t = Project::new(d.path()).job(&id);
        crate::store::test_support::edit(&t, |e| {
            e.plans
                .put(crate::store::Plan::Approved, Some("steps: [roto".into()));
            e.progress.dag.pending_baselines.push("author".into());
        });
        assert!(
            with_section(&orquesta_core::Owner::for_test(), d.path(), &id, |s| {
                reconcile_baselines(s, d.path(), &id, true)
            })
            .is_err()
        );
    }
}
