//! Checking, proposals and testing the environment.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;

use std::fs;

#[test]
fn new_warns_what_is_missing_to_declare() {
    let d = build();
    let p = d.path();
    let o = orquesta(
        p,
        &["new", "av1", "--harness", "claude", "--model", "m", "x"],
        false,
    );
    ok(&o);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("does not declare checks") && err.contains("base image"),
        "{err}"
    );
}

#[test]
fn checking_does_not_launch_agents_and_records() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "c1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(o.status.code(), Some(3));
    fs::write(p.join("arreglado"), "x").unwrap();
    let before = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .count();
    let o = orquesta(p, &["check", "c1"], false);
    ok(&o);
    assert!(String::from_utf8_lossy(&o.stdout).contains("pass"));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        before
    );
    let yaml = job_yaml(&job_dir(p, "c1"));
    assert!(yaml.contains("state: pass"), "{yaml}");
    assert!(state(p).contains("baselines"), "{}", state(p));
}

#[test]
fn approving_with_red_baselines_asks_ack_and_records_it() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "a1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    // The baselines are declared after running and are left red without moving the stage: checking
    // measures them, and approving has to ask the person to see them.
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    let o = orquesta(p, &["check", "a1"], false);
    assert_eq!(o.status.code(), Some(3));
    let o = orquesta(p, &["approve", "a1"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("--seen"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(p, &["approve", "a1", "--seen"], false));
    let yaml = job_yaml(&job_dir(p, "a1"));
    assert!(yaml.contains("failing_baselines"), "{yaml}");
}

#[test]
fn review_with_red_baselines_is_allowed_and_the_reviewer_sees_it() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "r1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    fs::write(p.join("AGENTS.md"), "Conventions.\n").unwrap();
    write_baselines(
        p,
        "guidelines: [AGENTS.md]\nchecks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    let o = orquesta(p, &["check", "r1"], false);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let o = orquesta(p, &["review", "r1"], false);
    assert_eq!(
        o.status.code(),
        Some(3),
        "the review runs even though the baselines stay red: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let line = calls.lines().last().unwrap();
    assert!(
        line.contains("they do not comply") && line.contains("AGENTS.md"),
        "{line}"
    );
}

const COMBINATION_ONE_AUTHOR: &str = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [docs/]
";

#[test]
fn a_combination_with_red_baselines_halts_at_the_end() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    propose(p, "cb1", COMBINATION_ONE_AUTHOR);
    ok(&orquesta(p, &["approve", "cb1"], false));
    let o = orquesta_vars(p, &["run", "cb1"], &[("FAKE_BASELINES_STUBBORN", "1")]);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(state(p).contains("halted"), "{}", state(p));
    let halt = halt_reason(&job_dir(p, "cb1"));
    assert!(halt.contains("fix"), "{halt}");
}

#[test]
fn checking_unblocks_combination_halted_by_baselines() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    propose(p, "cb2", COMBINATION_ONE_AUTHOR);
    ok(&orquesta(p, &["approve", "cb2"], false));
    assert_eq!(
        orquesta_vars(p, &["run", "cb2"], &[("FAKE_BASELINES_STUBBORN", "1")])
            .status
            .code(),
        Some(3)
    );
    // The step ended well even though the baselines came out red: it has a saved mark and session.
    let t = job_dir(p, "cb2");
    assert!(has_mark(&t, "paso-author.hecho"));
    let yaml = job_yaml(&t);
    assert!(yaml.contains("author_session: ses-author"), "{yaml}");
    let dag_state: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    assert_eq!(dag_state["nodes"]["author"]["state"], "done", "{dag_state}");
    fs::write(p.join("arreglado"), "x").unwrap();
    let before = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .count();
    let o = orquesta(p, &["check", "cb2"], false);
    ok(&o);
    // Unblocked: the author wrote the project, so the review the plan adds is still to run.
    assert!(state(p).contains("ready"), "{}", state(p));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        before
    );
    let dag_state: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    assert!(
        dag_state.get("pending_baselines").is_none(),
        "no pending baselines remain: {dag_state}"
    );
}

