#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]
#![expect(
    clippy::too_many_lines,
    reason = "the 80-line limit is for production code; a scenario test is read from top to bottom"
)]

//! Held pending items, changes and old baselines.

mod common;
use common::*;
use orquesta_env::environment::Environment;

use std::fs;
use std::process::Command;

#[test]
fn step_zero_holds_review() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: needs to write
steps:
  - name: write-more
    harness: claude
    model: m
    session: new
    task: WRITE_MORE
    writes: [docs/mas/]
";
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c41",
            "--harness",
            "claude",
            "--model",
            "m",
            "ASK_STEP",
        ],
        &[
            ("FAKE_GROW", grow),
            ("FAKE_GROW_STEP", "author"),
            ("FAKE_NO_CHANGES", "1"),
        ],
    ));
    assert!(state(p).contains("proposal"), "{}", state(p));
    assert!(
        pending_yaml(&job_dir(p, "c41")).is_some(),
        "the pending item is kept"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(
        !calls.contains("You are an independent reviewer"),
        "the review does not run before approval: {calls}"
    );
    let combination = plan_yaml(&job_dir(p, "c41"), "combination.yaml");
    let c = orquesta_engine::combination::read(p, &combination).unwrap();
    let names: Vec<&str> = c.steps().iter().map(|p| p.name.as_str()).collect();
    let write = names.iter().position(|n| *n == "write-more").unwrap();
    let review = names.iter().position(|n| *n == "review").unwrap();
    assert!(write < review, "{combination}");
    assert!(!combination.contains("review-2"), "{combination}");
    ok(&orquesta(p, &["approve", "c41"], false));
    ok(&orquesta(p, &["run", "c41"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    let write = lines
        .iter()
        .position(|l| l.starts_with("-p WRITE_MORE"))
        .expect(&calls);
    let review = lines
        .iter()
        .position(|l| l.starts_with("-p You are an independent reviewer"))
        .expect(&calls);
    assert!(write < review, "{calls}");
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with("-p You are an independent reviewer"))
            .count(),
        1,
        "{calls}"
    );
}

#[test]
fn fourth_read_step_stays_pending() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(
        p,
        "c42",
        "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
",
    );
    ok(&orquesta(p, &["approve", "c42"], false));
    let job = job_dir(p, "c42");
    let text = job_yaml(&job);
    write_job_yaml(&job, &format!("{text}self_grown: 3\n"));
    let grow = "why: needs to research
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH
    writes: [.orquesta-research/]
";
    ok(&orquesta_vars(
        p,
        &["run", "c42"],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    assert!(state(p).contains("proposal"), "{}", state(p));
    let combination = plan_yaml(&job_dir(p, "c42"), "combination.yaml");
    assert!(combination.contains("name: research"), "{combination}");
}

#[test]
fn with_max_cost_fourth_runs_alone() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(
        p,
        "c43",
        "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
",
    );
    ok(&orquesta(p, &["approve", "c43"], false));
    let job = job_dir(p, "c43");
    let text = job_yaml(&job);
    write_job_yaml(&job, &format!("{text}self_grown: 3\n"));
    let grow = "why: needs to research
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH
    writes: [.orquesta-research/]
";
    ok(&orquesta_vars(
        p,
        &["run", "c43", "--max-cost", "10"],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    assert!(state(p).contains("run"), "{}", state(p));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(calls.contains("RESEARCH"), "{calls}");
}

#[test]
fn a_pending_item_survives_the_pause() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let order = p.join("orden");
    fs::create_dir_all(&order).unwrap();
    let grow = "why: needs to write
steps:
  - name: write-more
    harness: claude
    model: m
    session: new
    task: WRITE_MORE
    writes: [docs/mas/]
";
    let p_thread = p.to_path_buf();
    let wait = p.join("espera-pausa");
    fs::create_dir_all(&wait).unwrap();
    let thread_wait = wait.clone();
    let pause_file = thread(move || {
        let ready = thread_wait.join("listo");
        let start = std::time::Instant::now();
        while !ready.exists() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(30),
                "the step did not get to wait for the pause"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        orquesta_engine::cases::Pause {
            job: orquesta_engine::JobId::new("c44").unwrap(),
            reason: None,
        }
        .execute(&Environment::cli(
            &p_thread,
            std::sync::Arc::new(orquesta_core::Owner::for_test()),
        ))
        .unwrap();
        fs::write(thread_wait.join("seguir"), "").unwrap();
    });
    let o = orquesta_vars(
        p,
        &[
            "new",
            "c44",
            "--harness",
            "claude",
            "--model",
            "m",
            "TASK_LONG",
        ],
        &[
            ("FAKE_GROW", grow),
            ("FAKE_GROW_STEP", "author"),
            ("FAKE_ORDER", order.to_str().unwrap()),
            ("FAKE_WAIT_PAUSE", wait.to_str().unwrap()),
        ],
    );
    pause_file.join().unwrap();
    assert_eq!(
        o.status.code(),
        Some(6),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(p, &["resume", "c44"], false));
    assert!(state(p).contains("proposal"), "{}", state(p));
    let combination = plan_yaml(&job_dir(p, "c44"), "combination.yaml");
    assert!(combination.contains("name: write-more"), "{combination}");
}

#[test]
fn two_write_requests_keep_their_request() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(
        p,
        "c46",
        "steps:
  - name: a
    harness: claude
    model: m
    session: new
    task: ASK_A
    writes: [src/a/]
    depends_on: []
  - name: b
    harness: claude
    model: m
    session: new
    task: ASK_B
    writes: [src/b/]
    depends_on: []
",
    );
    ok(&orquesta(p, &["approve", "c46"], false));
    let a = "why: a asks
steps:
  - name: new-a
    harness: claude
    model: m
    session: new
    task: NEW_A
    writes: [docs/a/]
";
    let b = "why: b asks
steps:
  - name: new-b
    harness: claude
    model: m
    session: new
    task: NEW_B
    writes: [docs/b/]
";
    ok(&orquesta_vars(
        p,
        &["run", "c46", "--parallel", "2"],
        &[("FAKE_GROW_A", a), ("FAKE_GROW_B", b)],
    ));
    assert!(state(p).contains("proposal"), "{}", state(p));
    let combination = plan_yaml(&job_dir(p, "c46"), "combination.yaml");
    let c = orquesta_engine::combination::read(p, &combination).unwrap();
    let deps = orquesta_domain::dag::build(&c).dependencies;
    assert!(deps["new-a"].contains(&"a".to_string()), "{combination}");
    assert!(!deps["new-a"].contains(&"b".to_string()), "{combination}");
    assert!(deps["new-b"].contains(&"b".to_string()), "{combination}");
    assert!(!deps["new-b"].contains(&"a".to_string()), "{combination}");
}

#[test]
fn editing_plan_paused_does_not_delete_pending() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let order = p.join("orden");
    fs::create_dir_all(&order).unwrap();
    let grow = "why: needs to write
steps:
  - name: write-more
    harness: claude
    model: m
    session: new
    task: WRITE_MORE
    writes: [docs/mas/]
";
    let p_thread = p.to_path_buf();
    let wait = p.join("espera-pausa");
    fs::create_dir_all(&wait).unwrap();
    let thread_wait = wait.clone();
    let pause_file = thread(move || {
        let ready = thread_wait.join("listo");
        let start = std::time::Instant::now();
        while !ready.exists() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(30),
                "the step did not get to wait for the pause"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        orquesta_engine::cases::Pause {
            job: orquesta_engine::JobId::new("c47").unwrap(),
            reason: None,
        }
        .execute(&Environment::cli(
            &p_thread,
            std::sync::Arc::new(orquesta_core::Owner::for_test()),
        ))
        .unwrap();
        fs::write(thread_wait.join("seguir"), "").unwrap();
    });
    let o = orquesta_vars(
        p,
        &[
            "new",
            "c47",
            "--harness",
            "claude",
            "--model",
            "m",
            "TASK_LONG",
        ],
        &[
            ("FAKE_GROW", grow),
            ("FAKE_GROW_STEP", "author"),
            ("FAKE_ORDER", order.to_str().unwrap()),
            ("FAKE_WAIT_PAUSE", wait.to_str().unwrap()),
        ],
    );
    pause_file.join().unwrap();
    assert_eq!(
        o.status.code(),
        Some(6),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let path = job_dir(p, "c47");
    let plan = plan_yaml(&path, "combination.yaml");
    orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("c47").unwrap(),
        combination: plan,
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap();
    assert!(
        pending_yaml(&job_dir(p, "c47")).is_some(),
        "editing the plan does not discard the pending item"
    );
    ok(&orquesta(p, &["resume", "c47"], false));
    assert!(state(p).contains("proposal"), "{}", state(p));
    let combination = plan_yaml(&job_dir(p, "c47"), "combination.yaml");
    assert!(combination.contains("name: write-more"), "{combination}");
}

#[test]
fn approving_without_the_steps_releases_held_ones() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: needs to write
steps:
  - name: write-more
    harness: claude
    model: m
    session: new
    task: WRITE_MORE
    writes: [docs/mas/]
";
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c45",
            "--harness",
            "claude",
            "--model",
            "m",
            "ASK_STEP",
        ],
        &[
            ("FAKE_GROW", grow),
            ("FAKE_GROW_STEP", "author"),
            ("FAKE_NO_CHANGES", "1"),
        ],
    ));
    let plan = plan_yaml(&job_dir(p, "c45"), "combination.yaml");
    let c = orquesta_engine::combination::read(p, &plan).unwrap();
    let mut new = serde_json::to_value(&c).unwrap();
    new["steps"].as_array_mut().unwrap().retain(|step| {
        let name = step["name"].as_str().unwrap();
        name == "author" || name == "review"
    });
    let new = serde_json::to_string(&new).unwrap();
    orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("c45").unwrap(),
        combination: new,
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap();
    ok(&orquesta(p, &["approve", "c45"], false));
    ok(&orquesta(p, &["run", "c45"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(calls.contains("You are an independent reviewer"), "{calls}");
    assert!(!calls.contains("WRITE_MORE"), "{calls}");
}

#[test]
fn deleting_a_tracked_file_is_recorded_as_deleted() {
    let d = build();
    let p = d.path();
    repo(p, "");
    assert!(
        Command::new("git")
            .args(["add", "a.txt"])
            .current_dir(p)
            .output()
            .unwrap()
            .status
            .success()
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "c9",
            "--harness",
            "claude",
            "--model",
            "m",
            "DELETE_TRACKED",
        ],
        false,
    ));
    let state = changes_json(p, "c9");
    let a = file(repo_of(&state, "."), "a.txt");
    assert_eq!(a["deleted"], true, "{state}");
    assert_eq!(a["pending"], true, "{state}");
}

