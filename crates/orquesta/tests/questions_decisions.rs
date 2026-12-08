//! Open questions and the person's decisions.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]

mod common;
use common::*;

use std::fs;
use std::path::Path;
use std::time::Instant;

#[test]
fn a_short_question_cuts_the_step() {
    let d = build();
    let p = d.path();
    let started = Instant::now();
    let o = orquesta_value(
        p,
        &["new", "q1", "--harness", "claude", "--model", "m", "x"],
        "FAKE_QUESTION",
        "short",
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        started.elapsed().as_secs() < 15,
        "the cut took {:?}",
        started.elapsed()
    );
    let d = decisions_of(p, "q1");
    assert!(
        d.contains("Q-1") && d.contains("open") && d.contains("short"),
        "{d}"
    );
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        docker.contains("--label orquesta.step=q1/01-author"),
        "{docker}"
    );
    assert!(
        docker.lines().any(|l| l.starts_with("ps -q")
            && l.contains("label=orquesta.project=")
            && l.contains("label=orquesta.step=q1/01-author"))
            && docker.contains("kill cont-paso"),
        "{docker}"
    );
}

fn ran_review(p: &Path, id: &str) -> bool {
    fs::read_dir(job_dir(p, id))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().ends_with("-review.jsonl"))
}

#[test]
fn a_partial_question_holds_the_review() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "q2",
            "--harness",
            "claude",
            "--model",
            "m",
            "IMPLEMENT",
        ],
        &[
            ("FAKE_QUESTION", "partial"),
            ("FAKE_QUESTION_IF", "Before implementing, read the request"),
        ],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let t = job_yaml(&job_dir(p, "q2"));
    assert!(t.contains("stage: halted"), "{t}");
    assert!(
        !ran_review(p, "q2"),
        "the review does not wait for the decision"
    );
    let halt = halt_reason(&job_dir(p, "q2"));
    assert!(halt.contains("Q-1") && halt.contains("review"), "{halt}");
    ok(&orquesta(
        p,
        &["decide", "q2", "Q-1", "--answer", "x"],
        false,
    ));
    ok(&orquesta(p, &["run", "q2"], false));
    assert!(ran_review(p, "q2"));
    let t = job_yaml(&job_dir(p, "q2"));
    assert!(t.contains("stage: run"), "{t}");
}

#[test]
fn a_free_question_holds_nothing() {
    let d = build();
    let p = d.path();
    let o = orquesta_value(
        p,
        &["new", "q2l", "--harness", "claude", "--model", "m", "x"],
        "FAKE_QUESTION",
        "free",
    );
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(ran_review(p, "q2l"));
    let d = decisions_of(p, "q2l");
    assert!(
        d.contains("Q-1") && d.contains("open") && d.contains("free"),
        "{d}"
    );
}

#[test]
fn a_half_written_yaml_does_not_cut_before_time() {
    let d = build();
    let p = d.path();
    let started = Instant::now();
    let o = orquesta_vars(
        p,
        &["new", "q3", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "short"), ("FAKE_BROKEN_QUESTION", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        started.elapsed().as_secs() >= 3,
        "it was cut before the YAML validated: {:?}",
        started.elapsed()
    );
    let d = decisions_of(p, "q3");
    assert!(d.contains("Are snapshots saved?"), "{d}");
}

#[test]
fn reviewer_question_does_not_halt() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "q4", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let o = orquesta_value(p, &["review", "q4"], "FAKE_QUESTION", "short");
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(job_dir(p, "q4").join("review-review-2.md").exists());
    let d = decisions_of(p, "q4");
    assert!(
        d.contains("Q-1") && d.contains("open") && d.contains("partial"),
        "{d}"
    );
}

