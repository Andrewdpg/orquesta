//! DAG, combination and step execution.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;

use std::fs;

#[test]
fn a_simple_dag_runs_in_parallel_and_the_join_waits_for_its_branches() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [.orquesta-b/], depends_on: []}\n  - {name: c, harness: claude, model: m, session: new, task: TASK_C, writes: [.orquesta-c/], depends_on: [a, b]}\n";
    propose(p, "d1", combo);
    ok(&orquesta(p, &["approve", "d1"], false));
    let marks = p.join("marks");
    fs::create_dir_all(&marks).unwrap();
    let o = orquesta_vars(
        p,
        &["run", "d1", "--parallel", "2"],
        &[("FAKE_DAG", marks.to_str().unwrap())],
    );
    ok(&o);
    for m in ["a-start", "b-start", "a-done", "b-done", "c-start"] {
        assert!(marks.join(m).exists(), "missing {m}");
    }
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "d1"))).unwrap();
    for n in ["a", "b", "c"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
    assert!(job_yaml(&job_dir(p, "d1")).contains("stage: run"));
}

#[test]
fn dynamic_queue_launches_join_without_waiting_long_independent_branch() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - name: long\n    harness: claude\n    model: m\n    session: new\n    task: TASK_LONG\n    writes: [.orquesta-a/]\n    depends_on: []\n  - name: short\n    harness: claude\n    model: m\n    session: new\n    task: TASK_SHORT\n    writes: [.orquesta-b/]\n    depends_on: []\n  - name: join\n    harness: claude\n    model: m\n    session: new\n    task: TASK_JOIN\n    writes: [.orquesta-c/]\n    depends_on: [short]\n";
    propose(p, "dyn", combo);
    ok(&orquesta(p, &["approve", "dyn"], false));
    let marks = p.join("order");
    fs::create_dir_all(&marks).unwrap();
    ok(&orquesta_vars(
        p,
        &["run", "dyn", "--parallel", "2"],
        &[("FAKE_ORDER", marks.to_str().unwrap())],
    ));
    assert!(
        marks.join("c-start").exists(),
        "the join must start before the long branch finishes"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "dyn"))).unwrap();
    for n in ["long", "short", "join"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
}

#[test]
fn a_dag_with_measured_author_instrument_and_review_runs_and_leaves_marks() {
    let d = build();
    let p = d.path();
    repo(p, "");
    fs::create_dir_all(p.join("tests")).unwrap();
    let combo = "steps:\n  - name: instrument\n    harness: claude\n    model: m\n    session: new\n    task: WRITE_INSTRUMENT\n    writes: [tests/, .orquesta-instrument/]\n    instrument: true\n    depends_on: []\n  - name: author\n    harness: claude\n    model: m\n    session: new\n    task: IMPLEMENT\n    writes: [.]\n    measures: instrument\n    experiment: true\n    mutation: echo {files} > mutated.out\n    depends_on: [instrument]\n  - name: audit\n    harness: claude\n    model: m\n    session: new\n    task: REVIEW and write in `.orquesta-review/revisar/review.md`\n    shape: review\n    writes: [.orquesta-review/revisar/]\n    depends_on: [author]\n";
    propose(p, "di", combo);
    ok(&orquesta(p, &["approve", "di"], false));
    let m = manifest("test -f hecho.txt");
    ok(&orquesta_vars(
        p,
        &["run", "di"],
        &[("FAKE_MANIFEST", m.as_str())],
    ));
    let t = job_dir(p, "di");
    assert!(
        has_mark(&t, "instrument-instrument.hecho"),
        "the instrument left its mark"
    );
    assert!(
        fs::read_to_string(p.join("mutated.out"))
            .unwrap()
            .contains("hecho.txt")
    );
    let state: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    for n in ["instrument", "author", "audit"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }

    // Deleting the state must not re-run the instrument: its mark is the truth and the implementation
    // already exists. The author and the review do run again from scratch.
    let before = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .filter(|l| l.contains("WRITE_INSTRUMENT"))
        .count();
    remove_progress(&t, true, |n| {
        n.starts_with("hecho-") || n.starts_with("foto-")
    });
    let y = job_yaml(&t).replace("stage: run", "stage: ready");
    write_job_yaml(&t, &y);
    ok(&orquesta_vars(
        p,
        &["run", "di"],
        &[("FAKE_MANIFEST", m.as_str())],
    ));
    let after = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .filter(|l| l.contains("WRITE_INSTRUMENT"))
        .count();
    assert_eq!(
        before, after,
        "the instrument is not repeated while its mark is valid"
    );
}

