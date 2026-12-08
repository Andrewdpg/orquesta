//! Jobs with a plan: creation, module, parallel, cycles and review of the plan.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;
use orquesta_env::environment::Environment;

use std::fs;

#[test]
fn new_with_module_saves_it() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "mod1",
            "--module",
            "auth",
            "--harness",
            "claude",
            "--model",
            "m",
            "x",
        ],
        false,
    ));
    let yaml = job_yaml(&job_dir(p, "mod1"));
    assert!(yaml.contains("module: auth"), "{yaml}");
    assert!(state(p).contains("auth"), "{}", state(p));
}

#[test]
fn new_with_part_saves_it() {
    let d = build();
    let p = d.path();
    let args = ["--harness", "claude", "--model", "m", "x"];
    ok(&orquesta(p, &[&["new", "t1"], &args[..]].concat(), false));
    ok(&orquesta(
        p,
        &[&["new", "t2", "--part-of", "t1"], &args[..]].concat(),
        false,
    ));
    let yaml = job_yaml(&job_dir(p, "t2"));
    assert!(
        yaml.contains("part_of:") && yaml.contains("job: t1"),
        "{yaml}"
    );
    assert!(yaml.contains("up_to_date_unix:"), "{yaml}");
}

#[test]
fn propose_with_module_saves_it() {
    let d = build();
    let p = d.path();
    fs::write(p.join("comb.yaml"), COMBINATION).unwrap();
    ok(&orquesta(
        p,
        &["propose", "mod2", "@comb.yaml", "--module", "pagos"],
        false,
    ));
    let yaml = job_yaml(&job_dir(p, "mod2"));
    assert!(yaml.contains("module: pagos"), "{yaml}");
    assert!(state(p).contains("pagos"), "{}", state(p));
}

#[test]
fn new_plan_with_part_guard_origin_and_up_to_date_mark() {
    let d = build();
    let other = build();
    let args = ["--harness", "claude", "--model", "m", "x"];
    ok(&orquesta(
        other.path(),
        &[&["new", "t1"], &args[..]].concat(),
        false,
    ));
    let part = format!("t1@{}", other.path().display());
    ok(&orquesta_vars(
        d.path(),
        &[
            "new",
            "t2",
            "--plan",
            "x",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            &part,
        ],
        &[(
            "FAKE_COMBINATION",
            &orquesta_domain::floor::combination_example(),
        )],
    ));
    let yaml = job_yaml(&job_dir(d.path(), "t2"));
    let root = other.path().canonicalize().unwrap();
    assert!(
        yaml.contains("part_of:") && yaml.contains("job: t1"),
        "{yaml}"
    );
    assert!(yaml.contains(&root.display().to_string()), "{yaml}");
    let unix: u64 = yaml
        .lines()
        .find_map(|l| l.strip_prefix("up_to_date_unix:"))
        .expect("up_to_date_unix")
        .trim()
        .parse()
        .unwrap();
    assert!(unix > 0, "{yaml}");
}

#[test]
fn new_with_plan_leaves_proposal() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "t",
            "--plan",
            "x",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        &[(
            "FAKE_COMBINATION",
            &orquesta_domain::floor::combination_example(),
        )],
    );
    ok(&o);
    let t = job_dir(p, "t");
    assert!(plan_if_exists(&t, "combination.proposed.yaml").is_some());
    assert!(plan_if_exists(&t, "combination.yaml").is_some());
    let yaml = job_yaml(&t);
    assert!(!yaml.contains("module:"), "{yaml}");
    assert!(state(p).contains("proposal"), "{}", state(p));
}

#[test]
fn a_proposal_that_does_not_meet_leaves_no_dir_and_states_all_its_errors() {
    let d = build();
    let p = d.path();
    let bad = orquesta_domain::floor::combination_example()
        .replace("name: structure\n", "name: structure\n    role: analyst\n")
        .replace("shape: review", "shape: review\n    role: other");
    let o = orquesta_vars(
        p,
        &[
            "new",
            "t",
            "--plan",
            "x",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        &[("FAKE_COMBINATION", bad.as_str())],
    );
    assert!(!o.status.success());
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("`analyst`") && err.contains("`other`"),
        "both errors in the same message: {err}"
    );
    assert!(!job_dir(p, "t").exists());
    assert!(!p.join(".orquesta-proposal/t").exists());
}