#[test]
fn an_interruption_during_new_leaves_the_job_to_follow_up() {
    let d = build();
    let p = d.path();
    let o = orquesta_value(
        p,
        &["new", "q5", "--harness", "claude", "--model", "m", "x"],
        "FAKE_QUESTION",
        "short",
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let t = job_yaml(&job_dir(p, "q5"));
    assert!(
        t.contains("stage: halted") && t.contains("ses-author"),
        "{t}"
    );
    // The saved job is good for deciding; while the short one stays open, it does not continue.
    let o = orquesta(p, &["continue", "q5"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("Q-1"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn an_old_question_does_not_cut_the_next_run() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "q6", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let old = job_dir(p, "q6").join("questions/continue");
    fs::create_dir_all(&old).unwrap();
    fs::write(
        old.join("questions.yaml"),
        "- id: Q-9\n  question: \"old\"\n  level: short\n  depends: \"all\"\n",
    )
    .unwrap();
    ok(&orquesta(p, &["continue", "q6"], false));
    assert!(!decisions_of(p, "q6").contains("Q-9"));
}

#[test]
fn a_short_one_reaching_the_end_still_cuts() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &["new", "q7", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_NO_WAIT", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(job_exists(&job_dir(p, "q7")));
    let d = decisions_of(p, "q7");
    assert!(
        d.contains("Q-1") && d.contains("open") && d.contains("short"),
        "{d}"
    );
}

#[test]
fn combination_reviewer_is_recognized_by_its_shape() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: IMPLEMENT, writes: [docs/], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-rev/], depends_on: [author]}\n";
    propose(p, "q8", combo);
    ok(&orquesta(p, &["approve", "q8"], false));
    let o = orquesta_vars(
        p,
        &["run", "q8"],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_IF", "REVIEW")],
    );
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let d = decisions_of(p, "q8");
    assert!(
        d.contains("Q-1") && d.contains("open") && d.contains("partial"),
        "{d}"
    );
}

#[test]
fn an_author_named_review_also_cuts() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: review-docs, harness: claude, model: m, session: new, task: IMPLEMENT, writes: [src/]}\n";
    propose(p, "q9", combo);
    ok(&orquesta(p, &["approve", "q9"], false));
    let o = orquesta_value(p, &["run", "q9"], "FAKE_QUESTION", "short");
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let d = decisions_of(p, "q9");
    assert!(d.contains("Q-1") && d.contains("short"), "{d}");
}

#[test]
fn lowering_to_free_a_cut_that_cut_node_lets_proceed() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "q20",
            "--harness",
            "claude",
            "--model",
            "m",
            "IMPLEMENT",
        ],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_NO_WAIT", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!ran_review(p, "q20"));
    ok(&orquesta(
        p,
        &["decide", "q20", "Q-1", "--block", "--level", "free"],
        false,
    ));
    let d = decisions_of(p, "q20");
    assert!(d.contains("free") && d.contains("open"), "{d}");
    // without FAKE_QUESTION: the retried author does not ask again
    ok(&orquesta(p, &["run", "q20"], false));
    assert!(ran_review(p, "q20"));
}

#[test]
fn an_invalid_level_is_a_usage_error() {
    let d = build();
    let o = orquesta(
        d.path(),
        &["decide", "x", "Q-1", "--block", "--level", "huge"],
        false,
    );
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("huge"));
}

#[test]
fn a_question_survives_a_failing_step() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &["new", "q10", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_SHUTDOWN", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(70),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let d = decisions_of(p, "q10");
    assert!(
        d.contains("Q-1") && d.contains("open") && d.contains("partial"),
        "{d}"
    );
}

#[test]
fn author_receives_how_to_ask() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let first = calls.lines().next().unwrap();
    assert!(first.contains("questions.yaml"), "{first}");
    assert!(first.contains("ASSUMPTION(t1/Q-"), "{first}");
}