#[test]
fn a_fanout_dag_runs_its_approaches_and_then_the_join() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - name: idea\n    harness: claude\n    model: m\n    session: new\n    task: TASK_IDEA\n    divergence: [generalize, change-deliverable, eliminate]\n    depends_on: []\n  - name: c\n    harness: claude\n    model: m\n    session: new\n    task: TASK_C\n    writes: [.orquesta-c/]\n    depends_on: [idea]\n";
    propose(p, "f1", combo);
    ok(&orquesta(p, &["approve", "f1"], false));
    ok(&orquesta(p, &["run", "f1", "--parallel", "2"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        5,
        "three approaches, the judge and the join: {calls}"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "f1"))).unwrap();
    assert_eq!(state["nodes"]["idea"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["c"]["state"], "done", "{state}");
    let proposals = fs::read_dir(p.join(".orquesta-divergence/idea"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("proposal.md").is_file())
        .count();
    assert_eq!(proposals, 3, "three proposals were left");
}

#[test]
fn a_dag_gate_halts_globally_and_the_next_run_continues() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_GATE_A, writes: [.orquesta-a/], produces: [.orquesta-a/salida.md], depends_on: []}\n  - {name: g, approves: a, depends_on: [a]}\n  - {name: c, harness: claude, model: m, session: new, task: TASK_GATE_C, writes: [.orquesta-c/], depends_on: [a]}\n";
    propose(p, "g1", combo);
    ok(&orquesta(p, &["approve", "g1"], false));
    let o = orquesta(p, &["run", "g1", "--parallel", "2"], false);
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        1,
        "the gate must not launch C"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "g1"))).unwrap();
    assert_eq!(state["nodes"]["a"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["g"]["state"], "pending", "{state}");
    assert_eq!(state["nodes"]["c"]["state"], "pending", "{state}");
    assert!(job_yaml(&job_dir(p, "g1")).contains("stage: wait"));

    ok(&orquesta(p, &["approve", "g1"], false));
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "g1"))).unwrap();
    assert_eq!(state["nodes"]["g"]["state"], "done", "{state}");
    assert!(job_yaml(&job_dir(p, "g1")).contains("stage: ready"));

    ok(&orquesta(p, &["run", "g1", "--parallel", "2"], false));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        2,
        "only C is left"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "g1"))).unwrap();
    for n in ["a", "g", "c"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
    assert!(job_yaml(&job_dir(p, "g1")).contains("stage: run"));
}

#[test]
fn a_ready_gate_drains_what_is_in_flight() {
    let d = build();
    let p = d.path();
    // `long` sleeps for a second and `short` finishes right away. When `short` finishes, the gate
    // is already ready while `long` is still in flight: nothing new is dispatched and it waits for
    // `long` to finish.
    let combo = "steps:\n  - {name: long, harness: claude, model: m, session: new, task: TASK_LONG, writes: [.orquesta-c/], depends_on: []}\n  - {name: short, harness: claude, model: m, session: new, task: TASK_GATE_A TASK_SHORT, writes: [.orquesta-a/], produces: [.orquesta-a/salida.md], depends_on: []}\n  - {name: g, approves: short, depends_on: [short]}\n";
    propose(p, "gd", combo);
    ok(&orquesta(p, &["approve", "gd"], false));
    let marks = p.join("order-gd");
    fs::create_dir_all(&marks).unwrap();
    let o = orquesta_vars(
        p,
        &["run", "gd", "--parallel", "2"],
        &[("FAKE_ORDER", marks.to_str().unwrap())],
    );
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        marks.join("a-done").exists(),
        "the in-flight node finishes while draining"
    );
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        2,
        "no new node is launched after the gate"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "gd"))).unwrap();
    assert_eq!(state["nodes"]["long"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["short"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["g"]["state"], "pending", "{state}");
    assert!(job_yaml(&job_dir(p, "gd")).contains("stage: wait"));
}

#[test]
fn a_dag_node_with_author_session_continues_with_the_first_author_note() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: TASK_A, writes: [.orquesta-a/], depends_on: []}\n  - {name: fix, harness: claude, model: m, session: author, task: TASK_B, writes: [.orquesta-b/], depends_on: [author]}\n";
    propose(p, "d4", combo);
    ok(&orquesta(p, &["approve", "d4"], false));
    ok(&orquesta(p, &["run", "d4", "--parallel", "2"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    assert!(
        !lines[1].contains("--resume") && lines[1].contains("NOTE from author"),
        "continues with the author's note, in a new session: {calls}"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "d4"))).unwrap();
    assert_eq!(state["nodes"]["author"]["session"], "ses-author", "{state}");
}