#[test]
fn a_previous_deletion_does_not_turn_off_the_step_changes() {
    let d = build();
    let p = d.path();
    repo(p, "");
    assert!(
        Command::new("git")
            .args(["add", "a.txt"])
            .current_dir(p)
            .output()
            .unwrap()
            .status
            .success()
    );
    fs::remove_file(p.join("a.txt")).unwrap();
    ok(&orquesta(
        p,
        &[
            "new",
            "c10",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(job_dir(p, "c10").join("changes/01-author.json")).unwrap(),
    )
    .unwrap();
    let files: Vec<&str> = saved["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["file"].as_str().unwrap())
        .collect();
    assert!(files.contains(&"docs/x.md"), "{saved}");
}

#[test]
fn orquesta_files_not_in_changes() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c11",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE and WRITE_INTERNALS",
        ],
        false,
    ));
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(job_dir(p, "c11").join("changes/01-author.json")).unwrap(),
    )
    .unwrap();
    let files: Vec<&str> = saved["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["file"].as_str().unwrap())
        .collect();
    assert!(files.contains(&"docs/x.md"), "{saved}");
    assert!(!files.iter().any(|a| a.starts_with(".orquesta")), "{saved}");
}

#[test]
fn a_cut_follow_up_also_saves_what_changed() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c12",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let o = orquesta_vars(
        p,
        &["continue", "c12", "IMPLEMENT"],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_NO_WAIT", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let state = changes_json(p, "c12");
    assert!(file(repo_of(&state, "."), "hecho.txt").is_object());
}