#[test]
fn new_with_plan_and_module_saves_it() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "tm",
            "--plan",
            "x",
            "--module",
            "auth",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        &[(
            "FAKE_COMBINATION",
            &orquesta_domain::floor::combination_example(),
        )],
    );
    ok(&o);
    let yaml = job_yaml(&job_dir(p, "tm"));
    assert!(yaml.contains("module: auth"), "{yaml}");
    assert!(state(p).contains("auth"), "{}", state(p));
}

#[test]
fn an_old_combination_asks_to_delete_its_job() {
    let d = build();
    let p = d.path();
    fs::write(
        p.join("old.yaml"),
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: t, writes: [docs/], phase: design}\n",
    )
    .unwrap();
    let o = orquesta(p, &["propose", "old", "@old.yaml"], false);
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("phase"), "{err}");
}

#[test]
fn parallel_comes_from_global_config() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".config/orquesta")).unwrap();
    fs::write(p.join(".config/orquesta/config.yaml"), "parallel: 1\n").unwrap();
    let combo = "steps:\n  - name: long\n    harness: claude\n    model: m\n    session: new\n    task: TASK_LONG\n    writes: [.orquesta-a/]\n    depends_on: []\n  - name: corta\n    harness: claude\n    model: m\n    session: new\n    task: TASK_SHORT\n    writes: [.orquesta-b/]\n    depends_on: []\n";
    propose(p, "pc", combo);
    ok(&orquesta(p, &["approve", "pc"], false));
    let marks = p.join("serial");
    fs::create_dir_all(&marks).unwrap();
    // The short one fails if it starts before the long one finishes: it only passes with the config's cap.
    ok(&orquesta_vars(
        p,
        &["run", "pc"],
        &[("FAKE_SERIAL", marks.to_str().unwrap())],
    ));
    assert!(marks.join("b-start").exists());
}

#[test]
fn parallel_flag_overrides_environment_and_config() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".config/orquesta")).unwrap();
    fs::write(p.join(".config/orquesta/config.yaml"), "parallel: 1\n").unwrap();
    let combo = "steps:\n  - name: long\n    harness: claude\n    model: m\n    session: new\n    task: TASK_LONG\n    writes: [.orquesta-a/]\n    depends_on: []\n  - name: corta\n    harness: claude\n    model: m\n    session: new\n    task: TASK_SHORT\n    writes: [.orquesta-b/]\n    depends_on: []\n";
    propose(p, "pf", combo);
    ok(&orquesta(p, &["approve", "pf"], false));
    let marks = p.join("serial");
    fs::create_dir_all(&marks).unwrap();
    ok(&orquesta_vars(
        p,
        &["run", "pf", "--parallel", "1"],
        &[
            ("FAKE_SERIAL", marks.to_str().unwrap()),
            ("ORQUESTA_PARALLEL", "2"),
        ],
    ));
}

#[test]
fn a_malformed_parallel_in_the_config_halts_before_launching_agents() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".config/orquesta")).unwrap();
    fs::write(p.join(".config/orquesta/config.yaml"), "parallel: two\n").unwrap();
    let combo = "steps:\n  - name: a\n    harness: claude\n    model: m\n    session: new\n    task: TASK_A\n    writes: [.orquesta-a/]\n    depends_on: []\n  - name: b\n    harness: claude\n    model: m\n    session: new\n    task: TASK_B\n    writes: [.orquesta-b/]\n    depends_on: []\n";
    propose(p, "pm", combo);
    ok(&orquesta(p, &["approve", "pm"], false));
    let err = failure(&orquesta(p, &["run", "pm"], false), 64);
    assert!(err.contains("malformed"), "{err}");
    assert!(!p.join("llamadas.log").exists());
}

