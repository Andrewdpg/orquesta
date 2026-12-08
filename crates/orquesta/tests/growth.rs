#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]
#![expect(
    clippy::too_many_lines,
    reason = "the 80-line limit is for production code; a scenario test is read from top to bottom"
)]

//! Grow requests and the author's follow-up.

mod common;
use common::*;
use orquesta_env::environment::Environment;

use std::fs;
use std::process::Command;

#[test]
fn author_prompt_asks_for_message() {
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
            "PRODUCE",
        ],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "c8").join("01-author.prompt.md")).unwrap();
    assert!(prompt.contains("commit/author.yaml"), "{prompt}");
    assert!(prompt.contains("commit message"), "{prompt}");
}

#[test]
fn author_prompt_offers_to_grow() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta(
        p,
        &[
            "new",
            "c9",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "c9").join("01-author.prompt.md")).unwrap();
    assert!(prompt.contains("grow/author.yaml"), "{prompt}");
    assert!(prompt.contains("do not implement"), "{prompt}");
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let author = docker
        .lines()
        .find(|l| l.starts_with("run ") && l.contains("orquesta.step=c9/01-author"))
        .expect(&docker);
    let dir = job_dir(p, "c9").join("grow").display().to_string();
    assert!(author.contains(&format!("-v {dir}:{dir} ")), "{author}");
    assert!(!author.contains(&format!("{dir}:{dir}:ro")), "{author}");
}

#[test]
fn a_manual_plan_does_not_ask_to_grow_before_implementing() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(
        p,
        "c16",
        &COMBINATION.replace(".orquesta-author/", "src/author/"),
    );
    ok(&orquesta(p, &["approve", "c16"], false));
    ok(&orquesta(p, &["run", "c16"], false));
    let prompt = fs::read_to_string(job_dir(p, "c16").join("01-author.prompt.md")).unwrap();
    assert!(prompt.contains("grow/author.yaml"), "{prompt}");
    assert!(!prompt.contains("do not implement"), "{prompt}");
}

#[test]
fn a_step_that_is_not_the_author_does_not_offer_follow_up() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(
        p,
        "c17",
        "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [src/author/]
  - name: other
    harness: claude
    model: m
    session: new
    task: IMPLEMENT other
    writes: [src/other/]
",
    );
    ok(&orquesta(p, &["approve", "c17"], false));
    ok(&orquesta(p, &["run", "c17"], false));
    let prompt = fs::read_to_string(job_dir(p, "c17").join("02-other.prompt.md")).unwrap();
    assert!(prompt.contains("grow/other.yaml"), "{prompt}");
    assert!(!prompt.contains("sigo"), "{prompt}");
}

#[test]
fn grow_request_does_not_count_as_author_change() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta_value(
        p,
        &["new", "c18", "--harness", "claude", "--model", "m", "x"],
        "FAKE_GROW",
        orquesta_domain::floor::GROW_EXAMPLE,
    ));
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(job_dir(p, "c18").join("changes/01-author.json")).unwrap(),
    )
    .unwrap();
    assert!(saved["files"].as_array().unwrap().is_empty(), "{saved}");
}

#[test]
fn fake_broken_agent_always_rewrites_request() {
    let d = build();
    let p = d.path();
    let script = bin().join("claude");
    let prompt = format!(
        "asked for it in `{}`",
        job_dir(p, "x").join("grow/author.yaml").display()
    );
    let run = || {
        Command::new(&script)
            .args(["-p", &prompt])
            .current_dir(p)
            .env("FAKE_BAD_GROW", "1")
            .output()
            .unwrap()
    };
    run();
    let path = job_dir(p, "x").join("grow/author.yaml");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "why: broken\nsteps: not-a-list\n"
    );
    fs::remove_file(&path).unwrap();
    run();
    assert!(
        path.is_file(),
        "the fake agent must always rewrite the broken request"
    );
}

#[test]
fn a_read_request_runs_in_the_same_run() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to research
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH_THREE
    writes: [.orquesta-research/]
