//! The author/reviewer/fix/approval cycle, the notes and the new session.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;

use std::fs;

#[test]
fn fix_starts_from_zero_with_author_note() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "t1",
            "--harness",
            "claude",
            "--model",
            "m",
            "design X",
        ],
        false,
    ));
    assert!(job_dir(p, "t1").join("notes/author.md").is_file());
    ok(&orquesta(p, &["fix", "t1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls.lines().last().unwrap();
    assert!(!fix.contains("--resume"), "{fix}");
    assert!(
        fix.contains("NOTE from author") && fix.contains("design X"),
        "carries the note and the author's task: {fix}"
    );
}

#[test]
fn a_job_without_notes_continues_with_the_author_summary() {
    // A job from before the notes: resuming its session cost US$8.16 in 6 turns. Without a
    // note, the author's final summary serves as the note, and the fix starts from zero all the same.
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "t1",
            "--harness",
            "claude",
            "--model",
            "m",
            "design X",
        ],
        false,
    ));
    fs::remove_dir_all(job_dir(p, "t1").join("notes")).unwrap();
    ok(&orquesta(p, &["fix", "t1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls.lines().last().unwrap();
    assert!(!fix.contains("--resume"), "{fix}");
    assert!(
        fix.contains("wrote docs/x.md") && fix.contains("design X"),
        "carries the summary and the author's task: {fix}"
    );
}

#[test]
fn new_session_receives_what_person_asked_in_each_step() {
    // With the author, the person speaks through the task and through the messages of each `fix` or
    // `follow_up`: if only the author's task arrived, the new session would lose what was asked later.
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "t1",
            "--harness",
            "claude",
            "--model",
            "m",
            "design X",
        ],
        false,
    ));
    ok(&orquesta(
        p,
        &["continue", "t1", "use tables, not lists"],
        false,
    ));
    ok(&orquesta(p, &["continue", "t1", "add a summary"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let last_run = calls
        .lines()
        .rev()
        .find(|l| l.contains("add a summary"))
        .unwrap();
    assert!(!last_run.contains("--resume"), "{last_run}");
    assert!(
        last_run.contains("use tables, not lists"),
        "carries what was asked in the previous continue: {last_run}"
    );
}

#[test]
fn without_note_it_is_asked_once_and_then_halts() {
    let d = build();
    let p = d.path();
    let new = [
        "new",
        "t1",
        "--harness",
        "claude",
        "--model",
        "m",
        "design X",
    ];
    ok(&orquesta_env(p, &new, "FAKE_NO_NOTE"));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(
        calls
            .lines()
            .any(|l| l.contains("You did not leave the handoff note")
                && l.contains("--resume ses-author")),
        "{calls}"
    );
    assert!(job_dir(p, "t1").join("notes/author.md").is_file());

    let d = build();
    let p = d.path();
    let o = orquesta_value(p, &new, "FAKE_NO_NOTE", "terco");
    assert_ne!(o.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("handoff note"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn approving_saves_the_snapshot_of_the_deliverable() {
    let d = build();
    let p = d.path();
    repo(p, ".orquesta/\n");
    ok(&orquesta(
        p,
        &[
            "new",
            "t1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE e IMPLEMENT",
        ],
        false,
    ));
    ok(&orquesta(p, &["approve", "t1"], false));
    let snapshot: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(job_dir(p, "t1").join("approved.json")).unwrap())
            .unwrap();
    let yaml = job_yaml(&job_dir(p, "t1"));
    let unix = yaml
        .lines()
        .find_map(|l| l.trim().strip_prefix("unix:"))
        .expect(&yaml)
        .trim();
    assert_eq!(snapshot["unix"].to_string(), unix);
    assert!(
        snapshot["files"]["docs/x.md"]["Text"].is_string(),
        "{snapshot}"
    );
}

#[test]
fn author_reviewer_fix_and_approval() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "t1",
            "--harness",
            "claude",
            "--model",
            "m",
            "design X",
        ],
        false,
    ));
    assert!(job_yaml(&job_dir(p, "t1")).contains("ses-author"));
    // `new` sets up the author plus the automatic review, and runs both.
    assert!(job_dir(p, "t1").join("review-review.md").exists());
    ok(&orquesta(p, &["fix", "t1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(
        !lines[1].contains("--resume"),
        "the reviewer does not resume: {}",
        lines[1]
    );
    assert!(
        !lines[2].contains("--resume") && lines[2].contains("NOTE from author"),
        "the fix starts from zero with the author's note: {}",
        lines[2]
    );
    assert!(lines[2].contains("review-review.md"));

    ok(&orquesta(p, &["approve", "t1"], false));
    ok(&orquesta(p, &["close", "t1"], false));
    let state = orquesta(p, &["status"], false);
    let output = String::from_utf8_lossy(&state.stdout);
    assert!(
        output.contains("t1") && output.contains("closed") && output.contains("3 runs"),
        "{output}"
    );
    // Reopening gives the job back: it is no longer closed.
    ok(&orquesta(
        p,
        &["reopen", "t1", "--reason", "origin fix"],
        false,
    ));
    let state = orquesta(p, &["status"], false);
    let output = String::from_utf8_lossy(&state.stdout);
    assert!(!output.contains("closed"), "{output}");
}

#[test]
fn prompt_not_passed_in_docker_args() {
    let d = build();
    let p = d.path();
    let mark = "marca-del-prompt-8h";
    ok(&orquesta(
        p,
        &["new", "t40", "--harness", "claude", "--model", "m", mark],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        !docker.contains(mark),
        "the prompt ended up in the docker arguments: {docker}"
    );
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(
        run.split_whitespace().any(|a| a == "-i"),
        "without -i, Docker does not connect the stdin where the prompt goes: {run}"
    );
    let prompt = fs::read_to_string(job_dir(p, "t40").join("01-author.prompt.md")).unwrap();
    assert!(prompt.contains(mark), "{prompt}");
    let log = fs::read_to_string(job_dir(p, "t40").join("01-author.jsonl")).unwrap();
    assert_eq!(
        log.lines().next(),
        Some("# orquesta-harness: claude"),
        "the log does not start with its harness"
    );
}

#[test]
fn a_300_kib_prompt_is_assembled_and_arrives_via_stdin() {
    let d = build();
    let p = d.path();
    let task = format!("inicio-300k-{}-fin-300k", "x".repeat(300 * 1024));
    fs::write(p.join("tarea.txt"), &task).unwrap();
    ok(&orquesta(
        p,
        &[
            "new",
            "t41",
            "--harness",
            "claude",
            "--model",
            "m",
            "@tarea.txt",
        ],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        docker.lines().all(|l| l.len() < 10_000),
        "the prompt ended up in the docker arguments"
    );
    let prompt = fs::read_to_string(job_dir(p, "t41").join("01-author.prompt.md")).unwrap();
    assert!(prompt.len() > 300 * 1024, "{}", prompt.len());
    // The fake agent rebuilds the prompt from stdin and records what it received.
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(
        calls.contains("inicio-300k-") && calls.contains("-fin-300k"),
        "the prompt did not reach the agent through stdin"
    );
}

#[test]
fn each_agent_runs_in_container_with_token_by_name() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t4", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let root = p.canonicalize().unwrap().display().to_string();
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(run.contains("-e CLAUDE_CODE_OAUTH_TOKEN"), "{run}");
    assert!(
        !docker.contains(TOKEN),
        "the token value ended up in the docker arguments"
    );
    // The author writes the whole project: it works in its own space, mounted at the project's path
    // (review 11, step 9). The person's tree is not mounted with write access.
    assert!(
        run.contains(&format!(":{root} -w {root}")) && run.contains("/spaces/t4/"),
        "{run}"
    );
    assert!(!run.contains(&format!("-v {root}:{root} ")), "{run}");
    assert!(
        run.contains("--user ") && run.contains(":/home/agente") && run.contains("orquesta-home-"),
        "{run}"
    );
    assert!(
        run.contains("--permission-mode bypassPermissions") && run.contains("--strict-mcp-config"),
        "{run}"
    );
}

#[test]
fn reviewer_only_writes_its_review_and_nobody_writes_orquesta() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t12", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let r = p.canonicalize().unwrap().display().to_string();
    let runs: Vec<&str> = docker.lines().filter(|l| l.starts_with("run ")).collect();
    assert_eq!(runs.len(), 2, "{docker}");
    let (author, reviewer) = (runs[0], runs[1]);
    let orq = format!("-v {r}/.orquesta:{r}/.orquesta:ro ");
    assert!(
        author.contains(&format!(":{r} -w"))
            && author.contains("/spaces/t12/")
            && !author.contains(&format!("-v {r}:{r} "))
            && author.contains(&orq),
        "{author}"
    );
    assert!(
        reviewer.contains(&format!("-v {r}:{r}:ro -w")) && reviewer.contains(&orq),
        "{reviewer}"
    );
    let dir = format!("{r}/.orquesta-review/t12/review");
    // The report folder is the host's, mounted over the path the plan names: the report never lands in
    // the person's tree, and the host made the mount point (docker would leave it owned by root).
    assert!(
        reviewer.contains("/jobs/t12/review-out/review:") && reviewer.contains(&format!(":{dir} ")),
        "the review folder comes from the host: {reviewer}"
    );
    assert!(
        !reviewer.contains(&format!("-v {dir}:{dir} ")),
        "the project path is not mounted over itself: {reviewer}"
    );
    assert!(
        std::path::Path::new(&dir).is_dir(),
        "the mount point is made by the host"
    );
    assert!(
        !std::path::Path::new(&dir).join("review.md").exists(),
        "the review is not in the project"
    );
    assert!(job_dir(p, "t12").join("review-review.md").exists());
}

#[test]
fn read_only_author_and_context_survive_proceed_and_reviewer() {
    let d = build();
    let p = d.path();
    let outside = build();
    let file = outside.path().join("plan.md");
    fs::write(&file, "the plan").unwrap();
    let context = file.canonicalize().unwrap().display().to_string();
    let r = p.canonicalize().unwrap().display().to_string();

    let args = [
        "new",
        "t30",
        "--harness",
        "claude",
        "--model",
        "m",
        "--writes",
        "docs",
        "--context",
        context.as_str(),
        "x",
    ];
    ok(&orquesta(p, &args, false));
    ok(&orquesta(p, &["continue", "t30"], false));

    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let runs: Vec<&str> = docker.lines().filter(|l| l.starts_with("run ")).collect();
    assert_eq!(runs.len(), 4, "{docker}");
    for (i, run) in runs.iter().enumerate() {
        assert!(
            run.contains(&format!("-v {r}:{r}:ro -w")),
            "the project is read-only in run {i}: {run}"
        );
        assert!(
            run.contains(&format!("-v {context}:{context}:ro")),
            "the context is missing in run {i}: {run}"
        );
        if i == 0 || i == 2 {
            assert!(
                run.contains(&format!("-v {r}/docs:{r}/docs")),
                "the writable area is missing in run {i}: {run}"
            );
        }
    }

    let author = fs::read_to_string(job_dir(p, "t30").join("01-author.prompt.md")).unwrap();
    assert!(author.contains("you can write only to `docs`"), "{author}");
    assert!(
        author.contains(&format!(
            "Reading material outside the project: `{context}`"
        )),
        "{author}"
    );
    let reviewer = fs::read_to_string(job_dir(p, "t30").join("04-review-2.prompt.md")).unwrap();
    assert!(
        reviewer.contains(&format!(
            "Reading material outside the project: `{context}`"
        )),
        "{reviewer}"
    );

    let plan = plan_yaml(&job_dir(p, "t30"), "combination.approved.yaml");
    assert!(
        plan.contains("writes:")
            && plan.contains("- docs")
            && plan.contains("context:")
            && plan.contains(&context),
        "{plan}"
    );
}

#[test]
fn new_validates_context_and_writes_it_before_launching_author() {
    let d = build();
    let p = d.path();
    let base = ["new", "e1", "--harness", "claude", "--model", "m"];

    let outside = build();
    let missing = outside.path().join("does-not-exist");
    let missing = missing.display().to_string();
    let mut args = base.to_vec();
    args.extend(["--context", missing.as_str(), "x"]);
    let o = orquesta(p, &args, false);
    assert_eq!(o.status.code(), Some(64));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains(&missing),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );

    fs::create_dir_all(p.join("docs/ctx")).unwrap();
    let inside = p
        .join("docs/ctx")
        .canonicalize()
        .unwrap()
        .display()
        .to_string();
    let mut args = base.to_vec();
    args.extend(["--context", inside.as_str(), "x"]);
    let o = orquesta(p, &args, false);
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains(&inside) && err.contains("inside the project"),
        "{err}"
    );

    let mut args = base.to_vec();
    args.extend(["--writes", "../outside", "x"]);
    let o = orquesta(p, &args, false);
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("../outside") && err.contains("outside the project"),
        "{err}"
    );

    fs::write(p.join("nota.txt"), "x").unwrap();
    let mut args = base.to_vec();
    args.extend(["--writes", "nota.txt", "x"]);
    let o = orquesta(p, &args, false);
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("nota.txt") && err.contains("is a file"),
        "{err}"
    );

    for dot in [".", "./"] {
        let mut args = base.to_vec();
        args.extend(["--writes", dot, "x"]);
        let o = orquesta(p, &args, false);
        assert_eq!(o.status.code(), Some(64));
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(
            err.contains(dot) && err.contains("restricts nothing"),
            "{err}"
        );
    }
}