#[test]
fn a_failure_in_a_branch_halts_the_dispatch_and_does_not_launch_the_join() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [.orquesta-b/], depends_on: []}\n  - {name: c, harness: claude, model: m, session: new, task: TASK_C, writes: [.orquesta-c/], depends_on: [a, b]}\n";
    propose(p, "d2", combo);
    ok(&orquesta(p, &["approve", "d2"], false));
    let marks = p.join("marks2");
    fs::create_dir_all(&marks).unwrap();
    let o = orquesta_vars(
        p,
        &["run", "d2", "--parallel", "2"],
        &[
            ("FAKE_DAG", marks.to_str().unwrap()),
            ("FAKE_DAG_FAILS", "1"),
        ],
    );
    assert_ne!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        !marks.join("c-start").exists(),
        "the join must not launch after a failure"
    );
    assert!(job_yaml(&job_dir(p, "d2")).contains("stage: halted"));
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "d2"))).unwrap();
    assert_eq!(state["nodes"]["a"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["b"]["state"], "failed", "{state}");
    assert_eq!(state["nodes"]["c"]["state"], "pending", "{state}");

    // The retry keeps A and runs only B and the join again.
    ok(&orquesta_vars(
        p,
        &["run", "d2", "--parallel", "2"],
        &[("FAKE_DAG", marks.to_str().unwrap())],
    ));
    assert!(
        marks.join("c-start").exists(),
        "the join runs after the retry"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "d2"))).unwrap();
    for n in ["a", "b", "c"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
}

#[test]
fn a_pause_between_waves_resumes_without_repeating_what_was_done() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [.orquesta-b/], depends_on: []}\n  - {name: c, harness: claude, model: m, session: new, task: TASK_C, writes: [.orquesta-c/], depends_on: [a, b]}\n";
    propose(p, "d3", combo);
    ok(&orquesta(p, &["approve", "d3"], false));
    let marks = p.join("marks3");
    fs::create_dir_all(&marks).unwrap();
    let pause_file = job_dir(p, "d3").join("pause");
    let o = orquesta_vars(
        p,
        &["run", "d3", "--parallel", "2"],
        &[
            ("FAKE_DAG", marks.to_str().unwrap()),
            ("FAKE_DAG_PAUSE", pause_file.to_str().unwrap()),
        ],
    );
    assert_eq!(
        o.status.code(),
        Some(6),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        !marks.join("c-start").exists(),
        "the join must not launch with the requested pause"
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "d3"))).unwrap();
    assert_eq!(state["nodes"]["a"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["b"]["state"], "done", "{state}");
    assert_eq!(state["nodes"]["c"]["state"], "pending", "{state}");
    assert!(job_yaml(&job_dir(p, "d3")).contains("stage: paused"));

    ok(&orquesta_vars(
        p,
        &["resume", "d3", "--parallel", "2"],
        &[("FAKE_DAG", marks.to_str().unwrap())],
    ));
    assert!(marks.join("c-start").exists(), "resuming must run the join");
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "d3"))).unwrap();
    for n in ["a", "b", "c"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
    assert!(job_yaml(&job_dir(p, "d3")).contains("stage: run"));
}

