pub(super) mod error;

use super::persistence::{Confirmed, Section, with_section};
use super::read::{interpret_plan, require_approved};
use super::registry::{changed_lines, register};
use super::types::{Gate, Halt, Stoppage};
use crate::store::{self, Plan};
use orquesta_core::JobId;
use orquesta_domain::job::{Job, Rejection, Stage};

use super::growth;

mod computation;
use crate::R;
use computation::compute_reapproval;
use orquesta_core::file::agent;
use orquesta_core::paths::OUTPUT;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{Combination, StepKind};
use orquesta_domain::{combination, floor};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The author's session is valid only if the step it came from does not run again: if it is not in
/// force, it is repeated and its old session no longer serves for the fixes.
pub(super) fn current_author_session(c: &Combination, current: &BTreeSet<String>) -> bool {
    c.steps()
        .iter()
        .find(|p| p.is_author())
        .is_some_and(|p| current.contains(&p.name))
}

/// If the edited combination does not match the approved one, or if the approved one is missing. In a
/// job that already started, not having it is an inconsistent state (a write that failed, a file
/// deleted): it must be re-approved, neither treating the job as finished nor getting stuck.
pub(super) fn combination_changed(root: &Path, id: &JobId) -> R<bool> {
    let plans = store::read(&Project::new(root).job(id))?.plans;
    Ok(match plans.get(Plan::Approved) {
        None => true,
        Some(a) => plans.get(Plan::Draft).map_or("", String::as_str) != a,
    })
}

/// Re-approves `c`: what was done with the same declaration stays done and the rest runs again. The
/// verified elements of what runs again are deleted. The snapshots are kept unless their step is no
/// longer there: they are the base of the mutation, not a mark of "skip work". Returns the steps
/// that stay done.
pub(super) fn reapprove_progress(s: &Section, c: &Combination) -> BTreeSet<String> {
    let mut dag = s.dag();
    let current = dag.reapprove(c);
    s.save_dag(&dag);
    s.progress(|p| {
        p.elements.retain(|step, _| current.contains(step));
        p.snapshots
            .retain(|step, _| c.steps().iter().any(|q| &q.name == step));
    });
    current
}

pub(super) fn approve_combination_in<'s>(
    s: &'s Section,
    root: &Path,
    id: &JobId,
    t: &mut Job,
    close_growth: bool,
) -> crate::R<Confirmed<'s>> {
    let p = store::path(s.job()).join(Plan::Draft.name());
    let text = s
        .plan(Plan::Draft)
        .ok_or_else(|| crate::store::Error::JobNotFound {
            id: id.to_string(),
            path: p.clone(),
        })?;
    let c = crate::combination::read(root, &text).map_err(|source| {
        crate::job::error::Error::PlanUnreadable {
            path: p.clone(),
            source: Box::new(source),
        }
    })?;
    floor::check(&c).map_err(|errors| crate::job::approval::error::Error::FloorPath {
        path: p.clone(),
        errors,
    })?;
    orquesta_domain::scope::check_plan(&t.scope, &c)?;
    let proposal = s.plan(Plan::Proposal).unwrap_or_default();
    let changed = changed_lines(&proposal, &text);
    // The pending item is read before writing anything: if it is unreadable, the approval is rejected
    // without having touched the approved one or the marks, and the retry starts from the same state.
    let pending = if close_growth {
        growth::pending_in(s)
    } else {
        Vec::new()
    };
    compute_reapproval(s, &c, t);
    s.save_plan(Plan::Approved, Some(text));
    // Only the approval of the proposal closes the request. Editing, following up or fixing while
    // paused cannot delete a pending item that has not been applied yet.
    if close_growth {
        close_growth_request(s, &c, pending)?;
    }
    // The registry says "aprobada" only if `job.yaml` (the one that confirms) was already written.
    // If the process dies before, a line is missing: that is preferable to a false or duplicated line.
    let confirmed = s.save_job(t)?;
    register(
        &confirmed,
        "combination",
        if changed == 0 { "as_is" } else { "edited" },
        changed,
        None,
    )?;
    Ok(confirmed)
}

/// With the proposal approved, each growth pending item is left applied or discarded in the history;
/// afterwards the request is deleted and the retained steps are released.
fn close_growth_request(
    s: &Section,
    c: &Combination,
    pending: Vec<growth::Pending>,
) -> crate::R<()> {
    for pending in pending {
        let applied = pending
            .steps
            .iter()
            .all(|p| c.steps().iter().any(|q| q.name == p.name));
        let reason = (!applied).then(|| {
            orquesta_core::Text::new(
                "the proposal was approved without the requested steps",
                "la propuesta se aprobó sin los pasos pedidos",
            )
        });
        growth::resolve_pending_in(
            s,
            &pending,
            if applied {
                growth::HistoryOutcome::Applied
            } else {
                growth::HistoryOutcome::Discarded
            },
            reason,
        );
    }
    growth::delete_pending_in(s);
    super::progress::release_retained(s);
    Ok(())
}

