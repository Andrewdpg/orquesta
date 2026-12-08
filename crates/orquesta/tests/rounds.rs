//! The round limit: a job finishes a few reviews and then waits for a person (phase F).
#![expect(
    clippy::disallowed_methods,
    reason = "the tests read the job state by hand"
)]

mod common;
use common::*;

fn new_job(p: &std::path::Path) {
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
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

#[test]
fn fix_and_review_stop_after_the_allowed_reviews_until_a_person_releases_more() {
    let d = build();
    let p = d.path();
    new_job(p); // the automatic review is the first one
    ok(&orquesta(p, &["review", "t1"], false));
    ok(&orquesta(p, &["review", "t1"], false));

    for command in ["fix", "review", "continue"] {
        let o = orquesta(p, &[command, "t1"], false);
        assert!(!o.status.success(), "{command} should stop");
        let text = stderr(&o);
        assert!(
            text.contains("3 of the 3") || text.contains("3 de las 3"),
            "{command}: {text}"
        );
        assert!(text.contains("orquesta rounds t1 --more"), "{text}");
    }

    let o = orquesta(
        p,
        &["rounds", "t1", "--more", "1", "--note", "one more"],
        false,
    );
    ok(&o);
    ok(&orquesta(p, &["fix", "t1"], false));
}

#[test]
fn a_person_answer_to_a_question_is_not_a_round() {
    let d = build();
    let p = d.path();
    new_job(p);
    ok(&orquesta(p, &["review", "t1"], false));
    ok(&orquesta(p, &["review", "t1"], false));
    // `fix --decision` names a question; without one registered it fails for that reason, not for the limit.
    let o = orquesta(p, &["fix", "t1", "--decision", "Q-1"], false);
    assert!(!stderr(&o).contains("de las 3") && !stderr(&o).contains("of the 3"));
}

#[test]
fn rounds_needs_at_least_one() {
    let d = build();
    let p = d.path();
    new_job(p);
    let o = orquesta(p, &["rounds", "t1", "--more", "0"], false);
    assert!(!o.status.success());
}

#[test]
fn findings_about_what_an_origin_wrote_say_to_reopen_the_origin() {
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
            "PRODUCE docs",
        ],
        false,
    ));
    ok(&orquesta(p, &["approve", "t1"], false));
    let vars = [("FAKE_REVIEW_FILES", "`docs/x.md`")];
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            "t1",
            "keep going",
        ],
        &vars,
    ));
    ok(&orquesta_vars(p, &["review", "t2"], &vars));
    ok(&orquesta_vars(p, &["review", "t2"], &vars));
    let o = orquesta(p, &["fix", "t2"], false);
    assert!(!o.status.success());
    let text = stderr(&o);
    assert!(text.contains("orquesta reopen t1"), "{text}");
    assert!(text.contains("docs/x.md"), "{text}");
}

#[test]
fn approving_with_an_unanswered_review_keeps_its_findings_on_record() {
    let d = build();
    let p = d.path();
    new_job(p); // its review finds "Missing X" and nobody fixes it
    ok(&orquesta(p, &["approve", "t1"], false));
    let state = std::fs::read_to_string(job_dir(p, "t1").join("state.json")).unwrap();
    assert!(
        state.contains("\"observations\"") && state.contains("Missing X"),
        "{state}"
    );
}

#[test]
fn approving_after_a_fix_leaves_nothing_open() {
    let d = build();
    let p = d.path();
    new_job(p);
    ok(&orquesta(p, &["fix", "t1"], false));
    ok(&orquesta(p, &["approve", "t1"], false));
    let state = std::fs::read_to_string(job_dir(p, "t1").join("state.json")).unwrap();
    assert!(!state.contains("\"observations\""), "{state}");
}

const NEEDS: &str = "needs:\n  - {kind: apt, name: graphviz, why: draws the diagrams, check: dot -V}\n  - {kind: baseline, name: kit-builds, why: the kit must regenerate, check: python3 generar.py}";