#[test]
fn a_combination_runs_alone_after_approved() {
    let d = build();
    let p = d.path();
    propose(p, "c1", COMBINATION);
    assert!(!p.join("llamadas.log").exists(), "proposing runs no agent");
    assert!(state(p).contains("proposal"));
    ok(&orquesta(p, &["approve", "c1"], false));
    ok(&orquesta(p, &["run", "c1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    assert!(
        !lines[0].contains("--resume")
            && !lines[1].contains("--resume")
            && lines[1].contains("NOTE from author"),
        "{calls}"
    );
    assert!(
        job_dir(p, "c1").join("01-author.prompt.md").is_file(),
        "the exact prompt stays next to the log"
    );
    assert!(state(p).contains("run"), "{}", state(p));
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    assert!(
        registry.contains("\"c1\"") && registry.contains("as_is"),
        "{registry}"
    );
    // Run, then approve the job as always.
    ok(&orquesta(p, &["approve", "c1"], false));
    assert!(state(p).contains("approved"));
}

#[test]
fn an_edited_combination_after_approved_does_not_run() {
    let d = build();
    let p = d.path();
    propose(p, "c2", COMBINATION);
    ok(&orquesta(p, &["approve", "c2"], false));
    let dir = job_dir(p, "c2");
    write_plan(
        &dir,
        "combination.yaml",
        &format!("{} ", plan_yaml(&dir, "combination.yaml")),
    );
    let o = orquesta(p, &["run", "c2"], false);
    assert_eq!(
        o.status.code(),
        Some(4),
        "own code: it must be approved again"
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("approve it again"));
    assert!(!p.join("llamadas.log").exists(), "nothing ran");
    assert!(state(p).contains("proposal"));
}

#[test]
fn editing_before_approving_is_recorded() {
    let d = build();
    let p = d.path();
    propose(p, "c3", COMBINATION);
    let dir = job_dir(p, "c3");
    write_plan(
        &dir,
        "combination.yaml",
        &plan_yaml(&dir, "combination.yaml").replace("IMPLEMENT one", "IMPLEMENT one y tres"),
    );
    ok(&orquesta(p, &["approve", "c3"], false));
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    assert!(
        registry.contains("edited") && registry.contains("\"changed_lines\":1"),
        "{registry}"
    );
}

#[test]
fn reject_a_proposal_is_recorded_and_does_not_run() {
    let d = build();
    let p = d.path();
    propose(p, "c5", COMBINATION);
    ok(&orquesta(
        p,
        &["reject", "c5", "missing the instrument"],
        false,
    ));
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    assert!(
        registry.contains("rejected") && registry.contains("missing the instrument"),
        "{registry}"
    );
    assert_eq!(
        orquesta(p, &["run", "c5"], false).status.code(),
        Some(64),
        "not approved does not run"
    );
}

#[test]
fn running_resumes_the_step_that_was_cut() {
    let d = build();
    let p = d.path();
    propose(p, "c4", COMBINATION);
    ok(&orquesta(p, &["approve", "c4"], false));
    assert_eq!(
        orquesta_value(p, &["run", "c4"], "FAKE_LIMIT_IF", "FOLLOW")
            .status
            .code(),
        Some(70)
    );
    ok(&orquesta(p, &["run", "c4"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert_eq!(
        calls.lines().filter(|l| !l.contains("--resume")).count(),
        2,
        "the author is not repeated: {calls}"
    );
    let last_run = calls.lines().last().unwrap();
    assert!(
        last_run.contains("--resume ses-author") && !last_run.contains("You are continuing a job"),
        "the cut step resumes its session: {last_run}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn running_with_json_reports_halt_with_code_3() {
    let d = build();
    let p = d.path();
    let with_gate = format!(
        "{COMBINATION}    after:\n      - name: tests\n        command: echo red; exit 1\n        wait: pass\n"
    );
    propose(p, "c6", &with_gate);
    ok(&orquesta(p, &["approve", "c6"], false));
    let o = orquesta(p, &["run", "c6", "--json"], false);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["reason"], "gate");
    assert_eq!(v["stage"], "halted");
    assert_eq!(v["step"], "02-second");
    assert!(
        v["evidence"].as_str().unwrap().contains("expected pass")
            && v["evidence"].as_str().unwrap().contains("red"),
        "{v}"
    );

    let e: serde_json::Value =
        serde_json::from_slice(&orquesta(p, &["status", "--json"], false).stdout).unwrap();
    assert_eq!(e[0]["job"], "c6");
    assert_eq!(e[0]["stage"], "halted");
    assert_eq!(e[0]["runs"], 2);
}

#[test]
fn two_root_nodes_in_parallel_reserve_distinct_log_names() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [.orquesta-b/], depends_on: []}\n";
    propose(p, "dlog", combo);
    ok(&orquesta(p, &["approve", "dlog"], false));
    ok(&orquesta(p, &["run", "dlog", "--parallel", "2"], false));
    let mut logs: Vec<String> = fs::read_dir(job_dir(p, "dlog"))
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".jsonl"))
        .collect();
    logs.sort();
    assert_eq!(logs, vec!["01-a.jsonl", "02-b.jsonl"], "{logs:?}");
}

#[test]
fn an_external_change_to_a_runner_field_survives_the_run() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: long, harness: claude, model: m, session: new, task: TASK_LONG, writes: [.orquesta-a/], depends_on: []}\n";
    propose(p, "ext", combo);
    ok(&orquesta(p, &["approve", "ext"], false));
    let serial = p.join("serial");
    fs::create_dir_all(&serial).unwrap();
    let path = format!("{}:{}", bin().display(), std::env::var("PATH").unwrap());
    let mut c = common::cli();
    c.args(["run", "ext"])
        .current_dir(p)
        .env("PATH", path)
        .env("HOME", p)
        .env_remove("XDG_DATA_HOME")
        .env("CLAUDE_CODE_OAUTH_TOKEN", TOKEN)
        .env("FAKE_SERIAL", serial.to_str().unwrap());
    let child = c.spawn().unwrap();
    // Wait for the agent to start: that way the job's copy is already loaded and the edit is truly
    // external. Afterwards, the long step sleeps for a second, which leaves time to write.
    let start = std::time::Instant::now();
    loop {
        let calls = fs::read_to_string(p.join("llamadas.log")).unwrap_or_default();
        if calls.contains("TASK_LONG") {
            break;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "the step did not start"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let dir = job_dir(p, "ext");
    let mut text = job_yaml(&dir);
    text.push_str("max_cost: 9.5\n");
    write_job_yaml(&dir, &text);
    let o = child.wait_with_output().unwrap();
    assert!(
        o.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let saved = job_yaml(&dir);
    assert!(
        saved.contains("max_cost: 9.5"),
        "the field the runner does not own is kept: {saved}"
    );
}

#[test]
fn with_two_failures_first_is_reported_in_english_and_spanish() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A TASK_LONG, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [.orquesta-b/], depends_on: []}\n";
    propose(p, "d2f", combo);
    ok(&orquesta(p, &["approve", "d2f"], false));
    let marks = p.join("marks2f");
    let serial = p.join("serial2f");
    fs::create_dir_all(&marks).unwrap();
    fs::create_dir_all(&serial).unwrap();
    let o = orquesta_vars(
        p,
        &["run", "d2f", "--parallel", "2"],
        &[
            ("FAKE_DAG", marks.to_str().unwrap()),
            ("FAKE_DAG_FAILS", "1"),
            ("FAKE_SERIAL", serial.to_str().unwrap()),
            ("FAKE_SHUTDOWN", "1"),
        ],
    );
    assert_ne!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let halt = halt_reason(&job_dir(p, "d2f"));
    assert!(
        halt.contains("node `b` failed"),
        "the first failure is the one reported: {halt}"
    );
    let halt_es = halt_reason_in(&job_dir(p, "d2f"), "es");
    assert!(halt_es.contains("el nodo `b` falló"), "{halt_es}");
}