#[test]
fn plan_fix_knows_where_review_is() {
    let d = build();
    let p = d.path();
    propose(p, "cp1", WITH_REVIEW);
    ok(&orquesta(p, &["approve", "cp1"], false));
    ok(&orquesta(p, &["run", "cp1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls.lines().nth(2).expect(&calls);
    assert!(
        fix.contains("Its review is in")
            && fix.contains(&format!(
                "{}/review-reviewer.md",
                job_dir(p, "cp1").display()
            )),
        "the fix has to know where the review is: {fix}"
    );
    assert!(
        fix.contains("partially applied"),
        "and it still asks for the answer per finding: {fix}"
    );
}

#[test]
fn plan_reviewer_receives_baselines() {
    let d = build();
    let p = d.path();
    fs::write(p.join("AGENTS.md"), "Conventions.\n").unwrap();
    write_baselines(
        p,
        "guidelines: [AGENTS.md]\nchecks:\n  - { name: ok, command: 'true' }\n",
    );
    let outside = tempfile::tempdir().unwrap();
    let brief = outside.path().join("brief.md");
    fs::write(&brief, "The external request.\n").unwrap();
    let context = brief.canonicalize().unwrap().display().to_string();
    let combo = format!(
        "steps:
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
    focus: 'quality: names and duplication'
    context: [{context}]
"
    );
    propose(p, "cp2", &combo);
    ok(&orquesta(p, &["approve", "cp2"], false));
    ok(&orquesta(p, &["run", "cp2"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let reviewer = calls.lines().nth(1).expect(&calls);
    assert!(
        reviewer.contains("Review against them and, if a finding is about one, cite which.")
            && reviewer.contains("The last result of the project's baselines: they pass.")
            && reviewer.contains("Focus of this review:")
            && reviewer.contains("quality: names and duplication")
            && reviewer.contains("Reading material outside the project:")
            && reviewer.contains(&context),
        "the plan reviewer has to receive the baselines, the focus and the context: {reviewer}"
    );
}

#[test]
fn fix_chooses_review_it_depends_on() {
    let d = build();
    let p = d.path();
    let combo = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
    depends_on: []
  - name: review-a
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/a/]
    depends_on: [author]
  - name: review-b
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/b/]
    depends_on: [author]
  - name: fix
    harness: claude
    model: m
    session: author
    task: FIX
    shape: answer
    writes: [.orquesta-fix/]
    depends_on: [review-a]
";
    propose(p, "cp8", combo);
    ok(&orquesta(p, &["approve", "cp8"], false));
    ok(&orquesta(p, &["run", "cp8", "--parallel", "1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls
        .lines()
        .find(|l| l.contains("FIX") || l.contains("Its review is in"))
        .expect(&calls);
    assert!(
        fix.contains(&format!(
            "{}/review-review-a.md",
            job_dir(p, "cp8").display()
        )) && !fix.contains("review-review-b.md"),
        "the fix has to use the review it depends on: {fix}"
    );
}

#[test]
fn a_plan_context_is_validated_like_the_new_one() {
    let d = build();
    let p = d.path();
    fs::write(p.join("brief.md"), "Inside.\\n").unwrap();
    let base = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
    context: [{context}]
";
    fs::write(p.join("comb.yaml"), base.replace("{context}", "brief.md")).unwrap();
    let o = orquesta(p, &["propose", "cx1", "@comb.yaml"], false);
    assert_eq!(o.status.code(), Some(64));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("inside the project"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!job_dir(p, "cx1").exists());

    fs::write(
        p.join("comb.yaml"),
        base.replace("{context}", "does-not-exist.md"),
    )
    .unwrap();
    let o = orquesta(p, &["propose", "cx2", "@comb.yaml"], false);
    assert_eq!(o.status.code(), Some(64));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("does-not-exist.md"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!job_dir(p, "cx2").exists());
}

#[test]
fn new_runs_author_and_review() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "np1",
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
    assert_eq!(lines.len(), 2, "author and automatic review: {calls}");
    assert!(!lines[0].contains("--resume"), "{}", lines[0]);
    assert!(!lines[1].contains("--resume"), "{}", lines[1]);
    let t = job_dir(p, "np1");
    let plan = plan_yaml(&t, "combination.approved.yaml");
    assert!(plan.contains("name: author"), "{plan}");
    assert!(plan.contains("name: review"), "{plan}");
    assert!(plan.contains("shape: review"), "{plan}");
    assert!(t.join("review-review.md").exists());
    assert!(state(p).contains("run"), "{}", state(p));
}

#[test]
fn follow_up_adds_tracking_and_review() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "sg1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    ok(&orquesta(
        p,
        &["continue", "sg1", "continue with PRODUCE"],
        false,
    ));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 4, "follow-up and new review: {calls}");
    assert!(
        !lines[2].contains("--resume") && lines[2].contains("NOTE from author"),
        "{}",
        lines[2]
    );
    assert!(!lines[3].contains("--resume"), "{}", lines[3]);
    let plan = plan_yaml(&job_dir(p, "sg1"), "combination.approved.yaml");
    assert!(plan.contains("name: follow-up"), "{plan}");
    assert!(plan.contains("name: review-2"), "{plan}");
    assert_eq!(
        plan.matches("shape: review").count(),
        2,
        "the automatic review is added once per step that writes: {plan}"
    );
}

#[test]
fn fixing_adds_only_the_fix() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "co1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    ok(&orquesta(p, &["fix", "co1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3, "only the fix: {calls}");
    assert!(
        !lines[2].contains("--resume") && lines[2].contains("NOTE from author"),
        "{}",
        lines[2]
    );
    let plan = plan_yaml(&job_dir(p, "co1"), "combination.approved.yaml");
    assert!(plan.contains("name: fix"), "{plan}");
    assert_eq!(
        plan.matches("shape: review").count(),
        1,
        "the fix does not ask for another review: {plan}"
    );
}