#[test]
fn a_review_without_shape_is_asked_to_fix_once_to_the_same_reviewer() {
    let d = build();
    let p = d.path();
    ok(&orquesta_env(
        p,
        &["new", "t13", "--harness", "claude", "--model", "m", "x"],
        "FAKE_BAD_REVIEW",
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls.lines().nth(2).expect(&calls);
    assert!(
        fix.contains("--resume ses-author") && fix.contains("is missing **Evidence.**"),
        "{fix}"
    );
    assert!(job_dir(p, "t13").join("03-review-shape.jsonl").exists());
    // The fix finds the reviewer's review, not the retry's.
    ok(&orquesta(p, &["fix", "t13"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls.lines().nth(3).expect(&calls);
    assert!(
        fix.contains("Its review is in") && fix.contains("review-review.md"),
        "{fix}"
    );
}

#[test]
fn a_fix_that_does_not_answer_each_finding_does_not_advance() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t14", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let o = orquesta_env(p, &["fix", "t14"], "FAKE_BAD_ANSWER");
    assert_eq!(o.status.code(), Some(3));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("still lacks the requested shape")
            && err.contains("answers to findings 1 are missing"),
        "{err}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 4, "a single retry: {calls}");
    let state = String::from_utf8_lossy(&orquesta(p, &["status"], false).stdout).to_string();
    assert!(
        state.contains("halted"),
        "the stage does not advance: {state}"
    );
}

#[test]
fn fix_with_message_carries_person_decisions() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t15", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    ok(&orquesta(
        p,
        &[
            "fix",
            "t15",
            "decision: do not touch the read-only endpoints",
        ],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "t15").join("03-fix.prompt.md")).unwrap();
    assert!(
        prompt.contains("decision: do not touch the read-only endpoints"),
        "{prompt}"
    );
    assert!(
        prompt.contains("person's decisions")
            && prompt.contains("take precedence over what the review leaves open"),
        "{prompt}"
    );

    // Without a message, the prompt stays as before: the decisions section is not added.
    ok(&orquesta(
        p,
        &["new", "t16", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    ok(&orquesta(p, &["fix", "t16"], false));
    let sin = fs::read_to_string(job_dir(p, "t16").join("03-fix.prompt.md")).unwrap();
    assert!(
        !sin.contains("The person's decisions") && !sin.contains("person's decisions"),
        "{sin}"
    );
    assert!(
        sin.contains("Fix it based on the review")
            && sin.contains("All the findings, each one once."),
        "{sin}"
    );
}

#[test]
fn focused_review_adds_without_replacing_evidence_rules() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t17", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    ok(&orquesta(
        p,
        &["review", "t17", "--focus", "quality: names and duplication"],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "t17").join("03-review-2.prompt.md")).unwrap();
    assert!(
        prompt.contains("Focus of this review:")
            && prompt.contains("quality: names and duplication"),
        "{prompt}"
    );
    assert!(
        prompt.contains("**Evidence.**")
            && prompt.contains("**Consequence.**")
            && prompt.contains("**What to change.**"),
        "the focus does not replace the evidence rules: {prompt}"
    );
}

#[test]
fn review_focus_can_be_read_from_file() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t18", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    fs::write(p.join("rubrica.md"), "Review the login security.\n").unwrap();
    ok(&orquesta(
        p,
        &["review", "t18", "--focus", "@rubrica.md"],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "t18").join("03-review-2.prompt.md")).unwrap();
    assert!(prompt.contains("Review the login security."), "{prompt}");
}