/// What a step that declares `produces` leaves, in two copies: `salida-<paso>/`, which the person can
/// edit before approving, and `original-<paso>/`, against which it is compared to know whether it was edited.
pub(super) fn save_output(root: &Path, id: &JobId, p: &combination::Step) -> Result<(), Halt> {
    let paths = Project::new(root).job(id);
    let (output, original) = (paths.output(&p.name), paths.original(&p.name));
    // What a previous run of the step left does not count as this run's.
    for x in [&output, &original] {
        fs::remove_dir_all(x).ignore(Discard::Cleanup); // ignored: cleanup of previous outputs; they are rewritten anyway
    }
    for r in &p.produces {
        // The agent wrote it: it is read without following links, and its content is copied, never
        // what a link points to (review 11, R2).
        let Some(bytes) = agent::read_bytes(root, r, agent::CAP).if_exists()? else {
            return Err(Halt::Stopped(Stoppage::Gate(Gate::ProducesMissing {
                step: p.name.clone(),
                id: id.to_string(),
                path: r.clone(),
            })));
        };
        for x in [&output, &original] {
            let copy = x.join(r);
            if let Some(parent) = copy.parent() {
                orquesta_core::io(fs::create_dir_all(parent), parent)?;
            }
            orquesta_core::file::write_atomic_bytes(&copy, &bytes)?;
        }
    }
    Ok(())
}

/// The gate the job waits on and the step whose output it approves, from the approved plan.
fn waiting_gate(
    c: &Combination,
    wait: Option<&str>,
    id: &JobId,
) -> R<(combination::Step, combination::Step)> {
    let sin = || crate::job::approval::error::Error::NoWaitingGate { id: id.to_string() };
    let gate = wait
        .and_then(|e| c.steps().iter().find(|p| p.name == e))
        .ok_or_else(sin)?;
    let StepKind::Approval { approves } = &gate.kind else {
        return Err(sin().into());
    };
    let q = c
        .steps()
        .iter()
        .find(|q| &q.name == approves)
        .cloned()
        .ok_or_else(|| crate::job::approval::error::Error::NoApprovableStep {
            id: id.to_string(),
            step: approves.clone(),
        })?;
    Ok((gate.clone(), q))
}

/// The step whose output waits for approval.
pub fn waiting_step(root: &Path, id: &JobId) -> R<combination::Step> {
    let t = Project::new(root).job(id);
    let c = require_approved(root, &t)?;
    let dag = store::read(&t)?.progress.dag;
    Ok(waiting_gate(&c, dag.wait(), id)?.1)
}

/// Like [`waiting_gate`], reading the plan and the progress from the transaction.
pub(super) fn waiting_gate_in(
    s: &Section,
    root: &Path,
    id: &JobId,
) -> R<(Combination, combination::Step, combination::Step)> {
    let text = s
        .plan(Plan::Approved)
        .ok_or_else(|| crate::job::error::Error::NoApproved { id: id.to_string() })?;
    let c = interpret_plan(root, s.job(), Plan::Approved, &text)?;
    let (gate, q) = waiting_gate(&c, s.dag().wait(), id)?;
    Ok((c, gate, q))
}

pub(super) fn approve_output_in(s: &Section, root: &Path, id: &JobId, t: &mut Job) -> crate::R<()> {
    let (c, approval, q) = waiting_gate_in(s, root, id)?;
    let paths = Project::new(root).job(id);
    let (output, original, approved) = (
        paths.output(&q.name),
        paths.original(&q.name),
        paths.step_approved(&q.name),
    );
    fs::remove_dir_all(&approved).ignore(Discard::Cleanup); // ignored: cleanup of the approved copy; it does not change the result
    let mut changed = 0;
    for r in &q.produces {
        let edited = output.join(r);
        let text = orquesta_core::file::read_text(&edited).require()?;
        changed += changed_lines(
            &orquesta_core::file::read_text(original.join(r))
                .if_exists()?
                .unwrap_or_default(),
            &text,
        );
        let copy = approved.join(r);
        if let Some(parent) = copy.parent() {
            orquesta_core::io(fs::create_dir_all(parent), parent)?;
        }
        orquesta_core::file::write_atomic(&copy, &text)?;
    }
    t.remove_rejection();
    super::progress::approve_gate(s, &c, &approval.name);
    t.ready();
    // As with the combination: the registry says "aprobada" only if `job.yaml` was already written.
    let confirmed = s.save_job(t)?;
    register(
        &confirmed,
        &format!("{}{}", OUTPUT, q.name),
        if changed == 0 { "as_is" } else { "edited" },
        changed,
        None,
    )
}