#[test]
fn approving_rejects_a_step_that_writes_without_review() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "ar1",
        "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
  - name: review
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/review/]
",
    );
    // A person edits the proposal and leaves the step that writes without review: approving does not accept it.
    write_plan(
        &job_dir(p, "ar1"),
        "combination.yaml",
        "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
",
    );
    let err = failure(&orquesta(p, &["approve", "ar1"], false), 64);
    assert!(err.contains("rule 1") && err.contains("author"), "{err}");
}

#[test]
fn reopen_an_approved_plan_returns_to_run() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    let d = job_dir(p, "rp1");
    fs::create_dir_all(&d).unwrap();
    write_job_yaml(
        &d,
        "harness: claude\nmodel: m\ntask: t\nstage: approved\nauthor_session: s\napproval:\n  by: ana\n  unix: 1\n",
    );
    write_plan(
        &d,
        "combination.yaml",
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: t, writes: [docs/]}\n  - {name: review, harness: claude, model: m, session: new, task: t, shape: review, writes: [.orquesta-review/review/]}\n",
    );
    orquesta_engine::cases::Reopen {
        job: orquesta_engine::JobId::new("rp1").unwrap(),
        reason: "go back to fixing".into(),
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap();
    let t = orquesta_engine::job::queries::load(p, &orquesta_engine::JobId::new("rp1").unwrap())
        .unwrap();
    assert_eq!(t.stage(), orquesta_domain::job::Stage::Run);
    assert!(t.approval().is_none());
    assert_eq!(t.previous_approvals().len(), 1);
}

#[test]
fn new_review_fix_and_follow_report_each_run_step() {
    let d = build();
    let p = d.path();
    let vars = [("FAKE_SINGLE_SESSION", "1")];
    let mut cases: Vec<(Vec<&str>, usize)> = vec![
        (
            vec![
                "new",
                "ps1",
                "--harness",
                "claude",
                "--model",
                "m",
                "PRODUCE",
            ],
            2,
        ),
        (vec!["review", "ps1"], 1),
        (vec!["fix", "ps1"], 1),
        (vec!["continue", "ps1"], 2),
    ];
    while let Some((args, expected)) = cases.first().cloned() {
        cases.remove(0);
        let o = orquesta_vars(p, &args, &vars);
        ok(&o);
        let output = String::from_utf8_lossy(&o.stdout);
        let lines: Vec<&str> = output.lines().filter(|l| l.starts_with("ok:")).collect();
        assert_eq!(
            lines.len(),
            expected,
            "`{}` has to report one step per line: {output}",
            args[0]
        );
        for line in lines {
            assert!(
                line.contains("US$") && line.contains("session "),
                "each step carries its cost and its session: {line}"
            );
        }
    }
}

#[test]
fn add_leaves_a_proposal_with_the_new_steps() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "sm1",
        "steps:
  - {name: author, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/]}
  - {name: review, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}
",
    );
    ok(&orquesta(p, &["approve", "sm1"], false));
    let proposal = "steps:
  - {name: author, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/]}
  - {name: review, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}
  - {name: extra, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/extra/]}
  - {name: review-2, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review-2/]}
