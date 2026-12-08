//! Locks, project baselines and the change register.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]

mod common;
use common::*;
use orquesta_env::environment::Environment;

use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn review_a_job_that_does_not_exist_says_so_before_taking_the_lock() {
    let d = build();
    let p = d.path();
    let o = orquesta(p, &["review", "noexiste"], false);
    assert_eq!(o.status.code(), Some(66));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("job `noexiste` does not exist"), "{err}");
    assert!(!job_dir(p, "noexiste").join("in-progress").exists());
}

#[test]
fn a_lock_from_a_live_process_halts_the_step_and_launches_nothing() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "tlock", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let pid = std::process::id();
    let f = write_lock(p, "tlock", pid, "ui", "review", unix_ago(60));
    f.lock().unwrap();
    let before = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .count();

    let o = orquesta(p, &["review", "tlock"], false);
    assert_eq!(o.status.code(), Some(75));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains(&format!(
            "`tlock` has review in progress, launched from the ui 1m ago (pid {pid})"
        )),
        "{err}"
    );
    let after = fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .count();
    assert_eq!(before, after, "no other agent was launched");
    assert!(
        !lock_free(&job_dir(p, "tlock").join("in-progress")),
        "the live lock is not touched"
    );
    assert!(!job_dir(p, "tlock").join("02-review").exists());
}

#[test]
fn archiving_with_live_lock_fails_and_does_not_change_job_yaml() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "tarch", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let dir = job_dir(p, "tarch");
    let before = job_yaml(&dir);
    let pid = std::process::id();
    let f = write_lock(p, "tarch", pid, "ui", "review", unix_ago(60));
    f.lock().unwrap();

    let err = orquesta_engine::cases::Archive {
        job: orquesta_engine::JobId::new("tarch").unwrap(),
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(
        err.message(orquesta_core::Locale::En)
            .contains("`tarch` has review in progress"),
        "{err}"
    );
    assert_eq!(job_yaml(&dir), before, "the state does not change");
}

fn archive_ready_job(p: &Path, id: &str, stage: &str) {
    propose(p, id, COMBINATION);
    ok(&orquesta(p, &["approve", id], false));
    let dir = jobs_dir(p).join(id);
    if stage != "ready" {
        let text = job_yaml(&dir).replace("stage: ready", &format!("stage: {stage}"));
        write_job_yaml(&dir, &text);
    }
    orquesta_engine::cases::Archive {
        job: orquesta_engine::JobId::new(id).unwrap(),
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap();
}

#[test]
fn running_archived_job_fails_and_says_it_is_archived() {
    let d = build();
    let p = d.path();
    archive_ready_job(p, "tarch-corre", "ready");

    let o = orquesta(p, &["run", "tarch-corre"], false);
    let err = failure(&o, 64);
    assert!(err.contains("`tarch-corre` is archived"), "{err}");
    assert!(!err.contains("orquesta"), "{err}");
    assert!(!p.join("llamadas.log").exists(), "no agent was launched");
    let yaml = job_yaml(&job_dir(p, "tarch-corre"));
    assert!(yaml.contains("archived: true"), "{yaml}");
    assert!(yaml.contains("stage: ready"), "{yaml}");
}

#[test]
fn resume_an_archived_job_fails_and_says_it_is_archived() {
    let d = build();
    let p = d.path();
    archive_ready_job(p, "tarch-reanuda", "paused");

    let o = orquesta(p, &["resume", "tarch-reanuda"], false);
    let err = failure(&o, 64);
    assert!(err.contains("`tarch-reanuda` is archived"), "{err}");
    assert!(!err.contains("orquesta"), "{err}");
    assert!(!p.join("llamadas.log").exists(), "no agent was launched");
    let yaml = job_yaml(&job_dir(p, "tarch-reanuda"));
    assert!(yaml.contains("archived: true"), "{yaml}");
    assert!(yaml.contains("stage: paused"), "{yaml}");
}

#[test]
fn an_expired_lock_stops_the_orphaned_agent_of_its_job() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "thuerfano",
            "--harness",
            "claude",
            "--model",
            "m",
            "x",
        ],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker.lines().find(|l| l.starts_with("run ")).unwrap();
    assert!(
        run.contains("orquesta.project=") && run.contains("orquesta.job=thuerfano"),
        "each container says which project and job it belongs to: {run}"
    );
    drop(write_lock(
        p,
        "thuerfano",
        4242,
        "ui",
        "follow-up",
        unix_ago(60),
    ));

    // The owner recovers at startup what was left without a live owner (12b-6) and reports it.
    let o = orquesta(p, &["review", "thuerfano"], false);
    ok(&o);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("recovered at startup") && err.contains("thuerfano"),
        "{err}"
    );
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let ps = docker
        .lines()
        .find(|l| l.starts_with("ps -q") && l.contains("orquesta.job=thuerfano"))
        .unwrap_or_else(|| panic!("looks up the job's containers: {docker}"));
    assert!(
        ps.contains("orquesta.project="),
        "and only this project's: {ps}"
    );
    assert!(
        docker.lines().any(|l| l == "kill cont-huerfano"),
        "{docker}"
    );
}

