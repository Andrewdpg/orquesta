//! Approval, re-approval, instrument and mutation.
#![expect(clippy::disallowed_methods, reason = "tests set up the disk by hand")]

mod common;
use common::*;

use std::fs;
use std::os::unix::fs::PermissionsExt;

// An instrument that writes tests into `tests/` and an author measured by it.
fn with_instrument(author_task: &str) -> String {
    format!(
        "steps:
  - name: instrument
    harness: claude
    model: m
    session: new
    task: WRITE_INSTRUMENT
    writes: [tests/, .orquesta-instrument/]
    instrument: true
  - name: audit-instrument
    harness: claude
    model: m
    session: new
    task: REVIEW the instrument
    shape: review
    writes: [.orquesta-review/audit-instrument/]
  - name: author
    harness: claude
    model: m
    session: new
    task: {author_task}
    writes: [.orquesta-author/]
    measures: instrument
"
    )
}

#[test]
fn an_instrument_that_passes_without_implementation_halts() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "i1", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "i1"], false));
    let o = orquesta_value(p, &["run", "i1"], "FAKE_MANIFEST", &manifest("true"));
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("measures nothing"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        1,
        "the measured step is not launched"
    );
    assert!(
        job_dir(p, "i1").join("instrument.yaml").exists(),
        "orquesta saves the manifest"
    );
}