";
    let o = orquesta_vars(
        p,
        &[
            "add-step",
            "sm1",
            "add an extra step",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        &[("FAKE_COMBINATION", proposal)],
    );
    ok(&o);
    let t = job_dir(p, "sm1");
    let yaml = job_yaml(&t);
    assert!(yaml.contains("stage: proposal"), "{yaml}");
    let combination = plan_yaml(&t, "combination.proposed.yaml");
    assert!(combination.contains("name: extra"), "{combination}");
    let approved = plan_yaml(&t, "combination.approved.yaml");
    assert!(!approved.contains("name: extra"), "{approved}");
    let proposer = provenance_json(&t);
    assert!(proposer.contains("add an extra step"), "{proposer}");
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 1, "{calls}");
}

#[test]
fn done_step_is_not_edited() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "he1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let plan = plan_yaml(&job_dir(p, "he1"), "combination.yaml");
    let c = orquesta_engine::combination::read(p, &plan).unwrap();
    let mut changed = serde_json::to_value(&c).unwrap();
    changed["steps"][0]["task"] = serde_json::json!("ANOTHER THING");
    let changed = serde_json::to_string(&changed).unwrap();
    let err = orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("he1").unwrap(),
        combination: changed,
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(
        err.message(orquesta_core::Locale::En).contains("author")
            && err
                .message(orquesta_core::Locale::En)
                .contains("already done"),
        "{err}"
    );
    let mut without_author = serde_json::to_value(&c).unwrap();
    without_author["steps"]
        .as_array_mut()
        .unwrap()
        .retain(|p| p["name"] != "author");
    let without_author = serde_json::to_string(&without_author).unwrap();
    let err = orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("he1").unwrap(),
        combination: without_author,
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(
        err.message(orquesta_core::Locale::En).contains("author")
            && err
                .message(orquesta_core::Locale::En)
                .contains("already done"),
        "{err}"
    );
    let mut inserted = serde_json::to_value(&c).unwrap();
    inserted["steps"].as_array_mut().unwrap().insert(
        0,
        serde_json::json!({"name": "before","harness": "claude", "model": "m", "session": "new", "task": "PRODUCE", "writes": ["docs/before/"]}),
    );
    let inserted = serde_json::to_string(&inserted).unwrap();
    let err = orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("he1").unwrap(),
        combination: inserted,
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(
        err.message(orquesta_core::Locale::En).contains("author")
            && err
                .message(orquesta_core::Locale::En)
                .contains("already done"),
        "{err}"
    );
}

#[test]
fn an_invalid_edit_does_not_touch_the_plan() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "iv1",
        "steps:
  - {name: author, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/]}
  - {name: review, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}
",
    );
    let file = job_dir(p, "iv1");
    let before = plan_yaml(&file, "combination.yaml");
    let invalid = "steps:
  - {name: author, harness: claude, model: m, session: new, task: PRODUCE}
  - {name: review, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}
";
    let err = orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("iv1").unwrap(),
        combination: invalid.into(),
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(
        err.message(orquesta_core::Locale::En).contains("rule 2")
            && err.message(orquesta_core::Locale::En).contains("author"),
        "{err}"
    );
    assert_eq!(plan_yaml(&file, "combination.yaml"), before);
}

#[test]
fn editing_pending_of_plan_in_progress() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "ed1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let plan = plan_yaml(&job_dir(p, "ed1"), "combination.yaml");
    let c = orquesta_engine::combination::read(p, &plan).unwrap();
    let mut new = serde_json::to_value(&c).unwrap();
    new["steps"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name": "follow", "harness": "claude", "model": "m", "session": "author", "task": "PRODUCE", "writes": ["docs/"]}));
    let new = serde_json::to_string(&new).unwrap();
    orquesta_engine::cases::EditPlan {
        job: orquesta_engine::JobId::new("ed1").unwrap(),
        combination: new,
    }
    .execute(&Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap();
    assert_eq!(
        orquesta_engine::job::queries::load(p, &orquesta_engine::JobId::new("ed1").unwrap())
            .unwrap()
            .stage(),
        orquesta_domain::job::Stage::Ready
    );
    let plan = plan_yaml(&job_dir(p, "ed1"), "combination.yaml");
    assert!(
        plan.contains("name: follow") && plan.contains("name: review-2"),
        "the editor adds the automatic review: {plan}"
    );
    ok(&orquesta(p, &["run", "ed1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 4, "only the new steps run: {calls}");
    assert!(
        !lines[2].contains("--resume") && lines[2].contains("NOTE from author"),
        "{}",
        lines[2]
    );
    assert!(!lines[3].contains("--resume"), "{}", lines[3]);
}

#[test]
fn changing_the_module() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "md1",
        "steps:
  - {name: author, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/]}
  - {name: review, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}
",
    );
    let dir = job_dir(p, "md1");
    ok(&orquesta(p, &["module", "md1", "auth"], false));
    assert!(
        job_yaml(&dir).contains("module: auth"),
        "{}",
        job_yaml(&dir)
    );
    ok(&orquesta(p, &["module", "md1"], false));
    assert!(!job_yaml(&dir).contains("module:"), "{}", job_yaml(&dir));
}

#[test]
fn automatic_review_brings_task_and_author_summary() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "ar2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    let prompt = fs::read_to_string(job_dir(p, "ar2").join("02-review.prompt.md")).unwrap();
    assert!(prompt.contains("PRODUCE"), "{prompt}");
    assert!(prompt.contains("What the author was asked"), "{prompt}");
    assert!(prompt.contains("What the author says it did"), "{prompt}");
    assert!(prompt.contains("wrote docs/x.md"), "{prompt}");
}