#[test]
fn an_assembly_error_does_not_write_the_failed_node_to_dag_state() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: i1, harness: claude, model: m, session: new, task: WRITE_INSTRUMENT, writes: [.orquesta-instrument/], instrument: true, depends_on: []}\n";
    propose(p, "disp", combo);
    ok(&orquesta(p, &["approve", "disp"], false));
    let m = manifest("test -f hecho.txt");
    ok(&orquesta_vars(
        p,
        &["run", "disp"],
        &[("FAKE_MANIFEST", m.as_str())],
    ));
    // Renaming the instrument leaves its old mark: when the plan runs again it is rejected before
    // dispatching. As in the previous run, that error is not written to `state.json`.
    for file in ["combination.yaml", "combination.approved.yaml"] {
        let dir = job_dir(p, "disp");
        let text = plan_yaml(&dir, file).replace("name: i1", "name: i2");
        write_plan(&dir, file, &text);
    }
    let job = job_dir(p, "disp");
    let text = job_yaml(&job).replace("stage: run", "stage: ready");
    write_job_yaml(&job, &text);
    let o = orquesta_vars(p, &["run", "disp"], &[("FAKE_MANIFEST", m.as_str())]);
    assert_ne!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "disp"))).unwrap();
    assert_eq!(state["nodes"]["i2"]["state"], "pending", "{state}");
}