#[test]
fn a_lock_from_a_dead_process_is_replaced_and_leaves_a_record() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "tmuerto", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let pid = 4242;
    drop(write_lock(
        p,
        "tmuerto",
        pid,
        "cli",
        "review",
        unix_ago(120),
    ));

    // The owner recovers it at startup and reports it; the new operation no longer treats the
    // interruption as current: the job went on (12b-6).
    let o = orquesta(p, &["review", "tmuerto"], false);
    ok(&o);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("recovered at startup") && err.contains("tmuerto"),
        "{err}"
    );
    assert!(
        job_dir(p, "tmuerto").join("review-review-2.md").exists(),
        "the expired lock does not stop the step"
    );
    assert!(
        lock_free(&job_dir(p, "tmuerto").join("in-progress")),
        "the new lock is released when it finishes"
    );
}

#[test]
fn lock_does_not_remain_after_finish_neither_good_nor_bad() {
    let d = build();
    let p = d.path();
    let lock = job_dir(p, "tfin").join("in-progress");
    ok(&orquesta(
        p,
        &["new", "tfin", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    assert!(lock_free(&lock), "release the lock when it finishes well");

    assert_eq!(
        orquesta_env(p, &["continue", "tfin"], "FAKE_SHUTDOWN")
            .status
            .code(),
        Some(70)
    );
    assert!(
        lock_free(&lock),
        "release the lock also when the step fails"
    );

    ok(&orquesta(p, &["review", "tfin"], false));
    assert!(
        lock_free(&lock),
        "release the lock when the review finishes"
    );
}

#[test]
fn red_baselines_return_to_author_until_they_pass() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "b1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(
        lines.len(),
        3,
        "author, baselines and automatic review: {calls}"
    );
    assert!(
        lines[1].contains("--resume ses-author")
            && lines[1].contains("The project's baselines do not pass"),
        "{}",
        lines[1]
    );
    let yaml = job_yaml(&job_dir(p, "b1"));
    assert!(yaml.contains("state: pass"), "{yaml}");
}

#[test]
fn a_check_red_before_the_job_neither_halts_it_nor_goes_to_the_author() {
    let d = build();
    let p = d.path();
    // `old` already fails on the untouched tree (another branch's broken test); `new` is green.
    write_baselines(
        p,
        "checks:\n  - { name: old, command: \"echo seedbed; exit 1\" }\n  - { name: new, command: \"true\" }\n",
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "b17",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        2,
        "author and review, no retry for a red that is not the job's: {calls}"
    );
    assert!(
        !calls.contains("The project's baselines do not pass"),
        "{calls}"
    );
    let yaml = job_yaml(&job_dir(p, "b17"));
    assert!(yaml.contains("state: pass"), "{yaml}");
    assert!(
        yaml.contains("already_red") && yaml.contains("seedbed"),
        "{yaml}"
    );
}

#[test]
fn red_baselines_exhaust_attempts() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "attempts: 2\nchecks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "b2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&o.stdout).contains("rechazos"),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        3
    );
}