#[test]
fn a_dag_also_checks_at_the_end() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: IMPLEMENT TASK_A, writes: [docs/a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: TASK_B, writes: [docs/b/], depends_on: []}\n  - {name: c, harness: claude, model: m, session: new, task: TASK_C, writes: [docs/c/], depends_on: [a, b]}\n";
    propose(p, "cb3", combo);
    ok(&orquesta(p, &["approve", "cb3"], false));
    let o = orquesta_vars(
        p,
        &["run", "cb3", "--parallel", "2"],
        &[("FAKE_BASELINES_STUBBORN", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(state(p).contains("halted"), "{}", state(p));
}

#[test]
fn a_combination_without_changes_does_not_run_the_baselines() {
    let d = build();
    let p = d.path();
    repo(p, "");
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    let combo = "steps:\n  - name: author\n    harness: claude\n    model: m\n    session: new\n    task: NOTHING\n    writes: [.orquesta-author/]\n";
    propose(p, "cb4", combo);
    ok(&orquesta(p, &["approve", "cb4"], false));
    ok(&orquesta(p, &["run", "cb4"], false));
    let t = job_dir(p, "cb4");
    let logs: Vec<String> = fs::read_dir(&t)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    assert!(!logs.iter().any(|n| n.contains("-bases-")), "{logs:?}");
    assert!(
        !has_mark(&t, "foto-author.json"),
        "the step's snapshot is discarded when the step ends"
    );
    let yaml = job_yaml(&t);
    assert!(!yaml.contains("baselines:"), "{yaml}");
}

#[test]
fn a_combination_that_changes_reruns_the_baselines_and_leaves_them_green() {
    let d = build();
    let p = d.path();
    repo(p, "");
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    propose(p, "cb5", COMBINATION_ONE_AUTHOR);
    ok(&orquesta(p, &["approve", "cb5"], false));
    assert_eq!(
        orquesta_vars(p, &["run", "cb5"], &[("FAKE_BASELINES_STUBBORN", "1")])
            .status
            .code(),
        Some(3)
    );
    let t = job_dir(p, "cb5");
    fs::write(p.join("arreglado"), "x").unwrap();
    let o = orquesta(p, &["run", "cb5"], false);
    ok(&o);
    let output = String::from_utf8_lossy(&o.stdout);
    assert!(
        output.contains("baselines") && output.contains("pass"),
        "{output}"
    );
    assert!(
        !has_mark(&t, "foto-author.json"),
        "the step's snapshot is discarded when the step ends green"
    );
    let yaml = job_yaml(&t);
    assert!(yaml.contains("state: pass"), "{yaml}");
}

#[test]
fn checking_does_not_unblock_halt_not_from_baselines() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    propose(p, "cb6", COMBINATION_ONE_AUTHOR);
    ok(&orquesta(p, &["approve", "cb6"], false));
    let o = orquesta_vars(p, &["run", "cb6"], &[("FAKE_REJECTION_IF", "IMPLEMENT")]);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(orquesta(p, &["check", "cb6"], false).status.code(), Some(3));
    fs::write(p.join("arreglado"), "x").unwrap();
    ok(&orquesta(p, &["check", "cb6"], false));
    let yaml = job_yaml(&job_dir(p, "cb6"));
    assert!(yaml.contains("stage: halted"), "{yaml}");
}

#[test]
fn propose_leaves_the_proposal_untouched_orquesta() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        false,
    ));
    let t = job_dir(p, "preparation-1");
    assert!(t.join("proposal/baselines.yaml").exists());
    assert!(t.join("proposal/why.md").exists());
    assert!(!p.join(".orquesta/baselines.yaml").exists());
    let yaml = job_yaml(&t);
    assert!(yaml.contains("preparation: true"), "{yaml}");
}

#[test]
fn an_invalid_proposal_is_asked_to_fix_once() {
    let d = build();
    let p = d.path();
    let o = orquesta_env(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        "FAKE_BAD_PREPARATION",
    );
    ok(&o);
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    assert!(lines[1].contains("--resume"), "{}", lines[1]);
}

#[test]
fn a_proposal_with_invalid_files_is_asked_to_fix_once() {
    let d = build();
    let p = d.path();
    let services = "- name: router\n  image: python:3\n  port: 8000\n  files:\n    - { from: /no/such.py, to: /srv/s.py }\n";
    let o = orquesta_vars(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        &[("FAKE_SERVICES_PROPOSAL", services)],
    );
    ok(&o);
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 2, "{calls}");
    assert!(lines[1].contains("--resume"), "{}", lines[1]);
}

#[test]
fn no_two_open_proposals() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        false,
    ));
    let before = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .count();
    let o = orquesta(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        false,
    );
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("preparation-1"), "{err}");
    let after = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .count();
    assert_eq!(before, after, "no other agent was launched");
}

#[test]
fn a_proposal_is_not_reviewed() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        false,
    ));
    assert_eq!(
        orquesta(p, &["review", "preparation-1"], false)
            .status
            .code(),
        Some(64)
    );
}

#[test]
fn a_proposal_does_not_check_the_baselines() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        false,
    ));
    write_baselines(p, "checks:\n  - { name: x, command: 'true' }\n");
    let o = orquesta(p, &["check", "preparation-1"], false);
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("preparation proposal"), "{err}");
    let yaml = job_yaml(&job_dir(p, "preparation-1"));
    assert!(!yaml.contains("state: pass"), "{yaml}");
}