pub fn reject(owner: &orquesta_core::Owner, root: &Path, id: &JobId, reason: &str) -> R<()> {
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        let (what, step) = match t.stage() {
            Stage::Proposal => ("combination".to_string(), None),
            Stage::Wait => {
                let step = waiting_gate_in(s, root, id)?.2.name.clone();
                (format!("{}{step}", OUTPUT), Some(step))
            }
            _ => {
                return Err(crate::job::approval::error::Error::RejectInStage {
                    id: id.to_string(),
                }
                .into());
            }
        };
        let unix = orquesta_core::now_unix();
        let stage = t.stage();
        t.reject(Rejection {
            reason: reason.to_string(),
            unix,
            stage,
            step,
        });
        let confirmed = s.save_job(&t)?;
        register(&confirmed, &what, "rejected", 0, Some(reason))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;

    /// Review 11, R2: a `produces` that the agent leaves as a link to a file outside is not copied
    /// to `salida-<paso>/`.
    #[test]
    fn save_output_does_not_copy_what_link_points_to() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("id_rsa");
        fs::write(&secret, "PRIVATE KEY").unwrap();
        fs::create_dir_all(root.path().join("docs")).unwrap();
        std::os::unix::fs::symlink(&secret, root.path().join("docs/output.md")).unwrap();
        let text = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/], produces: [docs/output.md]}\n";
        let c = crate::combination::read(root.path(), text).unwrap();
        assert!(save_output(root.path(), &id("t"), &c.steps()[0]).is_err());
        let copy = Project::new(root.path())
            .job(&id("t"))
            .output("a")
            .join("docs/output.md");
        assert!(
            !fs::read_to_string(&copy)
                .unwrap_or_default()
                .contains("PRIVATE")
        );
    }
    use crate::job::{approve, propose};

    #[test]
    fn an_unreadable_combination_is_error_and_not_an_edit() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        // A state that cannot be read does not count as "changed": the error has to come out.
        fs::create_dir(d.join(orquesta_core::paths::STATE)).unwrap();
        assert!(combination_changed(root.path(), &id("t")).is_err());
    }

    #[test]
    fn a_simple_dag_one_with_gate_one_with_fanout_and_one_with_instrument_are_approved() {
        let root = tempfile::tempdir().unwrap();
        let approves = |job: &str| {
            approve(
                &orquesta_core::Owner::for_test(),
                root.path(),
                &id(job),
                false,
                &orquesta_env::origin::Origin::cli(),
                || Ok(()),
            )
            .is_ok()
        };
        let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: b, writes: [docs/b/], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/], depends_on: [a, b]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            combo,
        )
        .unwrap();
        assert!(approves("t"), "a DAG of simple steps can be approved");

        let with_gate = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/a/], produces: [docs/a/output.md], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/], depends_on: [a]}\n  - {name: g, approves: a, depends_on: [a]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("u"),
            with_gate,
        )
        .unwrap();
        assert!(approves("u"), "a DAG gate can be approved");

        let with_fanout = "steps:\n  - name: idea\n    harness: claude\n    model: m\n    session: new\n    task: t\n    divergence: [generalize, change-deliverable, eliminate]\n    depends_on: []\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("v"),
            with_fanout,
        )
        .unwrap();
        assert!(approves("v"), "a fan-out DAG can be approved");

        let with_instrument = "steps:\n  - name: instrument\n    harness: claude\n    model: m\n    session: new\n    task: t\n    writes: [tests/, .orquesta-instrument/]\n    instrument: true\n    depends_on: []\n  - name: audit\n    harness: claude\n    model: m\n    session: new\n    task: REVIEW\n    shape: review\n    writes: [.orquesta-review/audit/]\n    depends_on: [instrument]\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("w"),
            with_instrument,
        )
        .unwrap();
        assert!(approves("w"), "a DAG with an instrument can be approved");
    }

    /// A combination with the given names and the same task: enough to test what repeats on
    /// re-approval without building a long YAML in each case.
    fn combo_with(names: &[&str]) -> Combination {
        let steps: String = names.iter().map(|n| format!("  - name: {n}\n    harness: claude\n    model: m\n    session: new\n    task: {n}\n    writes: [{n}/]\n")).collect();
        crate::combination::read(Path::new("."), &format!("steps:\n{steps}")).unwrap()
    }

    /// A DAG plan: `b` and `d` depend on `a`, and `c` on `b`.
    fn dag_with(task_b: &str) -> Combination {
        crate::combination::read(
            Path::new("."),
            &format!("steps:\n  - {{name: a, harness: claude, model: m, session: new, task: a, writes: [a/], depends_on: []}}\n  - {{name: b, harness: claude, model: m, session: new, task: {task_b}, writes: [b/], depends_on: [a]}}\n  - {{name: c, harness: claude, model: m, session: new, task: c, writes: [c/], depends_on: [b]}}\n  - {{name: d, harness: claude, model: m, session: new, task: d, writes: [d/], depends_on: [a]}}\n"),
        )
        .unwrap()
    }

    /// Review 11, step 7: re-approving a plan in which the declaration of a step changed leaves that
    /// step and its dependents pending, and the rest done.
    #[test]
    fn reapprove_with_changed_step_leaves_it_and_dependents_pending() {
        let old = dag_with("b");
        let mut e = crate::job::DagState::default();
        for p in old.steps() {
            e.meet(&old, &p.name);
        }
        let new = dag_with("b-edited");
        let current = e.reapprove(&new);
        assert_eq!(current, BTreeSet::from(["a".into(), "d".into()]));
        assert!(e.done("a") && e.done("d"));
        assert!(!e.done("b") && !e.done("c"));
    }

    /// The cursor after re-approving `new` with the first `cursor` steps of `old` done.
    fn cursor_after_reapproval(
        old: Option<&Combination>,
        new: &Combination,
        cursor: usize,
    ) -> usize {
        let mut e = crate::job::DagState::default();
        if let Some(v) = old {
            for p in &v.steps()[..cursor] {
                e.meet(v, &p.name);
            }
        }
        e.reapprove(new);
        e.cursor(new)
    }

    #[test]
    fn reapprove_without_previous_approved_starts_from_zero() {
        let new = combo_with(&["a", "b", "c"]);
        assert_eq!(cursor_after_reapproval(None, &new, 2), 0);
    }

    #[test]
    fn reapprove_identical_combination_keeps_cursor() {
        let old = combo_with(&["a", "b", "c"]);
        let new = combo_with(&["a", "b", "c"]);
        assert_eq!(cursor_after_reapproval(Some(&old), &new, 2), 2);
    }

    #[test]
    fn a_change_after_cursor_does_not_move_it() {
        let old = combo_with(&["a", "b", "c"]);
        let new = combo_with(&["a", "b", "c-edited"]);
        // The changed step is the next one: the cursor already points to it.
        assert_eq!(cursor_after_reapproval(Some(&old), &new, 2), 2);
    }

    #[test]
    fn a_change_before_cursor_returns_it_to_changed_step() {
        let old = combo_with(&["a", "b", "c"]);
        let new = combo_with(&["a", "b-edited", "c"]);
        assert_eq!(cursor_after_reapproval(Some(&old), &new, 2), 1);
    }

    #[test]
    fn a_step_added_at_the_end_does_not_move_cursor() {
        let old = combo_with(&["a", "b"]);
        let new = combo_with(&["a", "b", "c"]);
        assert_eq!(cursor_after_reapproval(Some(&old), &new, 2), 2);
    }

    #[test]
    fn a_shorter_combination_clamps_cursor() {
        let old = combo_with(&["a", "b", "c"]);
        let dos = combo_with(&["a", "b"]);
        assert_eq!(cursor_after_reapproval(Some(&old), &dos, 3), 2);
        let one = combo_with(&["a"]);
        assert_eq!(cursor_after_reapproval(Some(&old), &one, 2), 1);
    }

    #[test]
    fn converting_chain_to_equivalent_dag_does_not_rerun_done_work() {
        // What `grow` does when a later step has already started: it makes the chain explicit and adds steps.
        let old = combo_with(&["author", "review"]);
        let done = || {
            let mut e = crate::job::DagState::default();
            for p in old.steps() {
                e.meet(&old, &p.name);
            }
            e
        };
        let new = combo_with(&["author", "review", "investigate"])
            .edit_steps(|steps| {
                steps[0].set_dependencies(Some(vec![]));
                steps[1].set_dependencies(Some(vec!["author".into()]));
                steps[2].set_dependencies(Some(vec!["author".into()]));
                Ok(())
            })
            .unwrap();
        assert_eq!(
            done().reapprove(&new),
            BTreeSet::from(["author".into(), "review".into()])
        );
        // A dependency that really changes does re-run the step.
        let new = new
            .edit_steps(|steps| {
                steps[1].set_dependencies(Some(vec!["investigate".into()]));
                Ok(())
            })
            .unwrap();
        assert_eq!(done().reapprove(&new), BTreeSet::from(["author".into()]));
    }

    /// Snapshots are kept while their step exists (they are the base of the mutation); the verified
    /// elements, only those of a step that is still done.
    #[test]
    fn reapprove_deletes_only_what_belongs_to_missing_steps() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        let c = combo_with(&["long-map", "map"]);
        crate::store::test_support::edit_progress_in(&d, |p| {
            p.dag.meet(&c, "map");
            for step in ["map", "long-map", "old"] {
                p.elements
                    .entry(step.into())
                    .or_default()
                    .insert("judge".into(), 1);
                p.snapshots.insert(step.into(), BTreeMap::new());
            }
        });
        with_section(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            |s| {
                reapprove_progress(s, &c);
                Ok(())
            },
        )
        .unwrap();
        let p = crate::store::progress_of(&d);
        assert_eq!(p.elements.keys().collect::<Vec<_>>(), ["map"]);
        assert_eq!(p.snapshots.keys().collect::<Vec<_>>(), ["long-map", "map"]);
    }

    #[test]
    fn author_session_only_serves_if_its_step_is_still_valid() {
        // `instrument` is not the author; the first one with its own session is `author`.
        let c = crate::combination::read(
            Path::new("."),
            "steps:
  - name: instrument
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-instrument/]
    instrument: true
  - name: author
    harness: claude
    model: m
    session: new
    task: t
",
        )
        .unwrap();
        assert!(!current_author_session(&c, &BTreeSet::new()));
        let only_instrument: BTreeSet<String> = ["instrument".to_string()].into();
        assert!(!current_author_session(&c, &only_instrument));
        let with_author: BTreeSet<String> = ["instrument", "author"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(current_author_session(&c, &with_author));
    }

    /// Review 11, C2.1: approving wrote the copy, deleted marks, adjusted `state.json`, the
    /// approved one and the job in sequence. A failure when confirming left the marks deleted and the
    /// DAG adjusted with the job still in proposal. Now everything is one transaction.
    #[test]
    fn a_failure_when_confirming_approval_leaves_state_identical() {
        let root = tempfile::tempdir().unwrap();
        let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/a/]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            combo,
        )
        .unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        let snapshot = |d: &Path| {
            let mut v: Vec<(String, Vec<u8>)> = fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap())
                .filter(|e| {
                    e.file_type().unwrap().is_file()
                        && !["state.lock", "in-progress"].contains(&e.file_name().to_str().unwrap())
                })
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().into_owned(),
                        fs::read(e.path()).unwrap(),
                    )
                })
                .collect();
            v.sort();
            v
        };
        let before = snapshot(&d);
        super::super::persistence::FAIL_ON_CONFIRM.with(|f| f.set(true));
        let r = approve(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            false,
            &orquesta_env::origin::Origin::cli(),
            || Ok(()),
        );
        super::super::persistence::FAIL_ON_CONFIRM.with(|f| f.set(false));
        assert!(r.is_err(), "the injected failure has to come through");
        assert_eq!(
            snapshot(&d),
            before,
            "an approval that was not confirmed leaves nothing half-done"
        );
    }

    /// The confirmation of the models is the caller's rule, but it is checked here, under the lock: a
    /// plan edited between the caller's early check and the approval is judged as it is when approved.
    #[test]
    fn the_model_confirmation_is_checked_under_the_operation_lock() {
        let root = tempfile::tempdir().unwrap();
        let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/a/], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/], depends_on: [a]}\n";
        let owner = orquesta_core::Owner::for_test();
        propose(&owner, root.path(), &id("t"), combo).unwrap();
        let r = approve(
            &owner,
            root.path(),
            &id("t"),
            false,
            &orquesta_env::origin::Origin::cli(),
            || {
                assert!(crate::job::in_progress(root.path(), &id("t")).is_some());
                Err(crate::cases::error::Error::PlanNeedsConfirmation.into())
            },
        );
        assert!(matches!(
            r,
            Err(crate::Error::Cases(
                crate::cases::error::Error::PlanNeedsConfirmation
            ))
        ));
        let stage = crate::job::load(root.path(), &id("t")).unwrap().stage();
        assert_eq!(stage, orquesta_domain::job::Stage::Proposal);
    }
}