#[test]
fn a_red_environment_does_not_go_back_to_the_author() {
    let d = build();
    let p = d.path();
    write_baselines(p, "environment:\n  - { name: java, command: \"exit 1\" }\n");
    let o = orquesta(
        p,
        &[
            "new",
            "b3",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    );
    assert_eq!(o.status.code(), Some(7));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    let yaml = job_yaml(&job_dir(p, "b3"));
    assert!(yaml.contains("could_not"), "{yaml}");
}

#[test]
fn invalid_baselines_do_not_launch_author() {
    let d = build();
    let p = d.path();
    write_baselines(p, "guidelines: [NO.md]\n");
    let o = orquesta(
        p,
        &[
            "new",
            "b4",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    );
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("NO.md"), "{err}");
    assert!(
        !err.contains("does not declare checks"),
        "a broken declaration is not an absence: {err}"
    );
    assert!(!p.join("llamadas.log").exists());
}

#[test]
fn cost_cap_stops_retries() {
    let d = build();
    let p = d.path();
    ok(&orquesta_vars(
        p,
        &["new", "b5", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_COST", "0.06")],
    ));
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test -f arreglado\" }\n",
    );
    let o = orquesta_vars(
        p,
        &["continue", "b5", "--max-cost", "0.1", "PRODUCE"],
        &[("FAKE_COST", "0.2"), ("FAKE_BASELINES_STUBBORN", "1")],
    );
    assert_ne!(o.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        3,
        "no baselines retry"
    );
}

#[test]
fn cost_cap_again_stops_retries() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test -f arreglado\" }\n",
    );
    let o = orquesta_vars(
        p,
        &[
            "new",
            "b8",
            "--harness",
            "claude",
            "--model",
            "m",
            "--max-cost",
            "0.1",
            "PRODUCE",
        ],
        &[("FAKE_COST", "0.2"), ("FAKE_BASELINES_STUBBORN", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        1,
        "no retry"
    );
    let yaml = job_yaml(&job_dir(p, "b8"));
    assert!(yaml.contains("max_cost: 0.1"), "{yaml}");
}

#[test]
fn without_changes_the_baselines_are_not_rerun() {
    let d = build();
    let p = d.path();
    repo(p, ".orquesta/\n");
    write_baselines(
        p,
        "checks:\n  - { name: x, command: \"test ! -f docs/x.md || echo x >> chequeos.log\" }\n",
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "b9",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    ok(&orquesta(p, &["continue", "b9"], false));
    ok(&orquesta(p, &["continue", "b9"], false));
    assert_eq!(
        fs::read_to_string(p.join("chequeos.log"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn baselines_rerun_if_nested_repo_changes() {
    let d = build();
    let p = d.path();
    repo(p, ".orquesta/\nrepos/\n");
    let nested = p.join("repos/x");
    fs::create_dir_all(&nested).unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(&nested)
            .status()
            .unwrap()
            .success()
    );
    fs::write(nested.join("f"), "one\n").unwrap();
    write_baselines(
        p,
        "checks:\n  - { name: x, command: \"test ! -f docs/x.md || echo x >> chequeos.log\" }\n",
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "b16",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    ok(&orquesta(p, &["continue", "b16", "CHANGE_NESTED"], false));
    assert_eq!(
        fs::read_to_string(p.join("chequeos.log"))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[test]
fn a_step_saves_what_changed() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE and IMPLEMENT",
        ],
        false,
    ));
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(job_dir(p, "c1").join("changes/01-author.json")).unwrap(),
    )
    .unwrap();
    let files: Vec<&str> = saved["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["file"].as_str().unwrap())
        .collect();
    assert!(files.contains(&"docs/x.md"), "{saved}");
    assert!(files.contains(&"hecho.txt"), "{saved}");
}

#[test]
fn changes_separates_nested_repos() {
    let d = build();
    let p = d.path();
    repo(p, ".orquesta/\nrepos/\n");
    let nested = p.join("repos/x");
    fs::create_dir_all(&nested).unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(&nested)
            .status()
            .unwrap()
            .success()
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "c2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE and CHANGE_NESTED",
        ],
        false,
    ));
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(job_dir(p, "c2").join("changes/01-author.json")).unwrap(),
    )
    .unwrap();
    let repos_in: Vec<&str> = saved["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["repo"].as_str().unwrap())
        .collect();
    assert!(
        repos_in.contains(&"repos/x") && repos_in.contains(&"."),
        "{saved}"
    );
    let nested = changes_json(p, "c2");
    let f = file(repo_of(&nested, "repos/x"), "repos/x/f");
    assert!(f.is_object());
    // The nested repo has its own record: its lines are counted and its diff is readable.
    assert_eq!(
        (f["added"].as_u64(), f["removed"].as_u64()),
        (Some(1), Some(0)),
        "{f}"
    );
    let id = orquesta_engine::JobId::new("c2").unwrap();
    let points = orquesta_engine::changes::points(p, &id, "repos/x", None).expect("a record");
    let shown = orquesta_engine::record::file_diff(p, &id, "repos/x", &points, "f").unwrap();
    assert!(shown.diff.contains("+two"), "{}", shown.diff);
}

#[test]
fn a_step_has_the_lines_it_changed_and_its_diff() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c8",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE and IMPLEMENT",
        ],
        false,
    ));
    let state = changes_json(p, "c8");
    let f = file(repo_of(&state, "."), "hecho.txt");
    assert_eq!(
        (f["added"].as_u64(), f["removed"].as_u64()),
        (Some(0), Some(0)),
        "{f}"
    );
    let docs = file(repo_of(&state, "."), "docs/x.md");
    assert!(docs["added"].as_u64().is_some_and(|n| n > 0), "{docs}");
    let id = orquesta_engine::JobId::new("c8").unwrap();
    let step = orquesta_engine::changes::points(p, &id, ".", Some("author")).expect("a record");
    let shown = orquesta_engine::record::file_diff(p, &id, ".", &step, "docs/x.md").unwrap();
    assert!(shown.diff.contains("+++ b/docs/x.md"), "{}", shown.diff);
    // A repo the job never recorded, or a step it never had, has no record.
    assert!(orquesta_engine::changes::points(p, &id, "nope", None).is_none());
    assert!(orquesta_engine::changes::points(p, &id, ".", Some("nope")).is_none());
}