#[test]
fn an_agent_that_fails_leaves_the_proposal_visible() {
    let d = build();
    let p = d.path();
    let o = orquesta_env(
        p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        "FAKE_SHUTDOWN",
    );
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let yaml = job_yaml(&job_dir(p, "preparation-1"));
    assert!(yaml.contains("preparation: true"), "{yaml}");
}

#[test]
fn two_proposals_at_once_do_not_open_two_jobs() {
    let d = build();
    let p = d.path().to_path_buf();
    let mark = p.join("agent-started");
    let thread_mark = mark.clone();
    let p_thread = p.clone();
    let first = thread(move || {
        orquesta_vars(
            &p_thread,
            &["prepare", "propose", "--harness", "claude", "--model", "m"],
            &[("FAKE_SLOW_PREPARATION", thread_mark.to_str().unwrap())],
        )
    });
    let mut wait = 0;
    while !mark.exists() && wait < 100 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        wait += 1;
    }
    assert!(mark.exists(), "the first agent did not start");
    let second = orquesta(
        &p,
        &["prepare", "propose", "--harness", "claude", "--model", "m"],
        false,
    );
    assert_eq!(second.status.code(), Some(75));
    let err = String::from_utf8_lossy(&second.stderr);
    // The owner does not launch an action in a project that already has another one running (12b-6).
    assert!(err.contains("already has an action in progress"), "{err}");
    ok(&first.join().unwrap());
    let jobs = fs::read_dir(jobs_dir(&p))
        .unwrap()
        .flatten()
        .filter(|e| job_exists(&e.path()))
        .count();
    assert_eq!(jobs, 1, "only one proposal was left");
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn probe_passes_and_records_it() {
    let d = build();
    let p = d.path();
    write_baselines(p, "checks:\n  - { name: healthy, command: 'true' }\n");
    ok(&orquesta(p, &["prepare", "test"], false));
    let last_run = fs::read_to_string(state_of(p).join("preparation/last.yaml")).unwrap();
    assert!(last_run.contains("pass"), "{last_run}");
}

#[test]
fn probe_with_red_check_fails() {
    let d = build();
    let p = d.path();
    write_baselines(p, "checks:\n  - { name: red, command: 'exit 1' }\n");
    assert_eq!(
        orquesta(p, &["prepare", "test"], false).status.code(),
        Some(3)
    );
}

#[test]
fn probe_with_red_environment_could_not_run() {
    let d = build();
    let p = d.path();
    write_baselines(p, "environment:\n  - { name: red, command: 'exit 1' }\n");
    assert_eq!(
        orquesta(p, &["prepare", "test"], false).status.code(),
        Some(7)
    );
}

/// Testing takes the project for itself alone: while the owner runs another project action (here, a
/// `new` whose agent has not finished yet), it is refused (12b-6: the owner's registry excludes it).
#[test]
fn probe_refuses_while_project_action_runs() {
    let d = build();
    let p = d.path().to_path_buf();
    write_baselines(&p, "checks:\n  - { name: healthy, command: 'true' }\n");
    let serial = p.join("serial");
    fs::create_dir_all(&serial).unwrap();
    let serial = serial.display().to_string();
    let p_thread = p.clone();
    let largo = thread(move || {
        orquesta_vars(
            &p_thread,
            &[
                "new",
                "tlong",
                "--harness",
                "claude",
                "--model",
                "m",
                "TASK_LONG",
            ],
            &[("FAKE_SERIAL", &serial)],
        )
    });
    let mut wait = 0;
    while !fs::read_to_string(p.join("llamadas.log"))
        .unwrap_or_default()
        .contains("TASK_LONG")
        && wait < 500
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
        wait += 1;
    }
    let o = orquesta(&p, &["prepare", "test"], false);
    assert_eq!(
        o.status.code(),
        Some(75),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("in progress"), "{err}");
    assert!(!state_of(&p).join("preparation/last.yaml").exists());
    ok(&largo.join().unwrap());
}

#[test]
fn a_service_with_old_fingerprint_could_not_run() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/services.yaml"),
        "- { name: db, image: x, port: 1 }\n",
    )
    .unwrap();
    accept_preparation(p);
    let o = orquesta_vars(p, &["prepare", "test"], &[("FAKE_FINGERPRINT", "old")]);
    assert_eq!(
        o.status.code(),
        Some(7),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let output = String::from_utf8_lossy(&o.stdout);
    assert!(output.contains("old configuration"), "{output}");
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(!docker.lines().any(|l| l.starts_with("rm ")), "{docker}");
}