#[test]
fn review_does_not_discard_pending_baselines_of_earlier_writers() {
    let d = build();
    let p = d.path();
    write_baselines(
        p,
        "checks:\n  - { name: arreglo, command: \"test ! -f docs/x.md || test -f arreglado\" }\n",
    );
    let o = orquesta_env(
        p,
        &[
            "new",
            "rp2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        "FAKE_BASELINES_STUBBORN",
    );
    assert_eq!(o.status.code(), Some(3));
    let t = job_dir(p, "rp2");
    let before: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    assert!(
        before["pending_baselines"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "author")),
        "{before}"
    );
    let o = orquesta_env(p, &["review", "rp2"], "FAKE_BASELINES_STUBBORN");
    assert_eq!(o.status.code(), Some(3));
    let after: serde_json::Value = serde_json::from_str(&dag_state_text(&t)).unwrap();
    assert!(
        after["pending_baselines"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "author")),
        "reviewing does not clear the baselines debt: {after}"
    );
}

#[test]
fn opening_a_plan_without_author_session_says_so() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "ab1",
        "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE
    writes: [docs/]
  - name: review
    harness: claude
    model: m
    session: new
    task: REVIEW
    shape: review
    writes: [.orquesta-review/review/]
",
    );
    ok(&orquesta(p, &["approve", "ab1"], false));
    let o = orquesta(p, &["open", "ab1"], false);
    assert_eq!(o.status.code(), Some(64));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("has no author session yet"), "{err}");
}

#[test]
fn resume_the_author_after_an_interruption_still_follows_what_was_decided() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &["new", "q12", "--harness", "claude", "--model", "m", "x"],
        &[("FAKE_QUESTION", "short"), ("FAKE_QUESTION_NO_WAIT", "1")],
    );
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(
        p,
        &["decide", "q12", "Q-1", "--assumption", "yes"],
        false,
    ));
    assert!(decisions_of(p, "q12").contains("continue_pending_unix"));
    ok(&orquesta(p, &["run", "q12"], false));
    // The author resumed with the decision in its prompt: the UI cannot offer "continue" again.
    assert!(!decisions_of(p, "q12").contains("continue_pending_unix"));
}