#[test]
fn committed_no_longer_missing() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c3",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    assert!(
        Command::new("git")
            .args(["add", "docs/x.md"])
            .current_dir(p)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        Command::new("git")
            .args([
                "-c",
                "user.name=x",
                "-c",
                "user.email=x@x",
                "commit",
                "-m",
                "one"
            ])
            .current_dir(p)
            .output()
            .unwrap()
            .status
            .success()
    );
    let state = changes_json(p, "c3");
    assert_eq!(file(repo_of(&state, "."), "docs/x.md")["pending"], false);
}

#[test]
fn agent_message_wins_and_if_missing_there_is_deterministic_one() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let new = |id: &str, task: &str, vars: &[(&str, &str)]| {
        orquesta_vars(
            p,
            // Each job leaves its change uncommitted: the next writer shares the tree on purpose.
            &[
                "new",
                id,
                "--harness",
                "claude",
                "--model",
                "m",
                "--confirm-shared-tree",
                task,
            ],
            vars,
        )
    };
    ok(&new(
        "c4",
        "PRODUCE",
        &[("FAKE_COMMIT_MESSAGE", "agent message")],
    ));
    let state = changes_json(p, "c4");
    let messages = repo_of(&state, ".")["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{state}");
    assert_eq!(messages[0]["text"], "agent message");
    assert_eq!(messages[0]["by_agent"], true);

    ok(&new("c5", "IMPLEMENT", &[("FAKE_BROKEN_COMMIT", "1")]));
    let state = changes_json(p, "c5");
    let messages = repo_of(&state, ".")["messages"].as_array().unwrap();
    assert_eq!(messages[0]["by_agent"], false);
    assert!(
        messages[0]["text"].as_str().unwrap().contains("IMPLEMENT")
            && messages[0]["text"].as_str().unwrap().contains("hecho.txt"),
        "{state}"
    );

    ok(&new("c6", "CHANGE_NESTED", &[]));
    let state = changes_json(p, "c6");
    let messages = repo_of(&state, ".")["messages"].as_array().unwrap();
    assert_eq!(messages[0]["by_agent"], false);
    assert!(
        messages[0]["text"].as_str().unwrap().contains("repos/x/f"),
        "{state}"
    );
}

#[test]
fn fix_rewrites_author_message() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c7",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &[("FAKE_COMMIT_MESSAGE", "first")],
    ));
    ok(&orquesta(p, &["review", "c7"], false));
    ok(&orquesta_vars(
        p,
        &["fix", "c7"],
        &[("FAKE_COMMIT_MESSAGE", "second")],
    ));
    let dir = job_dir(p, "c7").join("commit");
    let files: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, vec!["author.yaml"]);
    let state = changes_json(p, "c7");
    let messages = repo_of(&state, ".")["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{state}");
    assert_eq!(messages[0]["text"], "second");
    assert_eq!(messages[0]["by_agent"], true);
}

#[test]
fn baselines_run_after_each_writing_step_and_retry() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "attempts: 1\nchecks:\n  - { name: fix, command: \"test ! -f docs/x.md || (test -f arreglado && rm arreglado)\" }\n",
    );
    let combo = "steps:
  - name: author1
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
  - name: reviewer1
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/reviewer1/]
  - name: author2
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
  - name: reviewer2
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/reviewer2/]
";
    propose(p, "cp3", combo);
    ok(&orquesta(p, &["approve", "cp3"], false));
    ok(&orquesta_vars(
        p,
        &["run", "cp3"],
        &[("FAKE_SINGLE_SESSION", "1")],
    ));
    let sessions = fs::read_to_string(p.join("sesiones.log")).unwrap();
    let lines: Vec<&str> = sessions.lines().collect();
    assert_eq!(
        lines.len(),
        6,
        "two authors, two baselines and two reviews: {sessions}"
    );
    let session = |i: usize| lines[i].split_once(' ').unwrap().0;
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        lines[1].contains("The project's baselines do not pass")
            && docker.contains(&format!("--resume {}", session(0))),
        "the first author's baselines resume its session: {docker}"
    );
    assert!(
        lines[4].contains("The project's baselines do not pass")
            && docker.contains(&format!("--resume {}", session(3))),
        "the second author's baselines resume its session: {docker}"
    );
    assert_ne!(
        session(0),
        session(3),
        "each author has its own session: {sessions}"
    );
}