";
    let o = orquesta_vars(
        p,
        &[
            "new",
            "c31",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE_THREE",
        ],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    );
    ok(&o);
    let output = String::from_utf8_lossy(&o.stdout);
    assert!(output.contains("author"), "{output}");
    assert!(state(p).contains("run"), "{}", state(p));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    let author = lines
        .iter()
        .position(|l| l.starts_with("-p PRODUCE_THREE"))
        .expect(&calls);
    let research = lines
        .iter()
        .position(|l| l.starts_with("-p RESEARCH_THREE"))
        .expect(&calls);
    let review = lines
        .iter()
        .position(|l| l.starts_with("-p You are an independent reviewer"))
        .expect(&calls);
    assert!(author < research && research < review, "{calls}");
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with("-p PRODUCE_THREE"))
            .count(),
        1,
        "{calls}"
    );
    let approved = plan_yaml(&job_dir(p, "c31"), "combination.approved.yaml");
    assert!(approved.contains("research"), "{approved}");
}

#[test]
fn follow_up_continues_with_the_author_note() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to research
keep_going: true
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH_KEEP_GOING
    writes: [.orquesta-research/]
";
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c32",
            "--harness",
            "claude",
            "--model",
            "m",
            "IMPLEMENT_CONTINUE",
        ],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    let research = lines
        .iter()
        .position(|l| l.contains("RESEARCH_KEEP_GOING"))
        .expect(&calls);
    assert!(
        lines.iter().enumerate().any(|(i, l)| i > research
            && l.contains("research finished; read what they left")
            && !l.contains("--resume")
            && l.contains("NOTE from author")),
        "{calls}"
    );
}

#[test]
fn read_tracking_does_not_add_grown_alone() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to research
keep_going: true
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH_FOLLOW_UP
    writes: [.orquesta-research/]
";
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c37",
            "--harness",
            "claude",
            "--model",
            "m",
            "--writes",
            "src/author/",
            "SIMULATE_AUTHOR",
        ],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    let job = job_yaml(&job_dir(p, "c37"));
    assert!(job.contains("self_grown: 1"), "{job}");
}

#[test]
fn a_broken_request_is_discarded_without_halting() {
    let d = build();
    let p = d.path();
    repo(p, "");
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c33",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE_BROKEN",
        ],
        &[("FAKE_BAD_GROW", "1")],
    ));
    assert!(state(p).contains("run"), "{}", state(p));
    let dir = job_dir(p, "c33");
    let attempts: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with("-author-grow-shape.jsonl"))
        .collect();
    assert!(!attempts.is_empty(), "the shape retry is missing");
    let history = history_jsonl(&dir);
    assert!(history.contains("\"outcome\":\"discarded\""), "{history}");
    assert!(!dir.join("grow/author.yaml").exists());
}

#[test]
fn growing_stays_in_approvals() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to research
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH_APPROVAL
    writes: [.orquesta-research/]
";
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "c34",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE_APPROVAL",
        ],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    let approvals = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    assert!(approvals.contains("\"outcome\":\"growth\""), "{approvals}");
    assert!(
        approvals.contains("\"by\":\"orquesta (growth requested by `author`)\""),
        "{approvals}"
    );
}

#[test]
fn a_growth_does_not_overwrite_a_person_edit() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to research
steps:
  - name: research-edit
    harness: claude
    model: m
    session: new
    task: RESEARCH_EDIT
    writes: [.orquesta-research/]