#[test]
fn measured_step_cannot_touch_instrument_and_must_make_it_pass() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "i2", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "i2"], false));
    ok(&orquesta_value(
        p,
        &["run", "i2"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let r = p.canonicalize().unwrap().display().to_string();
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let measured = docker
        .lines()
        .filter(|l| l.starts_with("run ") && l.contains(" claude "))
        .nth(1)
        .expect(&docker);
    assert!(
        measured.contains(&format!("-v {r}/tests:{r}/tests:ro")),
        "{measured}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn if_the_measured_step_does_not_make_the_instrument_pass_it_halts() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "i3", &with_instrument("NOTHING"));
    ok(&orquesta(p, &["approve", "i3"], false));
    let o = orquesta_value(
        p,
        &["run", "i3"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    );
    assert_eq!(o.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("expected pass"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(state(p).contains("halted"));
}

fn with_mutation(author_task: &str) -> String {
    format!(
        "{}    mutation: echo {{files}} > mutated.out\n",
        with_instrument(author_task)
    )
}

#[test]
fn mutation_receives_only_what_changed() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(p, "m1", &with_mutation("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "m1"], false));
    ok(&orquesta_value(
        p,
        &["run", "m1"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let mutated = fs::read_to_string(p.join("mutated.out")).unwrap();
    assert!(mutated.contains("hecho.txt"), "{mutated}");
    assert!(
        !mutated.contains("a.txt") && !mutated.contains(".orquesta"),
        "only what the measured step changed: {mutated}"
    );
}

#[test]
fn without_changes_no_mutation_and_it_halts() {
    let d = build();
    let p = d.path();
    // The measured step creates `hecho.txt`, but git does not see it: for orquesta nothing changed.
    repo(p, "hecho.txt\n");
    propose(p, "m2", &with_mutation("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "m2"], false));
    let o = orquesta_value(
        p,
        &["run", "m2"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("there is nothing to mutate"));
    assert!(!p.join("mutated.out").exists());
}

#[test]
fn a_rejection_on_the_first_attempt_also_halts() {
    let d = build();
    let p = d.path();
    propose(p, "f2", WITH_REVIEW);
    ok(&orquesta(p, &["approve", "f2"], false));
    let o = orquesta_vars(
        p,
        &["run", "f2"],
        &[("FAKE_BAD_REVIEW", "1"), ("FAKE_REJECTION_IF", "REVIEW")],
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("rejected permissions"));
}

#[test]
fn combination_review_is_counted_from_its_copy_in_orquesta() {
    let d = build();
    let p = d.path();
    propose(p, "f6", WITH_REVIEW);
    ok(&orquesta(p, &["approve", "f6"], false));
    ok(&orquesta(p, &["run", "f6"], false));
    assert!(
        job_dir(p, "f6").join("review-reviewer.md").exists(),
        "the review lands where no agent writes"
    );
    assert!(state(p).contains("run"));
    // Whoever wrote the task need not know the shape orquesta checks: orquesta supplies it.
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let (reviewer, fix) = (calls.lines().nth(1).unwrap(), calls.lines().nth(2).unwrap());
    assert!(
        reviewer.contains("**Environment.**") && reviewer.contains(".orquesta-rev/review.md"),
        "{reviewer}"
    );
    assert!(fix.contains("partially applied"), "{fix}");
}

#[test]
fn reapprove_keeps_the_author_session_if_its_step_does_not_rerun() {
    let d = build();
    let p = d.path();
    propose(p, "f3", COMBINATION);
    ok(&orquesta(p, &["approve", "f3"], false));
    assert_eq!(
        orquesta_value(p, &["run", "f3"], "FAKE_LIMIT_IF", "FOLLOW")
            .status
            .code(),
        Some(70)
    );
    let path = job_dir(p, "f3");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("FOLLOW two", "FOLLOW three"),
    );
    assert_eq!(orquesta(p, &["run", "f3"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "f3"], false));
    // The first step already ran and the change is in the second one: its session still works.
    let t = job_yaml(&job_dir(p, "f3"));
    assert!(t.contains("ses-author") && t.contains("cursor: 1"), "{t}");
    // And running does not repeat the author: only the edited step.
    ok(&orquesta(p, &["run", "f3"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.starts_with("-p IMPLEMENT"))
            .count(),
        1,
        "the author is not repeated: {calls}"
    );
    assert!(
        calls.lines().last().unwrap().contains("FOLLOW three")
            && calls
                .lines()
                .last()
                .unwrap()
                .contains("--resume ses-author"),
        "{calls}"
    );
}

// Three steps that each leave a line in `llamadas.log`: that is the mark that they ran.
const THREE_STEPS: &str = "steps:
  - name: first
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [.orquesta-primero/]
  - name: second
    harness: claude
    model: m
    session: author
    task: FOLLOW two
    writes: [.orquesta-segundo/]
  - name: third
    harness: claude
    model: m
    session: author
    task: FOLLOW three
    writes: [.orquesta-tercero/]
";

#[test]
fn reapprove_after_running_all_only_repeats_the_edited_steps() {
    let d = build();
    let p = d.path();
    propose(p, "r1", THREE_STEPS);
    ok(&orquesta(p, &["approve", "r1"], false));
    ok(&orquesta(p, &["run", "r1"], false));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        3
    );
    assert!(state(p).contains("run"));

    // Fixing the task of the last step, already run, does not repeat the first two.
    let path = job_dir(p, "r1");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("FOLLOW three", "FOLLOW three, fixed"),
    );
    assert_eq!(
        orquesta(p, &["run", "r1"], false).status.code(),
        Some(4),
        "edited, asks for approval again"
    );
    ok(&orquesta(p, &["approve", "r1"], false));
    let t = job_yaml(&job_dir(p, "r1"));
    assert!(
        t.contains("cursor: 2"),
        "the cursor stays on the edited step: {t}"
    );
    assert!(
        t.contains("ses-author"),
        "the author session is still valid: {t}"
    );
    ok(&orquesta(p, &["run", "r1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 4, "only the third one ran again: {calls}");
    assert!(lines[3].contains("FOLLOW three, fixed"), "{calls}");

    // Fixing the task of the first step does re-run all three: the cursor and the session are rebuilt.
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("IMPLEMENT one", "IMPLEMENT one, fixed"),
    );
    assert_eq!(orquesta(p, &["run", "r1"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "r1"], false));
    let t = job_yaml(&job_dir(p, "r1"));
    assert!(
        !t.contains("cursor:") && !t.contains("ses-author"),
        "no saved cursor or session: {t}"
    );
    ok(&orquesta(p, &["run", "r1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 7, "{calls}");
    assert!(lines[4].contains("IMPLEMENT one, fixed"), "{calls}");
    assert_eq!(
        lines[5..].iter().filter(|l| l.contains("FOLLOW")).count(),
        2,
        "{calls}"
    );
}

#[test]
fn add_a_step_at_the_end_runs_only_that_one() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: IMPLEMENT a, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: FOLLOW b, writes: [.orquesta-b/], depends_on: [a]}\n";
    propose(p, "dsum", combo);
    ok(&orquesta(p, &["approve", "dsum"], false));
    ok(&orquesta(p, &["run", "dsum"], false));
    let path = job_dir(p, "dsum");
    write_plan(
        &path,
        "combination.yaml",
        &(plan_yaml(&path, "combination.yaml")
            + "  - {name: c, harness: claude, model: m, session: new, task: FOLLOW c, writes: [.orquesta-c/], depends_on: [b]}\n"),
    );
    assert_eq!(orquesta(p, &["run", "dsum"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "dsum"], false));
    // The new step was not done; the two before it were, and their fingerprint did not change.
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "dsum"))).unwrap();
    for n in ["a", "b"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
    assert!(state["nodes"].get("c").is_none(), "{state}");
    let t = job_yaml(&job_dir(p, "dsum"));
    assert!(
        t.contains("cursor: 2"),
        "appending at the end does not move the cursor: {t}"
    );
    ok(&orquesta(p, &["run", "dsum"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert_eq!(
        calls.lines().filter(|l| l.contains("IMPLEMENT a")).count(),
        1,
        "{calls}"
    );
    assert_eq!(
        calls.lines().filter(|l| l.contains("FOLLOW b")).count(),
        1,
        "{calls}"
    );
    assert_eq!(
        calls.lines().filter(|l| l.contains("FOLLOW c")).count(),
        1,
        "{calls}"
    );
}

#[test]
fn changing_a_step_reruns_it_and_what_depends_on_it() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: IMPLEMENT a, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: FOLLOW b, writes: [.orquesta-b/], depends_on: [a]}\n  - {name: c, harness: claude, model: m, session: new, task: FOLLOW c, writes: [.orquesta-c/], depends_on: []}\n  - {name: d, harness: claude, model: m, session: new, task: FOLLOW d, writes: [.orquesta-d/], depends_on: [b]}\n";
    propose(p, "dcam", combo);
    ok(&orquesta(p, &["approve", "dcam"], false));
    ok(&orquesta(p, &["run", "dcam"], false));
    let path = job_dir(p, "dcam");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("FOLLOW b", "FOLLOW b2"),
    );
    assert_eq!(orquesta(p, &["run", "dcam"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "dcam"], false));
    // `a` and the independent branch `c` stay done; `b` and its dependent `d` run again.
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "dcam"))).unwrap();
    for n in ["a", "c"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
    for n in ["b", "d"] {
        assert!(state["nodes"].get(n).is_none(), "{state}");
    }
    ok(&orquesta(p, &["run", "dcam"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 6, "{calls}");
    assert_eq!(
        calls.lines().filter(|l| l.contains("IMPLEMENT a")).count(),
        1,
        "{calls}"
    );
    assert_eq!(
        calls.lines().filter(|l| l.contains("FOLLOW c")).count(),
        1,
        "{calls}"
    );
    assert_eq!(
        calls.lines().filter(|l| l.contains("FOLLOW b2")).count(),
        1,
        "{calls}"
    );
    assert_eq!(
        calls.lines().filter(|l| l.contains("FOLLOW d")).count(),
        2,
        "{calls}"
    );
}

#[test]
fn if_the_author_reruns_the_fix_it_continues_with_its_new_note() {
    let d = build();
    let p = d.path();
    let combo = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT author
    writes: [.orquesta-author/]
    depends_on: [base]
  - name: base
    harness: claude
    model: m
    session: new
    task: FOLLOW base
    writes: [.orquesta-base/]
    depends_on: []
  - name: fix
    harness: claude
    model: m
    session: author
    task: FOLLOW fix
    writes: [.orquesta-fix/]
    depends_on: [author]
";
    propose(p, "dses", combo);
    ok(&orquesta(p, &["approve", "dses"], false));
    ok(&orquesta_vars(
        p,
        &["run", "dses"],
        &[("FAKE_SINGLE_SESSION", "1")],
    ));
    let path = job_dir(p, "dses");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("FOLLOW base", "FOLLOW base2"),
    );
    assert_eq!(orquesta(p, &["run", "dses"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "dses"], false));
    ok(&orquesta_vars(
        p,
        &["run", "dses"],
        &[("FAKE_SINGLE_SESSION", "1")],
    ));
    let sessions = fs::read_to_string(p.join("sesiones.log")).unwrap();
    assert_eq!(
        sessions
            .lines()
            .filter(|l| l
                .split_once(' ')
                .is_some_and(|(_, r)| r.starts_with("IMPLEMENT author")))
            .count(),
        2,
        "the author reruns because its dependency changed: {sessions}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls
        .lines()
        .rev()
        .find(|l| l.contains("FOLLOW fix"))
        .unwrap();
    assert!(
        !fix.contains("--resume") && fix.contains("NOTE from author"),
        "the fix continues with the author's new note, in a new session: {fix}"
    );
}

#[test]
fn editing_combination_while_running_halts_before_next_step() {
    let d = build();
    let p = d.path().to_path_buf();
    let combo = "steps:
  - name: long
    harness: claude
    model: m
    session: new
    task: TASK_LONG
    writes: [.orquesta-a/]
  - name: short
    harness: claude
    model: m
    session: new
    task: TASK_SHORT
    writes: [.orquesta-b/]
";
    propose(&p, "dmix", combo);
    ok(&orquesta(&p, &["approve", "dmix"], false));
    let serial = p.join("serial");
    fs::create_dir_all(&serial).unwrap();
    let serial = serial.display().to_string();
    let p_thread = p.clone();
    let thread =
        thread(move || orquesta_vars(&p_thread, &["run", "dmix"], &[("FAKE_SERIAL", &serial)]));
    // Up to 10 s: with the suite running in parallel, starting the process and setting up the run
    // space can take longer than the 2 s from before.
    let mut wait = 0;
    while wait < 500 {
        let started = fs::read_to_string(p.join("llamadas.log"))
            .unwrap_or_default()
            .contains("TASK_LONG");
        if started {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        wait += 1;
    }
    assert!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap_or_default()
            .contains("TASK_LONG"),
        "the long one did not start"
    );
    let path = job_dir(&p, "dmix");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("TASK_SHORT", "TASK_SHORT_EDITED"),
    );
    let o = thread.join().unwrap();
    assert_eq!(
        o.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(calls.contains("TASK_LONG"), "{calls}");
    assert!(
        !calls.contains("TASK_SHORT") && !calls.contains("TASK_SHORT_EDITED"),
        "what was already running finishes, but the next step is not dispatched: {calls}"
    );
    assert!(state(&p).contains("proposal"), "{}", state(&p));
}

#[test]
fn approving_after_editing_reapproves_instead_of_closing_job() {
    let d = build();
    let p = d.path();
    propose(p, "r2", THREE_STEPS);
    ok(&orquesta(p, &["approve", "r2"], false));
    ok(&orquesta(p, &["run", "r2"], false));
    let path = job_dir(p, "r2");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("FOLLOW three", "FOLLOW three, edited"),
    );
    // Approving right after editing cannot finish the job while the edit has not run.
    ok(&orquesta(p, &["approve", "r2"], false));
    let t = job_yaml(&job_dir(p, "r2"));
    assert!(t.contains("stage: ready") && t.contains("cursor: 2"), "{t}");
    ok(&orquesta(p, &["run", "r2"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 4, "only the edited step: {calls}");
}

#[test]
fn if_reapprove_cannot_save_the_state_the_retry_does_not_skip_the_edited_step() {
    let d = build();
    let p = d.path();
    propose(p, "r3", THREE_STEPS);
    ok(&orquesta(p, &["approve", "r3"], false));
    ok(&orquesta(p, &["run", "r3"], false));
    let path = job_dir(p, "r3");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("IMPLEMENT one", "IMPLEMENT one, edited"),
    );
    assert_eq!(orquesta(p, &["run", "r3"], false).status.code(), Some(4));
    let state = job_dir(p, "r3");
    let dir = job_dir(p, "r3");
    // Without write permission on the folder, the rename of the temporary file fails: approval
    // cannot save the state.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(
        !orquesta(p, &["approve", "r3"], false).status.success(),
        "without being able to save, approval fails"
    );
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    // The retry must recompute the cursor against the old approved plan, not skip the step.
    ok(&orquesta(p, &["approve", "r3"], false));
    let t = job_yaml(&state);
    assert!(!t.contains("cursor:") && !t.contains("ses-author"), "{t}");
    ok(&orquesta(p, &["run", "r3"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    // The first step changed: the author and the two steps that depend on it are redone.
    assert_eq!(lines.len(), 6, "{calls}");
    assert!(lines[3].contains("IMPLEMENT one, edited"), "{calls}");
    assert_eq!(
        lines[4..].iter().filter(|l| l.contains("FOLLOW")).count(),
        2,
        "{calls}"
    );
}

#[test]
fn an_unreadable_approved_does_not_change_what_stays_done() {
    let d = build();
    let p = d.path();
    propose(p, "r4", THREE_STEPS);
    ok(&orquesta(p, &["approve", "r4"], false));
    ok(&orquesta(p, &["run", "r4"], false));
    let dir = job_dir(p, "r4");
    write_plan(
        &dir,
        "combination.yaml",
        &plan_yaml(&dir, "combination.yaml").replace("FOLLOW three", "FOLLOW three, edited"),
    );
    assert_eq!(orquesta(p, &["run", "r4"], false).status.code(), Some(4));
    // An approved plan that no longer parses (for example, from an earlier format version).
    write_plan(&dir, "combination.approved.yaml", "steps: [");
    // Re-approving does not read the previous approved plan: each finished step stores the
    // fingerprint it was finished with (review 11, step 7).
    ok(&orquesta(p, &["approve", "r4"], false));
    let t = job_yaml(&dir);
    assert!(t.contains("cursor: 2"), "{t}");
    ok(&orquesta(p, &["run", "r4"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 4, "{calls}");
    assert!(
        calls
            .lines()
            .last()
            .unwrap()
            .contains("FOLLOW three, edited"),
        "{calls}"
    );
}

#[test]
fn if_the_write_fails_no_half_done_job_is_left() {
    let d = build();
    let p = d.path();
    propose(p, "r5", THREE_STEPS);
    let dir = job_dir(p, "r5");
    // Without write permission on the folder the copy cannot be left: approval fails before
    // touching the state, and the job stays as a proposal, ready to retry.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(
        !orquesta(p, &["approve", "r5"], false).status.success(),
        "without writing the copy, approval fails"
    );
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    let t = job_yaml(&dir);
    assert!(t.contains("stage: proposal"), "{t}");
    assert!(!dir.join("combination.approved.yaml").exists());
    ok(&orquesta(p, &["approve", "r5"], false));
    ok(&orquesta(p, &["run", "r5"], false));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        3
    );
}

#[test]
fn a_deleted_approved_reapproves_from_scratch_without_finishing_the_job() {
    let d = build();
    let p = d.path();
    propose(p, "r6", THREE_STEPS);
    ok(&orquesta(p, &["approve", "r6"], false));
    ok(&orquesta(p, &["run", "r6"], false));
    let dir = job_dir(p, "r6");
    let path = &dir;
    write_plan(
        path,
        "combination.yaml",
        &plan_yaml(path, "combination.yaml").replace("FOLLOW three", "FOLLOW three, edited"),
    );
    delete_plan(&dir, "combination.approved.yaml");
    ok(&orquesta(p, &["approve", "r6"], false));
    let t = job_yaml(&dir);
    assert!(
        t.contains("stage: ready") && t.contains("cursor: 2") && !t.contains("approval:"),
        "{t}"
    );
    ok(&orquesta(p, &["run", "r6"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 4, "{calls}");
    assert!(
        calls
            .lines()
            .last()
            .unwrap()
            .contains("FOLLOW three, edited"),
        "{calls}"
    );
}

#[test]
fn reapprove_without_approved_does_not_rerun_the_instrument() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "b1", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "b1"], false));
    ok(&orquesta_value(
        p,
        &["run", "b1"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let dir = job_dir(p, "b1");
    assert!(
        has_mark(&dir, "instrument-instrument.hecho"),
        "the instrument left its mark"
    );
    write_plan(&dir, "combination.approved.yaml", "steps: [");
    ok(&orquesta(p, &["approve", "b1"], false));
    let t = job_yaml(&dir);
    assert!(t.contains("stage: ready") && t.contains("cursor: 3"), "{t}");
    // The instrument and the author already passed: nothing is launched again.
    ok(&orquesta_value(
        p,
        &["run", "b1"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
}

#[test]
fn without_approved_an_already_met_instrument_is_skipped() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "b2", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "b2"], false));
    ok(&orquesta_value(
        p,
        &["run", "b2"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let dir = job_dir(p, "b2");
    delete_plan(&dir, "combination.approved.yaml");
    // The instrument's and the author's marks are enough to not repeat what already passed.
    ok(&orquesta(p, &["approve", "b2"], false));
    ok(&orquesta_value(
        p,
        &["run", "b2"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
}

#[test]
fn changing_the_instrument_after_running_does_not_rerun_it_and_explains_it() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "b3", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "b3"], false));
    ok(&orquesta_value(
        p,
        &["run", "b3"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let path = job_dir(p, "b3");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("WRITE_INSTRUMENT", "WRITE_INSTRUMENT TWO"),
    );
    assert_eq!(orquesta(p, &["run", "b3"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "b3"], false));
    let e = orquesta_value(
        p,
        &["run", "b3"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    );
    assert_eq!(
        e.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&e.stderr)
    );
    let err = String::from_utf8_lossy(&e.stderr);
    assert!(
        err.contains("instrument") && err.contains("changed") && !err.contains("measures nothing"),
        "{err}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
}

#[test]
fn propose_again_after_run_does_not_rerun_the_instrument() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    let combo = with_instrument("IMPLEMENT");
    propose(p, "b4", &combo);
    ok(&orquesta(p, &["approve", "b4"], false));
    ok(&orquesta_value(
        p,
        &["run", "b4"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    // Replacing the proposal resets the cursor; the instrument's mark prevents it from re-running.
    let path = job_dir(p, "b4");
    write_plan(
        &path,
        "combination.yaml",
        &plan_yaml(&path, "combination.yaml").replace("IMPLEMENT", "IMPLEMENT TWO"),
    );
    assert_eq!(orquesta(p, &["run", "b4"], false).status.code(), Some(4));
    propose(p, "b4", &combo);
    ok(&orquesta(p, &["approve", "b4"], false));
    ok(&orquesta_value(
        p,
        &["run", "b4"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
}

#[test]
fn rename_the_instrument_after_run_explains_it_and_does_not_rerun_it() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "b5", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "b5"], false));
    ok(&orquesta_value(
        p,
        &["run", "b5"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let path = job_dir(p, "b5");
    let text = plan_yaml(&path, "combination.yaml")
        .replace("name: instrument\n", "name: instrument-two\n")
        .replace("measures: instrument\n", "measures: instrument-two\n");
    write_plan(&path, "combination.yaml", &text);
    assert_eq!(orquesta(p, &["run", "b5"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "b5"], false));
    let e = orquesta_value(
        p,
        &["run", "b5"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    );
    assert_eq!(
        e.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&e.stderr)
    );
    let err = String::from_utf8_lossy(&e.stderr);
    assert!(
        err.contains("changed its name") && !err.contains("measures nothing"),
        "{err}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
}

#[test]
fn reapprove_without_approved_does_not_rerun_already_met() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(p, "b6", &with_mutation("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "b6"], false));
    ok(&orquesta_value(
        p,
        &["run", "b6"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let dir = job_dir(p, "b6");
    delete_plan(&dir, "combination.approved.yaml");
    // The marks say the instrument and the measured step already passed: it is not measured again
    // against an implementation that is already done, nor is the mutation re-run on old files.
    ok(&orquesta(p, &["approve", "b6"], false));
    ok(&orquesta_value(
        p,
        &["run", "b6"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
    assert!(
        fs::read_to_string(p.join("mutated.out"))
            .unwrap()
            .contains("hecho.txt")
    );
}

#[test]
fn insert_step_before_instrument_does_not_block_it() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    propose(p, "b7", &with_instrument("IMPLEMENT"));
    ok(&orquesta(p, &["approve", "b7"], false));
    ok(&orquesta_value(
        p,
        &["run", "b7"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let path = job_dir(p, "b7");
    let with_pre = plan_yaml(&path, "combination.yaml").replace(
        "steps:\n",
        "steps:\n  - name: pre\n    harness: claude\n    model: m\n    session: new\n    task: FOLLOW pre\n    writes: [.orquesta-pre/]\n",
    );
    write_plan(&path, "combination.yaml", &with_pre);
    assert_eq!(orquesta(p, &["run", "b7"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "b7"], false));
    // The instrument changed index but not declaration: it is skipped; the rest runs.
    ok(&orquesta_value(
        p,
        &["run", "b7"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("WRITE_INSTRUMENT"))
            .count(),
        1,
        "{calls}"
    );
    assert!(calls.lines().any(|l| l.contains("FOLLOW pre")), "{calls}");
}

#[test]
fn a_new_approval_is_not_skipped_when_reapproving_without_approved() {
    let d = build();
    let p = d.path();
    propose(p, "a2", WITH_APPROVAL);
    ok(&orquesta(p, &["approve", "a2"], false));
    assert_eq!(orquesta(p, &["run", "a2"], false).status.code(), Some(5));
    ok(&orquesta(p, &["approve", "a2"], false));
    ok(&orquesta(p, &["run", "a2"], false));
    let path = job_dir(p, "a2");
    let text = plan_yaml(&path, "combination.yaml").replace(
        "  - name: second",
        "  - name: approval-two\n    approves: author\n  - name: second",
    );
    write_plan(&path, "combination.yaml", &text);
    delete_plan(&path, "combination.approved.yaml");
    assert_eq!(orquesta(p, &["run", "a2"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "a2"], false));
    // The new human gate must ask for approval, not be skipped.
    let o = orquesta(p, &["run", "a2", "--json"], false);
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        v["evidence"].as_str().unwrap().contains("output-author"),
        "{v}"
    );
}

#[test]
fn running_with_invalid_cap_does_not_delete_previous_control() {
    // The cap is set before clearing the control requests: if it fails, the previous run
    // stays paused or stopped as it was.
    let d = build();
    let p = d.path();
    let dir = job_dir(p, "ctl");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("pause"), "author 1\n\n").unwrap();
    fs::write(dir.join("stop"), "author 1\n\n").unwrap();
    let o = orquesta(p, &["run", "ctl", "--max-cost", "1"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("does not exist"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(dir.join("pause").exists(), "the previous pause is kept");
    assert!(dir.join("stop").exists(), "the previous stop is kept");
}

#[test]
fn new_takes_harness_and_model_from_global_config() {
    // M7: `new` resolves the config in the case, not in the CLI, and ensures the `.gitignore`.
    let d = build();
    let p = d.path();
    repo(p, "");
    let cfg = p.join(".config/orquesta");
    fs::create_dir_all(&cfg).unwrap();
    fs::write(cfg.join("config.yaml"), "harness: claude\nmodel: m\n").unwrap();
    ok(&orquesta(p, &["new", "cfg1", "PRODUCE"], false));
    let t = orquesta_engine::job::queries::load(p, &orquesta_engine::JobId::new("cfg1").unwrap())
        .unwrap();
    assert_eq!(t.harness, orquesta_domain::harness::Harness::Claude);
    assert_eq!(t.model, "m");
    let exclude = fs::read_to_string(p.join(".git/info/exclude")).unwrap();
    assert!(exclude.contains(".orquesta/jobs/"), "{exclude}");
    assert!(exclude.contains(".orquesta-*/"), "{exclude}");
}

#[test]
fn new_without_harness_model_or_config_fails_before_touching_gitignore() {
    // M7: without flags, `cases::Nuevo` resolves the global config; if that is missing too, the
    // error is the config error and the `.gitignore` has not been touched yet.
    let d = build();
    let p = d.path();
    repo(p, "");
    let o = orquesta(p, &["new", "no-cfg", "TASK"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("missing harness and model"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let exclude = fs::read_to_string(p.join(".git/info/exclude")).unwrap();
    assert!(
        !exclude.contains(".orquesta/jobs/"),
        "the config is resolved before the exclude file is written: {exclude}"
    );
}

#[test]
fn new_with_nonexistent_file_does_not_touch_gitignore() {
    // Q-7: the CLI resolves `@archivo` before entering `cases::Nuevo`, so the read failure wins
    // and the `.gitignore` stays intact. This is the new order accepted when moving M7.
    let d = build();
    let p = d.path();
    repo(p, "");
    let o = orquesta(p, &["new", "no-file", "@does-not-exist"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("error reading the task"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let exclude = fs::read_to_string(p.join(".git/info/exclude")).unwrap();
    assert!(
        !exclude.contains(".orquesta/jobs/"),
        "a failure in @archivo must not touch the exclude file: {exclude}"
    );
}

#[test]
fn running_aborts_if_it_cannot_clean_previous_control() {
    // Q-8: the case propagates the `clear_control` failure; the CLI and the UI abort the same way.
    let d = build();
    let p = d.path();
    propose(p, "ctl2", COMBINATION);
    let pause_file = job_dir(p, "ctl2").join("pause");
    fs::create_dir_all(&pause_file).unwrap();
    let o = orquesta(p, &["run", "ctl2"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("pause"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn running_json_with_invalid_max_cost_does_not_print_json() {
    // `--max-cost` is applied before running; if it fails, the output does not change because of `--json`.
    let d = build();
    let o = orquesta(
        d.path(),
        &["run", "does-not-exist", "--json", "--max-cost", "1"],
        false,
    );
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        o.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("does not exist"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn reordering_steps_does_not_skip_when_reapproving_without_approved() {
    let d = build();
    let p = d.path();
    let combo = "steps:
  - name: one
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [.orquesta-uno/]
  - name: two
    harness: claude
    model: m
    session: new
    task: FOLLOW two
    writes: [.orquesta-dos/]
";
    propose(p, "o1", combo);
    ok(&orquesta(p, &["approve", "o1"], false));
    ok(&orquesta(p, &["run", "o1"], false));
    let path = job_dir(p, "o1");
    let reversed = "steps:
  - name: two
    harness: claude
    model: m
    session: new
    task: FOLLOW two
    writes: [.orquesta-dos/]
  - name: one
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [.orquesta-uno/]
";
    write_plan(&path, "combination.yaml", reversed);
    delete_plan(&path, "combination.approved.yaml");
    assert_eq!(orquesta(p, &["run", "o1"], false).status.code(), Some(4));
    ok(&orquesta(p, &["approve", "o1"], false));
    ok(&orquesta(p, &["run", "o1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 4, "{calls}");
    assert!(
        lines[2].contains("FOLLOW two") && lines[3].contains("IMPLEMENT one"),
        "the new order runs: {calls}"
    );
}

#[test]
fn a_rejection_is_not_lost_in_the_final_approval() {
    let d = build();
    let p = d.path();
    propose(p, "rr", THREE_STEPS);
    ok(&orquesta(p, &["approve", "rr"], false));
    let o = orquesta_vars(p, &["run", "rr"], &[("FAKE_REJECTION_IF", "IMPLEMENT one")]);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(job_dir(p, "rr").join("rejection-first.txt").exists());
    // A clean retry does not delete the record: it has to be acknowledged with --seen.
    ok(&orquesta(p, &["run", "rr"], false));
    let e = orquesta(p, &["approve", "rr"], false);
    assert!(!e.status.success());
    assert!(
        String::from_utf8_lossy(&e.stderr).contains("--seen"),
        "{}",
        String::from_utf8_lossy(&e.stderr)
    );
    ok(&orquesta(p, &["approve", "rr", "--seen"], false));
}

#[test]
fn retrying_measured_step_mutation_compares_against_before_step() {
    let d = build();
    let p = d.path();
    repo(p, "allow\n");
    let comb = format!(
        "{}    after:\n      - name: permission\n        command: test -f allow\n        wait: pass\n",
        with_mutation("IMPLEMENT")
    );
    propose(p, "f4", &comb);
    ok(&orquesta(p, &["approve", "f4"], false));
    let m = manifest("test -f hecho.txt");
    assert_eq!(
        orquesta_value(p, &["run", "f4"], "FAKE_MANIFEST", &m)
            .status
            .code(),
        Some(3)
    );
    fs::write(p.join("allow"), "").unwrap();
    ok(&orquesta_value(p, &["run", "f4"], "FAKE_MANIFEST", &m));
    assert!(
        fs::read_to_string(p.join("mutated.out"))
            .unwrap()
            .contains("hecho.txt")
    );
}

#[test]
fn instrument_stays_frozen_for_all_next_steps() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    let comb = format!(
        "{}  - name: fix\n    harness: claude\n    model: m\n    session: author\n    task: FOLLOW\n    writes: [.orquesta-fix/]\n",
        with_instrument("IMPLEMENT")
    );
    propose(p, "f5", &comb);
    ok(&orquesta(p, &["approve", "f5"], false));
    ok(&orquesta_value(
        p,
        &["run", "f5"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    ));
    let r = p.canonicalize().unwrap().display().to_string();
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let third = docker
        .lines()
        .filter(|l| l.starts_with("run ") && l.contains(" claude "))
        .nth(2)
        .expect(&docker);
    assert!(
        third.contains(&format!("-v {r}/tests:{r}/tests:ro")),
        "{third}"
    );
}

#[test]
fn a_rejected_proposal_can_be_proposed_again() {
    let d = build();
    let p = d.path();
    propose(p, "f8", COMBINATION);
    ok(&orquesta(
        p,
        &["reject", "f8", "the instrument is missing"],
        false,
    ));
    propose(p, "f8", COMBINATION);
    ok(&orquesta(p, &["approve", "f8"], false));
    assert!(state(p).contains("ready"));
}

#[test]
fn a_measured_one_that_can_only_write_the_instrument_does_not_start() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    let comb = format!(
        "{}  - name: audit\n    harness: claude\n    model: m\n    session: new\n    task: REVIEW\n    shape: review\n    writes: [.orquesta-review/audit/]\n",
        with_instrument("IMPLEMENT").replace(
            "    writes: [.orquesta-author/]\n",
            "    writes: [tests/]\n",
        )
    );
    propose(p, "x5", &comb);
    ok(&orquesta(p, &["approve", "x5"], false));
    let o = orquesta_value(
        p,
        &["run", "x5"],
        "FAKE_MANIFEST",
        &manifest("test -f hecho.txt"),
    );
    assert_eq!(o.status.code(), Some(64));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("outside the instrument"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn if_saving_the_approval_fails_it_is_not_recorded() {
    let d = build();
    let p = d.path();
    propose(p, "x9", COMBINATION);
    // Without write permission on the job folder, the document cannot be replaced.
    let dir = job_dir(p, "x9");
    let before = fs::read(dir.join("state.json")).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let o = orquesta(p, &["approve", "x9"], false);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(o.status.code(), Some(70));
    assert!(!state_of(p).join("approvals.jsonl").exists());
    assert_eq!(fs::read(dir.join("state.json")).unwrap(), before);
}

#[test]
fn approving_plan_with_model_policy_asking_confirm_requires_flag() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/policy.yaml"),
        "models:\n  require_confirmation: [m]\n",
    )
    .unwrap();
    propose(p, "c1", COMBINATION);
    let job = || job_yaml(&job_dir(p, "c1"));

    let err = failure(&orquesta(p, &["approve", "c1"], false), 64);
    assert!(err.contains("require confirmation"), "{err}");
    assert!(job().contains("stage: proposal"), "{}", job());
    assert!(!plan_if_exists(&job_dir(p, "c1"), "combination.approved.yaml").is_some());

    ok(&orquesta(p, &["approve", "c1", "--confirm-models"], false));
    assert!(job().contains("stage: ready"), "{}", job());
}