#[test]
fn new_author_knows_unapproved_files_from_other_task() {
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
            "PRODUCE",
        ],
        false,
    ));
    // A.5: a second writer over the tree that `c11` holds is not launched without confirming.
    let refused = orquesta(
        p,
        &["new", "c12", "--harness", "claude", "--model", "m", "x"],
        false,
    );
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("`c11`") && stderr.contains("--confirm-shared-tree"),
        "{stderr}"
    );
    ok(&orquesta(
        p,
        &[
            "new",
            "c12",
            "--harness",
            "claude",
            "--model",
            "m",
            "--confirm-shared-tree",
            "x",
        ],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "c12").join("01-author.prompt.md")).unwrap();
    assert!(
        prompt.contains("- `docs/x.md`: from `c11` (not approved)"),
        "{prompt}"
    );
    // The task that produced it does not warn itself.
    let own = fs::read_to_string(job_dir(p, "c11").join("01-author.prompt.md")).unwrap();
    assert!(!own.contains("from another task"), "{own}");
}

#[test]
fn review_without_model_uses_its_role_in_policy() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t30", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    fs::write(
        p.join(".orquesta/policy.yaml"),
        "models:\n  by_role:\n    review: judge-model\n",
    )
    .unwrap();
    ok(&orquesta(p, &["review", "t30"], false));
    let comb = plan_yaml(&job_dir(p, "t30"), "combination.yaml");
    assert!(comb.contains("model: judge-model"), "{comb}");
    // A flag overrides the policy.
    ok(&orquesta(p, &["review", "t30", "--model", "other"], false));
    let comb = plan_yaml(&job_dir(p, "t30"), "combination.yaml");
    assert!(comb.contains("model: other"), "{comb}");

    // The automatic review of a new job too.
    ok(&orquesta(
        p,
        &["new", "t31", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let comb = plan_yaml(&job_dir(p, "t31"), "combination.yaml");
    assert!(
        comb.contains("model: m") && comb.contains("model: judge-model"),
        "{comb}"
    );
}

#[test]
fn a_review_the_reviewer_did_not_write_does_not_count_as_their_own() {
    // A11: what is in the review folder before the reviewer runs (an old run, or something a step
    // with write access to the whole project planted) is not this run's review.
    let d = build();
    let p = d.path();
    let dir = p.join(".orquesta-review/t13/review");
    fs::create_dir_all(&dir).unwrap();
    let planted = "## 1. All perfect\n**Evidence.** a\n**Consequence.** b\n**What to change.** c\n**Environment.** d\n**Files.** none\n";
    fs::write(dir.join("review.md"), planted).unwrap();
    let o = orquesta_env(
        p,
        &["new", "t13", "--harness", "claude", "--model", "m", "x"],
        "FAKE_REVIEW_NOTHING",
    );
    let copy = job_dir(p, "t13").join("review-review.md");
    assert!(
        !o.status.success() || !copy.exists(),
        "the planted review was taken as the reviewer's: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}