#[test]
fn fixing_by_decision_works_on_reopened_job() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "rp1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    // The second review leaves the question: the one from `new` would hold this one back.
    ok(&orquesta_vars(
        p,
        &["review", "rp1"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["approve", "rp1", "--seen"], false));
    ok(&orquesta(
        p,
        &["decide", "rp1", "Q-1", "--assumption", "A"],
        false,
    ));
    ok(&orquesta(
        p,
        &["decide", "rp1", "Q-1", "--answer", "B"],
        false,
    ));
    assert!(state(p).contains("run"), "{}", state(p));
    ok(&orquesta(p, &["fix", "rp1", "--decision", "Q-1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let last_run = calls.lines().last().unwrap();
    assert!(!last_run.contains("--resume"), "{last_run}");
    assert!(
        last_run.contains("Fix because of decision Q-1")
            && last_run.contains("before «A»")
            && last_run.contains("now «B»"),
        "{last_run}"
    );
    let ds = decisions_of(p, "rp1");
    assert!(
        !ds.contains("fix_pending_unix"),
        "the fix by decision does not leave the pending item stuck: {ds}"
    );
    let pending =
        String::from_utf8_lossy(&orquesta(p, &["pending", "--json"], false).stdout).to_string();
    assert!(
        !pending.contains("corregir_decision"),
        "fixing by decision is no longer offered: {pending}"
    );
    ok(&orquesta(p, &["review", "rp1"], false));
}

#[test]
fn a_combination_resolves_the_delegated_one_when_it_runs() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: IMPLEMENT, writes: [src/]}\n";
    propose(p, "cd1", combo);
    ok(&orquesta(p, &["approve", "cd1"], false));
    let o = orquesta_value(p, &["run", "cd1"], "FAKE_QUESTION", "short");
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(state(p).contains("halted"), "{}", state(p));
    ok(&orquesta(p, &["decide", "cd1", "Q-1", "--delegate"], false));
    ok(&orquesta(p, &["run", "cd1"], false));
    let ds = decisions_of(p, "cd1");
    assert!(ds.contains("delegated") && ds.contains("chose A"), "{ds}");
}

#[test]
fn approving_halts_delegated_one_without_decision() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "da1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["decide", "da1", "Q-1", "--delegate"], false));
    let o = orquesta(p, &["approve", "da1"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("Q-1"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(p, &["approve", "da1", "--seen"], false));
}

#[test]
fn fixing_without_decision_carries_marks_of_confirmed_assumption() {
    let d = build();
    let p = d.path();
    repo(p, "");
    fs::write(
        p.join("mark.rs"),
        "fn x() {}\n// ASSUMPTION(cs1/Q-1): keeps the assumption\n",
    )
    .unwrap();
    ok(&orquesta(
        p,
        &["new", "cs1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    // The second review leaves the question: the one from `new` would hold this one back.
    ok(&orquesta_vars(
        p,
        &["review", "cs1"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(
        p,
        &["decide", "cs1", "Q-1", "--assumption", "1..n"],
        false,
    ));
    ok(&orquesta(
        p,
        &["decide", "cs1", "Q-1", "--answer", "1..n"],
        false,
    ));
    ok(&orquesta(p, &["fix", "cs1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let last_run = calls.lines().last().unwrap();
    assert!(last_run.contains("mark.rs"), "{last_run}");
}

#[test]
fn research_without_evidence_does_not_change_decision() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "ie1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    let o = orquesta_env(p, &["research", "ie1", "Q-1"], "FAKE_NO_WHY");
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("`why`"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let ds = decisions_of(p, "ie1");
    assert!(ds.contains("open") && !ds.contains("researched"), "{ds}");
}

#[test]
fn research_reopens_approved_job() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "ir1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["decide", "ir1", "Q-1", "--delegate"], false));
    ok(&orquesta(p, &["approve", "ir1", "--seen"], false));
    assert!(state(p).contains("approved"), "{}", state(p));
    ok(&orquesta(p, &["research", "ir1", "Q-1"], false));
    assert!(state(p).contains("run"), "{}", state(p));
    let t = job_yaml(&job_dir(p, "ir1"));
    assert!(t.contains("previous_approvals"), "{t}");
    let ds = decisions_of(p, "ir1");
    assert!(ds.contains("researched") && ds.contains("chose A"), "{ds}");
}

#[test]
fn research_does_not_overwrite_firm_answer() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "ip1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(
        p,
        &["decide", "ip1", "Q-1", "--answer", "x"],
        false,
    ));
    let o = orquesta(p, &["research", "ip1", "Q-1"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("answered"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let ds = decisions_of(p, "ip1");
    assert!(
        ds.contains("answered") && !ds.contains("researched"),
        "{ds}"
    );
}

#[test]
fn an_open_short_one_blocks_follow_up_review_and_fix() {
    let d = build();
    let p = d.path();
    let o = orquesta_value(
        p,
        &["new", "b1", "--harness", "claude", "--model", "m", "x"],
        "FAKE_QUESTION",
        "short",
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    for command in ["continue", "review", "fix"] {
        let o = orquesta(p, &[command, "b1"], false);
        assert_eq!(
            o.status.code(),
            Some(64),
            "{command}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("Q-1"),
            "{command}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
}

#[test]
fn a_combination_with_a_short_one_stays_halted() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: IMPLEMENT, writes: [src/]}\n";
    propose(p, "c1", combo);
    ok(&orquesta(p, &["approve", "c1"], false));
    let o = orquesta_value(p, &["run", "c1"], "FAKE_QUESTION", "short");
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(state(p).contains("halted"), "{}", state(p));
}

#[test]
fn approving_the_result_with_one_partial_open_asks_ack() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &["new", "a1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    );
    ok(&o);
    let o = orquesta(p, &["approve", "a1"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("Q-1") && e.contains("--seen"), "{e}");
    ok(&orquesta(p, &["approve", "a1", "--seen"], false));
    let t = job_yaml(&job_dir(p, "a1"));
    assert!(t.contains("unconfirmed"), "{t}");
}

#[test]
fn approving_the_result_with_only_open_free_ones() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "a2", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    let f = job_dir(p, "a2");
    let y = decisions_yaml(&f);
    assert!(y.contains("level: partial"), "{y}");
    write_decisions_yaml(&f, &y.replace("level: partial", "level: free"));
    ok(&orquesta(p, &["approve", "a2"], false));
    let t = job_yaml(&job_dir(p, "a2"));
    assert!(t.contains("unconfirmed") && t.contains("Q-1"), "{t}");
}

#[test]
fn approving_the_plan_does_not_ask_to_decide_questions() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "a3",
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: OTHER, writes: [src/]}\n",
    );
    // An open partial question does not stop approving the plan.
    write_decisions_yaml(
        &job_dir(p, "a3"),
        "- {id: Q-1, question: \"Snapshots?\", level: partial, depends: the model, step: author, mark: open, unix: 0}\n",
    );
    ok(&orquesta(p, &["approve", "a3"], false));
    let t = job_yaml(&job_dir(p, "a3"));
    assert!(t.contains("stage: ready"), "{t}");
}

#[test]
fn reviewer_receives_decisions() {
    let d = build();
    let p = d.path();
    // The author's partial question holds the review until the person decides.
    let o = orquesta_value(
        p,
        &["new", "r1", "--harness", "claude", "--model", "m", "x"],
        "FAKE_QUESTION",
        "partial",
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(
        p,
        &["decide", "r1", "Q-1", "--assumption", "no snapshots"],
        false,
    ));
    ok(&orquesta(p, &["run", "r1"], false));
    let prompt = fs::read_to_string(job_dir(p, "r1").join("02-review.prompt.md")).unwrap();
    assert!(
        prompt.contains("Are snapshots saved?") && prompt.contains("no snapshots"),
        "{prompt}"
    );
}

#[test]
fn author_with_write_knows_questions_dir_is_exception() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "e1",
            "--harness",
            "claude",
            "--model",
            "m",
            "--writes",
            "docs",
            "x",
        ],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "e1").join("01-author.prompt.md")).unwrap();
    assert!(
        prompt.contains(&format!(
            "you can write only to `docs` and to the questions directory `{}`",
            job_dir(p, "e1").join("questions/author").display()
        )),
        "{prompt}"
    );
    assert!(
        prompt.contains("exception to the step's write limit"),
        "{prompt}"
    );
}

#[test]
fn approving_an_output_with_open_questions_does_not_ask_ack() {
    let d = build();
    let p = d.path();
    // The question comes from a step the gate does not depend on: otherwise it would hold it back.
    let combo = "steps:\n  - {name: ask, harness: claude, model: m, session: new, task: ASK, writes: [src/ask/], depends_on: []}\n  - {name: author, harness: claude, model: m, session: new, task: PRODUCE the design, writes: [docs/], produces: [docs/x.md], depends_on: []}\n  - {name: approval, approves: author, depends_on: [author]}\n";
    propose(p, "s1", combo);
    ok(&orquesta(p, &["approve", "s1"], false));
    let o = orquesta_vars(
        p,
        // One at a time: the fake leaves the question in the newest directory if they run together.
        &["run", "s1", "--parallel", "1"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", "ASK")],
    );
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(decisions_of(p, "s1").contains("Q-1"));
    // Approving a step's output is approving the plan: it does not look at questions.
    ok(&orquesta(p, &["approve", "s1"], false));
}

#[test]
fn reviewer_knows_where_to_ask_and_questions_do_not_halt() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "r2", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "r2").join("02-review.prompt.md")).unwrap();
    assert!(
        prompt.contains(&format!(
            "{}",
            job_dir(p, "r2").join("questions/review").display()
        )),
        "{prompt}"
    );
    assert!(prompt.contains("they do not cut the step"), "{prompt}");
}

#[test]
fn an_instrument_step_is_not_cut_by_question() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("tests")).unwrap();
    let combo = "steps:\n  - {name: instrument, harness: claude, model: m, session: new, task: WRITE_INSTRUMENT, writes: [.orquesta-instrument/], instrument: true}\n";
    propose(p, "ni", combo);
    ok(&orquesta(p, &["approve", "ni"], false));
    let m = manifest("false");
    let o = orquesta_vars(
        p,
        &["run", "ni"],
        &[("FAKE_MANIFEST", m.as_str()), ("FAKE_QUESTION", "short")],
    );
    ok(&o);
    assert!(!decisions_of(p, "ni").contains("Q-1"));
}