#[test]
fn a_cut_fix_also_saves_what_changed() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c13",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    ok(&orquesta(p, &["review", "c13"], false));
    let o = orquesta_vars(
        p,
        &["fix", "c13", "IMPLEMENT"],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_NO_WAIT", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let state = changes_json(p, "c13");
    assert!(file(repo_of(&state, "."), "hecho.txt").is_object());
}

#[test]
fn a_repo_that_can_no_longer_be_read_is_not_shown_as_committed() {
    let d = build();
    let p = d.path();
    repo(p, "");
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
            "c14",
            "--harness",
            "claude",
            "--model",
            "m",
            "CHANGE_NESTED",
        ],
        false,
    ));
    fs::remove_dir_all(nested.join(".git")).unwrap();
    let state = changes_json(p, "c14");
    let f = file(repo_of(&state, "repos/x"), "repos/x/f");
    assert_eq!(f["pending"], true, "{state}");
}

#[test]
fn a_fix_without_message_does_not_show_the_old_message() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c15",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &[("FAKE_COMMIT_MESSAGE", "old message")],
    ));
    ok(&orquesta(p, &["review", "c15"], false));
    ok(&orquesta(p, &["fix", "c15"], false));
    let state = changes_json(p, "c15");
    let messages = repo_of(&state, ".")["messages"].as_array().unwrap();
    assert_eq!(messages[0]["by_agent"], false, "{state}");
    assert!(
        !messages[0]["text"]
            .as_str()
            .unwrap()
            .contains("old message"),
        "{state}"
    );
}