#[test]
fn baselines_wait_until_no_writers_in_flight() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: ambas, command: \"test -f a-done && test -f b-done\" }\n",
    );
    let combo = "steps:
  - name: long
    harness: claude
    model: m
    session: new
    task: TASK_LONG
    writes: [long/]
    depends_on: []
  - name: short
    harness: claude
    model: m
    session: new
    task: TASK_SHORT
    writes: [short/]
    depends_on: []
  - name: reviewer
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/reviewer/]
    depends_on: [long, short]
";
    propose(p, "cp6", combo);
    ok(&orquesta(p, &["approve", "cp6"], false));
    let o = orquesta_vars(
        p,
        &["run", "cp6", "--parallel", "2"],
        &[("FAKE_ORDER", p.to_str().unwrap())],
    );
    ok(&o);
    let t = job_dir(p, "cp6");
    assert!(
        !fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .contains("The project's baselines do not pass"),
        "baselines must not run while the other branch writes"
    );
    let dag_state: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    for n in ["long", "short"] {
        assert_eq!(dag_state["nodes"][n]["state"], "done", "{dag_state}");
    }
    assert!(
        dag_state.get("pending_baselines").is_none(),
        "no baselines pending: {dag_state}"
    );
    let yaml = job_yaml(&t);
    assert!(yaml.contains("state: pass"), "{yaml}");
}

fn lock_free(path: &Path) -> bool {
    fs::read_to_string(path).map_or(true, |t| t.is_empty())
}

/// An author that only writes its own `.orquesta-*` folder (an audit) cannot break the project:
/// the baselines are not run after it, even if they would fail.
#[test]
fn baselines_do_not_run_after_a_step_that_only_writes_its_own_folder() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "attempts: 1\nchecks:\n  - { name: never, command: \"false\" }\n",
    );
    let combo = "steps:
  - name: audit
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [.orquesta-audit/]
";
    propose(p, "aud", combo);
    ok(&orquesta(p, &["approve", "aud"], false));
    ok(&orquesta(p, &["run", "aud"], false));
    let job = p.join(".orquesta/jobs/aud");
    let bases: Vec<_> = fs::read_dir(&job)
        .map(|r| {
            r.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains("-bases-"))
                .collect()
        })
        .unwrap_or_default();
    assert!(bases.is_empty(), "no baselines ran: {bases:?}");
}

#[test]
fn an_accepted_red_is_not_judged_and_can_be_revoked() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "attempts: 1\nchecks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "acc1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(o.status.code(), Some(3), "red after the attempts");

    let unknown = orquesta(p, &["accept-base", "acc1", "--check", "nope"], false);
    assert_ne!(
        unknown.status.code(),
        Some(0),
        "an undeclared check is refused"
    );

    ok(&orquesta(
        p,
        &[
            "accept-base",
            "acc1",
            "--check",
            "fix",
            "--note",
            "known flaky",
        ],
        false,
    ));
    let yaml = job_yaml(&job_dir(p, "acc1"));
    assert!(
        yaml.contains("state: pass"),
        "accepted red is not judged: {yaml}"
    );
    let state = fs::read_to_string(job_dir(p, "acc1").join("state.json")).unwrap();
    assert!(
        state.contains("known flaky") && state.contains("accepted_bases"),
        "{state}"
    );

    ok(&orquesta(
        p,
        &["accept-base", "acc1", "--check", "fix", "--revoke"],
        false,
    ));
    let yaml = job_yaml(&job_dir(p, "acc1"));
    assert!(
        !yaml.contains("state: pass"),
        "judged again and red: {yaml}"
    );
}

#[test]
fn a_job_that_requires_verification_pauses_when_the_project_has_no_checks() {
    let d = build();
    let p = d.path();
    let o = orquesta(
        p,
        &[
            "new",
            "rv1",
            "--harness",
            "claude",
            "--model",
            "m",
            "--require-verification",
            "PRODUCE",
        ],
        false,
    );
    assert_eq!(
        o.status.code(),
        Some(7),
        "halts as an environment stop: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        1,
        "the author ran, the review did not: {calls}"
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(text.contains("verific"), "the reason is named: {text}");
    // Without the flag the same project goes on to review, as before.
    let o = orquesta(
        p,
        &[
            "new",
            "rv2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    );
    ok(&o);
}