#[test]
fn first_author_after_review_receives_start() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW and write it to `.orquesta-rev/audit/review.md`, shape: review, writes: [.orquesta-rev/audit/]}\n  - {name: author, harness: claude, model: m, session: new, task: IMPLEMENT, writes: [src/]}\n";
    propose(p, "ar1", combo);
    ok(&orquesta(p, &["approve", "ar1"], false));
    ok(&orquesta(p, &["run", "ar1"], false));
    let prompt = fs::read_to_string(job_dir(p, "ar1").join("02-author.prompt.md")).unwrap();
    assert!(
        prompt.contains("Before implementing, read the request"),
        "{prompt}"
    );
}

#[test]
fn deciding_on_approved_job_reopens_it() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "re1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["approve", "re1", "--seen"], false));
    ok(&orquesta(
        p,
        &["decide", "re1", "Q-1", "--answer", "x"],
        false,
    ));
    assert!(state(p).contains("run"), "{}", state(p));
    let t = job_yaml(&job_dir(p, "re1"));
    assert!(t.contains("previous_approvals"), "{t}");
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    assert!(registry.contains("reopened"), "{registry}");
}

#[test]
fn resend_the_same_answer_does_not_reopen_an_approved_job() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "re2", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(
        p,
        &["decide", "re2", "Q-1", "--answer", "x"],
        false,
    ));
    ok(&orquesta(p, &["approve", "re2", "--seen"], false));
    assert!(state(p).contains("approved"), "{}", state(p));

    ok(&orquesta(
        p,
        &["decide", "re2", "Q-1", "--answer", "x"],
        false,
    ));
    assert!(
        state(p).contains("approved"),
        "the same answer does not reopen: {}",
        state(p)
    );
    let t = job_yaml(&job_dir(p, "re2"));
    assert!(
        t.contains("approval:") && !t.contains("previous_approvals"),
        "{t}"
    );
}