fn git_in(dir: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.email=a@b", "-c", "user.name=a"])
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// Phase A.3: `new --worktree` creates the worktree (a sibling folder on its branch, a project of its
/// own, in the open workspace) and proposes the job there, with the branch as its module.
#[test]
fn new_with_worktree_creates_it_and_proposes_the_job_there() {
    let d = build();
    let base = d.path().canonicalize().unwrap();
    let main = base.join("app");
    fs::create_dir_all(&main).unwrap();
    git_in(&main, &["init", "-q", "-b", "main"]);
    git_in(&main, &["commit", "-q", "--allow-empty", "-m", "one"]);
    fs::write(
        base.join("workspace.yaml"),
        "name: W\nprojects:\n  - {id: app, name: App, root: ./app}\n",
    )
    .unwrap();
    home();
    orquesta_env::catalog::open(&base).unwrap();
    let example = orquesta_domain::floor::combination_example();
    let args = [
        "new",
        "t",
        "--plan",
        "x",
        "--harness",
        "claude",
        "--model",
        "m",
    ];
    let o = orquesta_vars(
        &main,
        &[&args[..], &["--worktree", "feat/a"]].concat(),
        &[("FAKE_COMBINATION", &example)],
    );
    ok(&o);
    let wt = base.join("app-feat-a");
    assert!(
        String::from_utf8_lossy(&o.stdout)
            .contains(&format!("worktree created at {}", wt.display())),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert_eq!(
        git_in(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feat/a"
    );
    assert_ne!(
        orquesta_env::project::key(&wt),
        orquesta_env::project::key(&main)
    );
    let yaml = job_yaml(&job_dir(&wt, "t"));
    assert!(yaml.contains("module: feat/a"), "{yaml}");
    assert!(
        !job_dir(&main, "t").exists(),
        "the job is not in the main repo"
    );
    let manifest = fs::read_to_string(base.join("workspace.yaml")).unwrap();
    assert!(manifest.contains("./app-feat-a"), "{manifest}");

    // The same branch again: the folder exists, a typed error and no job.
    let o = orquesta_vars(
        &main,
        &["worktree", "add", "feat/a"],
        &[("FAKE_COMBINATION", &example)],
    );
    assert!(failure(&o, 65).contains("already exists"), "{o:?}");
}

/// `new --intent` leaves a plan that orquesta wrote from the template, launches no agent, and
/// carries the option; `fix` in a project that verifies nothing says it started as `build`.
#[test]
fn new_with_an_intent_leaves_a_proposed_plan_and_launches_nothing() {
    let d = build();
    let p = d.path();
    let base = ["--harness", "claude", "--model", "m"];
    let run = |id: &str, extra: &[&str]| {
        let mut args = vec!["new", id];
        args.extend_from_slice(extra);
        args.extend_from_slice(&base);
        args.push("the login drops sessions");
        orquesta(p, &args, false)
    };

    let built = run("i1", &["--intent", "build", "--option", "tdd"]);
    ok(&built);
    let said = String::from_utf8_lossy(&built.stdout);
    assert!(
        said.contains("intent `build`") && said.contains("orquesta approve i1"),
        "{said}"
    );
    let plan = plan_yaml(&job_dir(p, "i1"), "combination.proposed.yaml");
    assert!(
        plan.contains("name: tests") && plan.contains("instrument: true"),
        "{plan}"
    );
    assert!(plan.contains("the login drops sessions"), "{plan}");
    assert!(
        !p.join("llamadas.log").exists(),
        "an intent launches no agent: {:?}",
        fs::read_to_string(p.join("llamadas.log"))
    );

    let fixed = run("i2", &["--intent", "fix"]);
    ok(&fixed);
    let said = String::from_utf8_lossy(&fixed.stdout);
    assert!(
        said.contains("`fix` needs tests") && said.contains("started as `build`"),
        "{said}"
    );
    let plan = plan_yaml(&job_dir(p, "i2"), "combination.proposed.yaml");
    assert!(!plan.contains("instrument: true"), "{plan}");

    // In Spanish too.
    let es = run("i3", &["--intent", "fix", "--lang", "es"]);
    ok(&es);
    assert!(String::from_utf8_lossy(&es.stdout).contains("empezó como `build`"));
}

#[test]
fn an_intent_that_does_not_fit_is_refused_and_leaves_no_job() {
    let d = build();
    let p = d.path();
    let args = |extra: &[&'static str]| {
        let mut a = vec!["new", "bad"];
        a.extend_from_slice(extra);
        a.extend_from_slice(&["--harness", "claude", "--model", "m", "x"]);
        orquesta(p, &a, false)
    };
    // With a plan, writes or context; options with no intent: usage errors.
    for extra in [
        &["--intent", "build", "--plan", "y"][..],
        &["--intent", "build", "--writes", "docs/"][..],
        &["--option", "tdd"][..],
    ] {
        assert_eq!(args(extra).status.code(), Some(2), "{extra:?}");
    }
    // An intent or an option that does not exist.
    let e = failure(&args(&["--intent", "ghost"]), 66);
    assert!(e.contains("ghost"), "{e}");
    let e = failure(&args(&["--intent", "build", "--option", "nope"]), 64);
    assert!(e.contains("nope"), "{e}");
    assert!(!job_dir(p, "bad").exists());
}