/// Review 11, C2.4: `probe` checked and then acted without holding the preparation. With a `save`
/// in between (the preparation section taken by another), `probe` neither builds nor starts
/// anything, and it does not record a result either.
#[test]
fn probe_refuses_while_another_changes_preparation() {
    let d = build();
    let p = d.path();
    write_baselines(p, "checks:\n  - { name: healthy, command: 'true' }\n");
    let section = fs::File::open(p.join(".orquesta")).unwrap();
    section.lock().unwrap();
    let o = orquesta(p, &["prepare", "test"], false);
    assert_eq!(
        o.status.code(),
        Some(75),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!p.join("docker.log").exists(), "docker was not touched");
    assert!(!state_of(p).join("preparation/last.yaml").exists());
}

#[test]
fn probe_leaves_output_of_failing_build() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(p.join(".orquesta/Dockerfile"), "FROM orquesta-agents\n").unwrap();
    accept_preparation(p);
    let o = orquesta_vars(
        p,
        &["prepare", "test"],
        &[("FAKE_BAD_BUILD", "build marker failed")],
    );
    assert_eq!(
        o.status.code(),
        Some(7),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let log = fs::read_to_string(state_of(p).join("preparation/test-image.log")).unwrap();
    assert!(log.contains("build marker failed"), "{log}");
}

#[test]
fn probe_leaves_output_of_service_that_does_not_start() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/services.yaml"),
        "- { name: db, image: x, port: 1 }\n",
    )
    .unwrap();
    accept_preparation(p);
    let o = orquesta_vars(
        p,
        &["prepare", "test"],
        &[("FAKE_BAD_RUN", "marker did not start")],
    );
    assert_eq!(
        o.status.code(),
        Some(7),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let log = fs::read_to_string(state_of(p).join("preparation/test-service-db.log")).unwrap();
    assert!(log.contains("marker did not start"), "{log}");
}

#[test]
fn probe_starts_services_without_recreating() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/services.yaml"),
        "- { name: db, image: x, port: 1 }\n",
    )
    .unwrap();
    accept_preparation(p);
    ok(&orquesta(p, &["prepare", "test"], false));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        docker
            .lines()
            .any(|l| l.starts_with("run ") && l.contains("orquesta-srv-")),
        "{docker}"
    );
    assert!(!docker.lines().any(|l| l.starts_with("rm ")), "{docker}");
    let last_run = fs::read_to_string(state_of(p).join("preparation/last.yaml")).unwrap();
    assert!(last_run.contains("pass"), "{last_run}");
}

#[test]
fn probe_uses_project_image() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(p.join(".orquesta/Dockerfile"), "FROM orquesta-agents\n").unwrap();
    accept_preparation(p);
    ok(&orquesta(p, &["prepare", "test"], false));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(docker.contains("build -q -t orquesta-project-"), "{docker}");
    assert!(docker.contains(".orquesta/Dockerfile"), "{docker}");
}

#[test]
fn checking_unblocks_red_baselines_in_intermediate_step() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"{ test ! -f docs/x.md && test ! -f hecho.txt; } || test -f arreglado\" }\n",
    );
    let combo = "steps:
  - name: author1
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [docs/]
  - name: author2
    harness: claude
    model: m
    session: author
    task: FOLLOW two
    writes: [docs/]
  - name: reviewer
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/reviewer/]
";
    propose(p, "cp7", combo);
    ok(&orquesta(p, &["approve", "cp7"], false));
    assert_eq!(
        orquesta_vars(p, &["run", "cp7"], &[("FAKE_BASELINES_STUBBORN", "1")])
            .status
            .code(),
        Some(3)
    );
    let t = job_dir(p, "cp7");
    assert!(has_mark(&t, "paso-author1.hecho"));
    assert!(job_yaml(&t).contains("author_session: ses-author"));
    fs::write(p.join("arreglado"), "x").unwrap();
    ok(&orquesta(p, &["check", "cp7"], false));
    let yaml = job_yaml(&t);
    assert!(yaml.contains("stage: ready"), "{yaml}");
    let dag_state: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    assert!(
        dag_state.get("pending_baselines").is_none(),
        "no pending baselines remain: {dag_state}"
    );
    assert_eq!(
        dag_state["nodes"]["author1"]["state"], "done",
        "{dag_state}"
    );
    assert_eq!(
        dag_state["nodes"]["author2"]["state"], "pending",
        "{dag_state}"
    );
    ok(&orquesta(p, &["run", "cp7"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("IMPLEMENT one") && !l.contains("What the author was asked"))
            .count(),
        1,
        "author1 is not repeated: {calls}"
    );
    assert_eq!(
        calls.lines().filter(|l| l.contains("FOLLOW")).count(),
        1,
        "author2 runs after the unblock: {calls}"
    );
}