#[test]
fn deciding_does_not_wait_for_run_in_progress() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "dc1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["approve", "dc1", "--seen"], false));
    let f = write_lock(p, "dc1", std::process::id(), "ui", "correr", unix_ago(5));
    f.lock().unwrap();

    let o = orquesta(p, &["decide", "dc1", "Q-1", "--answer", "x"], false);
    ok(&o);
    assert!(state(p).contains("run"), "{}", state(p));
    let t = job_yaml(&job_dir(p, "dc1"));
    assert!(t.contains("previous_approvals"), "{t}");
}

#[test]
fn deciding_does_not_launch_agents() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "nd1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["approve", "nd1", "--seen"], false));
    let before = fs::read_to_string(p.join("llamadas.log")).unwrap();
    ok(&orquesta(
        p,
        &["decide", "nd1", "Q-1", "--answer", "x"],
        false,
    ));
    let after = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(after, before);
}

#[test]
fn decisions_list_the_marks() {
    let d = build();
    let p = d.path();
    repo(p, "");
    fs::write(
        p.join("mark.rs"),
        format!("fn x() {{}}\n// {}: x\n", "ASSUMPTION(m1/Q-1)"),
    )
    .unwrap();
    ok(&orquesta_vars(
        p,
        &["new", "m1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    let o = orquesta(p, &["decisions", "m1"], false);
    ok(&o);
    let output = String::from_utf8_lossy(&o.stdout);
    assert!(
        output.contains("mark.rs") && output.contains(":2"),
        "{output}"
    );
}

#[test]
fn deciding_in_reviewed_suggests_a_working_command() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "rv1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    ok(&orquesta_value(
        p,
        &["review", "rv1"],
        "FAKE_QUESTION",
        "partial",
    ));
    let o = orquesta(p, &["decide", "rv1", "Q-1", "--answer", "x"], false);
    ok(&o);
    let output = String::from_utf8_lossy(&o.stdout);
    assert!(output.contains("orquesta fix rv1"), "{output}");
    assert!(!output.contains("orquesta continue rv1"), "{output}");
    ok(&orquesta(p, &["fix", "rv1"], false));
}