";
    let order = p.join("orden");
    fs::create_dir_all(&order).unwrap();
    let p_thread = p.to_path_buf();
    let editor = thread(move || {
        let start = std::time::Instant::now();
        loop {
            let calls = fs::read_to_string(p_thread.join("llamadas.log")).unwrap_or_default();
            if calls.contains("TASK_LONG") {
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "the author did not start"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let dir = job_dir(&p_thread, "c35");
        let text = plan_yaml(&dir, "combination.yaml");
        write_plan(
            &dir,
            "combination.yaml",
            &text.replace("TASK_LONG", "EDITED_BY_PERSON"),
        );
    });
    let o = orquesta_vars(
        p,
        &[
            "new",
            "c35",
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
        ],
    );
    editor.join().unwrap();
    assert_eq!(
        o.status.code(),
        Some(4),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let combination = plan_yaml(&job_dir(p, "c35"), "combination.yaml");
    assert!(combination.contains("EDITED_BY_PERSON"), "{combination}");
    assert!(!combination.contains("research-edit"), "{combination}");
    assert!(state(p).contains("proposal"), "{}", state(p));
}

#[test]
fn two_growths_in_parallel_are_validated_against_updated_plan() {
    let d = build();
    let p = d.path();
    repo(p, "");
    propose(
        p,
        "c36",
        "steps:
  - name: a
    harness: claude
    model: m
    session: new
    task: TASK_SHORT
    writes: [src/a/]
    depends_on: []
  - name: b
    harness: claude
    model: m
    session: new
    task: TASK_LONG
    writes: [src/b/]
    depends_on: []
",
    );
    ok(&orquesta(p, &["approve", "c36"], false));
    let order = p.join("orden");
    fs::create_dir_all(&order).unwrap();
    let a = "why: a asks
steps:
  - name: new-a
    harness: claude
    model: m
    session: new
    task: NEW_A
    writes: [.orquesta-new-a/]
";
    let b = "why: b asks
steps:
  - name: new-b
    harness: claude
    model: m
    session: new
    task: NEW_B
    writes: [.orquesta-new-b/]
    insert_before: [new-a]
";
    ok(&orquesta_vars(
        p,
        &["run", "c36", "--parallel", "2"],
        &[
            ("FAKE_ORDER", order.to_str().unwrap()),
            ("FAKE_GROW_A", a),
            ("FAKE_GROW_B", b),
        ],
    ));
    let history = history_jsonl(&job_dir(p, "c36"));
    assert_eq!(
        history
            .lines()
            .filter(|l| l.contains("\"outcome\":\"applied\""))
            .count(),
        2,
        "{history}"
    );
    let combination = plan_yaml(&job_dir(p, "c36"), "combination.yaml");
    assert!(
        combination.contains("new-a") && combination.contains("new-b"),
        "{combination}"
    );
    assert!(state(p).contains("run"), "{}", state(p));
}

#[test]
fn a_request_that_writes_leaves_a_proposal() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to write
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
            "c40",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    assert!(state(p).contains("proposal"), "{}", state(p));
    let combination = plan_yaml(&job_dir(p, "c40"), "combination.yaml");
    assert!(combination.contains("name: write-more"), "{combination}");
    assert!(combination.contains("name: review-2"), "{combination}");
    ok(&orquesta(p, &["approve", "c40"], false));
    let history = history_jsonl(&job_dir(p, "c40"));
    assert!(history.contains("\"outcome\":\"applied\""), "{history}");
}

#[test]
fn a_request_that_writes_with_follow_up_leaves_one_line_and_attributes_what_was_added() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let grow = "why: need to write
keep_going: true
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
            "c48",
            "--harness",
            "claude",
            "--model",
            "m",
            "--writes",
            "docs/",
            "PRODUCE",
        ],
        &[("FAKE_GROW", grow), ("FAKE_GROW_STEP", "author")],
    ));
    assert!(state(p).contains("proposal"), "{}", state(p));
    ok(&orquesta(p, &["approve", "c48"], false));
    let history = history_jsonl(&job_dir(p, "c48"));
    let lines: Vec<serde_json::Value> = history
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 1, "{history}");
    assert_eq!(lines[0]["outcome"], "applied", "{history}");
    let steps = lines[0]["steps"].as_array().unwrap();
    assert!(steps.iter().any(|p| p == "write-more"), "{history}");
    assert!(steps.iter().any(|p| p == "follow-up-author"), "{history}");
    assert!(steps.iter().any(|p| p == "review-2"), "{history}");
}

#[test]
fn a_pending_item_that_can_no_longer_be_applied_is_deleted() {
    let d = build();
    let p = d.path();
    repo(p, "");
    let order = p.join("orden");
    fs::create_dir_all(&order).unwrap();
    let grow = "why: need to write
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
            job: orquesta_engine::JobId::new("c49").unwrap(),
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
            "c49",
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
    let dir = job_dir(p, "c49");
    let mut pending = pending_yaml(&dir).expect("the pending item is saved");
    if !pending.ends_with('\n') {
        pending.push('\n');
    }
    pending.push_str("  insert_before:\n    write-more: [author]\n");
    write_pending_yaml(&dir, &pending);
    ok(&orquesta(p, &["resume", "c49"], false));
    assert!(
        pending_yaml(&dir).is_none(),
        "the discarded pending item is not left on disk"
    );
    let history = history_jsonl(&dir);
    let lines: Vec<serde_json::Value> = history
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 1, "{history}");
    assert_eq!(lines[0]["outcome"], "discarded", "{history}");
}

#[test]
fn review_does_not_offer_growth() {
    let d = build();
    let p = d.path();
    repo(p, "");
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
    let prompt = fs::read_to_string(job_dir(p, "c10").join("02-review.prompt.md")).unwrap();
    assert!(!prompt.contains("grow/"), "{prompt}");
}