#[test]
fn a_growth_alongside_a_failure_reports_the_failure() {
    let d = build();
    let p = d.path();
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A, writes: [.orquesta-a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [.orquesta-b/], depends_on: []}\n";
    propose(p, "gf", combo);
    ok(&orquesta(p, &["approve", "gf"], false));
    let marks = p.join("marksgf");
    fs::create_dir_all(&marks).unwrap();
    let grow = "why: research is needed\nsteps:\n  - name: research\n    harness: claude\n    model: m\n    session: new\n    task: INVESTIGATE_GF\n    writes: [.orquesta-research/]\n";
    let o = orquesta_vars(
        p,
        &["run", "gf", "--parallel", "2"],
        &[
            ("FAKE_DAG", marks.to_str().unwrap()),
            ("FAKE_DAG_FAILS", "1"),
            ("FAKE_GROW", grow),
            ("FAKE_GROW_STEP", "a"),
        ],
    );
    assert_eq!(
        o.status.code(),
        Some(70),
        "an applied growth does not hide the failure: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let job = job_yaml(&job_dir(p, "gf"));
    assert!(job.contains("stage: halted"), "{job}");
    let halt = halt_reason(&job_dir(p, "gf"));
    assert!(halt.contains("node `b` failed"), "{halt}");
}

#[test]
fn a_pause_and_a_plan_edit_discard_the_growth_as_before() {
    let d = build();
    let p = d.path();
    // `a` asks to grow and is still in flight; `b` finishes after the test writes the pause and edits
    // the plan. At that moment both things are seen at once, but the pause must not erase the edit
    // mark: `a`'s request is discarded and the combination is not rewritten.
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: TASK_A TASK_LONG, writes: [src/a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B TASK_SHORT, writes: [src/b/], depends_on: []}\n";
    propose(p, "gp", combo);
    ok(&orquesta(p, &["approve", "gp"], false));
    let marks = p.join("marks-gp");
    let serial = p.join("serial-gp");
    let order = p.join("order-gp");
    fs::create_dir_all(&marks).unwrap();
    fs::create_dir_all(&serial).unwrap();
    fs::create_dir_all(&order).unwrap();
    let pause_file = job_dir(p, "gp").join("pause");
    let grow = "why: research is needed\nsteps:\n  - name: research\n    harness: claude\n    model: m\n    session: new\n    task: INVESTIGATE_GP\n    writes: [.orquesta-research/]\n";
    let path = format!("{}:{}", bin().display(), std::env::var("PATH").unwrap());
    let mut c = common::cli();
    c.args(["run", "gp", "--parallel", "2"])
        .current_dir(p)
        .env("PATH", path)
        .env("HOME", p)
        .env_remove("XDG_DATA_HOME")
        .env("CLAUDE_CODE_OAUTH_TOKEN", TOKEN)
        .env("FAKE_DAG", marks.to_str().unwrap())
        .env("FAKE_DAG_PAUSE", pause_file.to_str().unwrap())
        .env("FAKE_SERIAL", serial.to_str().unwrap())
        .env("FAKE_ORDER", order.to_str().unwrap())
        .env("FAKE_GROW", grow)
        .env("FAKE_GROW_STEP", "a");
    let child = c.spawn().unwrap();
    let start = std::time::Instant::now();
    while !pause_file.exists() {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "the nodes did not start"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let dir = job_dir(p, "gp");
    let mut text = plan_yaml(&dir, "combination.yaml");
    text.push_str("# edited while running\n");
    write_plan(&dir, "combination.yaml", &text);
    let o = child.wait_with_output().unwrap();
    assert_eq!(
        o.status.code(),
        Some(6),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let saved = plan_yaml(&dir, "combination.yaml");
    assert!(
        saved.contains("# edited while running"),
        "growth does not overwrite the edit: {saved}"
    );
    assert!(
        !saved.contains("research"),
        "the request that HEAD discarded is not applied: {saved}"
    );
    let history = history_jsonl(&job_dir(p, "gp"));
    assert!(history.contains("discarded"), "{history}");
}