#[test]
fn delegating_next_author_answers_it() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "dl1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["decide", "dl1", "Q-1", "--delegate"], false));
    ok(&orquesta(p, &["continue", "dl1"], false));
    let ds = decisions_of(p, "dl1");
    assert!(
        ds.contains("Q-1") && ds.contains("delegated") && ds.contains("chose A"),
        "{ds}"
    );
}

#[test]
fn research_is_a_read_only_step() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "in1", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(p, &["research", "in1", "Q-1"], false));
    let ds = decisions_of(p, "in1");
    assert!(
        ds.contains("Q-1") && ds.contains("researched") && ds.contains("chose A"),
        "{ds}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let last_run = calls.lines().last().unwrap();
    assert!(!last_run.contains("--resume"), "{last_run}");
    let r = p.canonicalize().unwrap().display().to_string();
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker
        .lines()
        .find(|l| l.contains("questions/research"))
        .unwrap_or_else(|| panic!("the research step was not launched: {docker}"));
    assert!(
        run.contains(&format!("-v {r}:{r}:ro -w"))
            && run.contains(&format!("-v {r}/.orquesta:{r}/.orquesta:ro ")),
        "{run}"
    );
}

#[test]
fn fixing_by_decision_uses_new_session_and_lists_marks() {
    let d = build();
    let p = d.path();
    repo(p, "");
    fs::write(
        p.join("mark.rs"),
        "fn x() {}\n// ASSUMPTION(cd1/Q-1): keeps the assumption\n",
    )
    .unwrap();
    ok(&orquesta(
        p,
        &["new", "cd1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    // The second review leaves the question: the one from `new` would hold this one back.
    ok(&orquesta_vars(
        p,
        &["review", "cd1"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(
        p,
        &["decide", "cd1", "Q-1", "--assumption", "1..n"],
        false,
    ));
    ok(&orquesta(
        p,
        &["decide", "cd1", "Q-1", "--answer", "n..m"],
        false,
    ));
    ok(&orquesta(p, &["fix", "cd1", "--decision", "Q-1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let last_run = calls.lines().last().unwrap();
    assert!(!last_run.contains("--resume"), "{last_run}");
    assert!(last_run.contains("mark.rs"), "{last_run}");
    assert!(
        last_run.contains("1..n") && last_run.contains("n..m"),
        "{last_run}"
    );
}

#[test]
fn a_short_question_halts_any_step() {
    let d = build();
    let p = d.path();
    let combo = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
  - name: reviewer
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/reviewer/]
  - name: follow
    harness: claude
    model: m
    session: author
    task: ASK
    writes: [docs/]
  - name: review
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/review/]
";
    propose(p, "cp4", combo);
    ok(&orquesta(p, &["approve", "cp4"], false));
    let o = orquesta_vars(
        p,
        &["run", "cp4"],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_IF", "ASK")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(state(p).contains("halted"), "{}", state(p));
    let t = job_dir(p, "cp4");
    let halt = halt_reason(&t);
    assert!(halt.contains("ASK") || halt.contains("question"), "{halt}");
    let decisions = decisions_of(p, "cp4");
    assert!(decisions.contains("Are snapshots saved?"), "{decisions}");
}

#[test]
fn fixing_by_decision_with_assumption_asks_marks_of_that_decision() {
    let d = build();
    let p = d.path();
    repo(p, "");
    fs::write(
        p.join("mark.rs"),
        "fn x() {}\n// ASSUMPTION(cs2/Q-1): keeps the assumption\n",
    )
    .unwrap();
    ok(&orquesta_vars(
        p,
        &["new", "cs2", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "partial"), ("FAKE_QUESTION_IF", REVIEWER)],
    ));
    ok(&orquesta(
        p,
        &["decide", "cs2", "Q-1", "--answer", "1..n"],
        false,
    ));
    ok(&orquesta(
        p,
        &["decide", "cs2", "Q-1", "--assumption", "2..n"],
        false,
    ));
    ok(&orquesta(p, &["fix", "cs2", "--decision", "Q-1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let last_run = calls.lines().last().unwrap();
    assert!(last_run.contains("mark.rs"), "{last_run}");
    assert!(last_run.contains("ASSUMPTION(cs2/Q-1)"), "{last_run}");
}