#[test]
fn removing_baselines_forgets_old_result() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "b10",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(o.status.code(), Some(3));
    assert!(job_yaml(&job_dir(p, "b10")).contains("not_met"));
    fs::remove_file(p.join(".orquesta/baselines.yaml")).unwrap();
    ok(&orquesta(p, &["continue", "b10"], false));
    let yaml = job_yaml(&job_dir(p, "b10"));
    assert!(!yaml.contains("baselines:"), "{yaml}");
    assert!(!state(p).contains("bases"), "{}", state(p));
}

#[test]
fn removing_baselines_review_and_approve_do_not_use_old_red() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "b15",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(o.status.code(), Some(3));
    fs::remove_file(p.join(".orquesta/baselines.yaml")).unwrap();
    ok(&orquesta(p, &["review", "b15"], false));
    let yaml = job_yaml(&job_dir(p, "b15"));
    assert!(!yaml.contains("baselines:"), "{yaml}");
    ok(&orquesta(p, &["approve", "b15"], false));
    let yaml = job_yaml(&job_dir(p, "b15"));
    assert!(!yaml.contains("bases_en_rojo"), "{yaml}");
}

#[test]
fn a_harness_failure_in_the_retry_is_not_hidden() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_vars(
        p,
        &[
            "new",
            "b11",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &[("FAKE_FAILS_RETRY", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(70),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("the retry of the bases") && err.contains("could not be launched"),
        "{err}"
    );
}

#[test]
fn baseline_retry_rejection_is_not_lost() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_vars(
        p,
        &[
            "new",
            "b12",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &[("FAKE_REJECTION_IF", "The project's baselines do not pass")],
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("rejected permissions"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(job_dir(p, "b12").join("rejection-bases.txt").exists());
}

#[test]
fn a_previous_rejection_is_not_deleted_by_a_clean_retry() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_vars(
        p,
        &[
            "new",
            "b13",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &[("FAKE_REJECTION_IF", "PRODUCE")],
    );
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let o = orquesta(p, &["review", "b13"], false);
    assert_eq!(o.status.code(), Some(64));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("--seen"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn without_baselines_nor_state_nor_check_show_old_red() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: fix, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "b14",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(o.status.code(), Some(3));
    fs::remove_file(p.join(".orquesta/baselines.yaml")).unwrap();
    assert!(!state(p).contains("bases"), "{}", state(p));
    let o = orquesta(p, &["check", "b14"], false);
    assert_ne!(o.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("does not declare baselines"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let yaml = job_yaml(&job_dir(p, "b14"));
    assert!(!yaml.contains("baselines:"), "{yaml}");
}

#[test]
fn guidelines_reach_author() {
    let d = build();
    let p = d.path();
    fs::write(p.join("AGENTS.md"), "Convenciones.\n").unwrap();
    write_baselines(p, "guidelines: [AGENTS.md]\n");
    ok(&orquesta(
        p,
        &["new", "b6", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(
        calls.lines().next().unwrap().contains("AGENTS.md"),
        "{calls}"
    );
}

#[test]
fn without_baselines_everything_stays_the_same() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "b7", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    ok(&orquesta(p, &["review", "b7"], false));
    ok(&orquesta(p, &["fix", "b7"], false));
    ok(&orquesta(p, &["approve", "b7"], false));
    let yaml = job_yaml(&job_dir(p, "b7"));
    assert!(!yaml.contains("baselines:"), "{yaml}");
}