#[test]
fn a_step_that_asks_for_the_environment_stops_with_a_proposal_to_save() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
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
        &[("FAKE_NEEDS", NEEDS)],
    );
    assert!(!o.status.success());
    let text = stderr(&o);
    assert!(
        text.contains("graphviz") && text.contains("preparation-1"),
        "{text}"
    );
    let proposal = job_dir(p, "preparation-1").join("proposal");
    let dockerfile = std::fs::read_to_string(proposal.join("Dockerfile")).unwrap();
    assert!(
        dockerfile.starts_with("FROM orquesta-agents"),
        "{dockerfile}"
    );
    assert!(
        dockerfile.contains("apt-get install") && dockerfile.contains("graphviz"),
        "{dockerfile}"
    );
    assert!(dockerfile.contains("RUN dot -V"), "{dockerfile}");
    let baselines = std::fs::read_to_string(proposal.join("baselines.yaml")).unwrap();
    assert!(baselines.contains("kit-builds"), "{baselines}");
    let why = std::fs::read_to_string(proposal.join("why.md")).unwrap();
    assert!(why.contains("draws the diagrams"), "{why}");
    // The project's own environment is untouched until a person saves.
    assert!(!p.join(".orquesta/Dockerfile").exists());
}

#[test]
fn a_needs_file_that_is_not_valid_is_given_back_with_its_problems() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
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
        &[(
            "FAKE_NEEDS",
            "needs:\n  - {kind: apt, name: 'x; rm -rf /', why: no}",
        )],
    );
    assert!(!o.status.success());
    assert!(stderr(&o).contains("not a package name"), "{}", stderr(&o));
    assert!(!job_dir(p, "preparation-1").exists());
}

fn open_free_questions(p: &std::path::Path, count: u32, answered: u32) {
    let text: String = (1..=count)
        .map(|n| {
            let mark = if n <= answered { "answered" } else { "open" };
            format!(
                "- id: Q-{n}\n  question: q{n}\n  level: free\n  depends: x\n  step: author\n  mark: {mark}\n  unix: 1\n"
            )
        })
        .collect();
    write_decisions_yaml(&job_dir(p, "t1"), &text);
}

#[test]
fn a_step_that_can_raise_questions_does_not_start_with_too_many_open() {
    let d = build();
    let p = d.path();
    new_job(p);
    open_free_questions(p, 20, 0);
    let o = orquesta(p, &["continue", "t1"], false);
    assert!(!o.status.success());
    let text = stderr(&o);
    assert!(
        text.contains("20 open questions") || text.contains("20 preguntas abiertas"),
        "{text}"
    );
    // Deciding some of them lets the step run again.
    open_free_questions(p, 20, 1);
    ok(&orquesta(p, &["continue", "t1"], false));
}

#[test]
fn two_author_steps_that_change_nothing_stop_the_cycle_until_a_person_releases_it() {
    let d = build();
    let p = d.path();
    repo(p, ".orquesta/\n");
    new_job(p); // the author changes nothing: the fake harness writes no file
    ok(&orquesta(p, &["fix", "t1"], false)); // second author step, also empty

    let o = orquesta(p, &["fix", "t1"], false);
    assert!(!o.status.success(), "a third fix should stop");
    let text = stderr(&o);
    assert!(
        text.contains("changed no file") || text.contains("no cambiaron"),
        "{text}"
    );
    assert!(text.contains("prepare propose t1"), "{text}");

    ok(&orquesta(p, &["rounds", "t1", "--more", "1"], false));
    ok(&orquesta(p, &["fix", "t1"], false));
}

#[test]
fn a_fix_is_refused_at_once_when_every_open_finding_belongs_to_an_origin() {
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
            "PRODUCE docs",
        ],
        false,
    ));
    ok(&orquesta(p, &["approve", "t1"], false));
    let vars = [("FAKE_REVIEW_FILES", "`docs/x.md`")];
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            "t1",
            "keep going",
        ],
        &vars,
    ));
    // One review only (well under the limit): the finding is about the origin's file.
    let o = orquesta(p, &["fix", "t2"], false);
    assert!(!o.status.success(), "the fix should be refused");
    let text = stderr(&o);
    assert!(
        text.contains("orquesta reopen t1") && text.contains("docs/x.md"),
        "{text}"
    );
    // A new review is never stopped by this.
    ok(&orquesta_vars(p, &["review", "t2"], &vars));
}
