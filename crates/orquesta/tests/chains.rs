//! Journey templates: several jobs in one go, each with the plan of its intent, linked, launching nothing.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests read and write files by hand"
)]
mod common;
use common::*;
use std::fs;

const TWO: &str = "description: Understand and implement
jobs:
  - {name: understanding, intent: investigate, task: \"Look into {task}\"}
  - {name: implementation, intent: fix}
";

#[test]
fn a_journey_creates_linked_jobs_with_the_plan_of_their_intent_and_launches_nothing() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta/chains")).unwrap();
    fs::write(p.join(".orquesta/chains/two.yaml"), TWO).unwrap();
    let args = |name: &'static str| {
        [
            "chain",
            "two",
            "the payments center",
            "--name",
            name,
            "--module",
            "pay",
            "--harness",
            "claude",
            "--model",
            "m",
        ]
    };

    let o = orquesta(p, &args("centers"), false);
    ok(&o);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains("centers-understanding") && out.contains("centers-implementation"),
        "{out}"
    );
    // `fix` needs tests and this project declares none: it says the job started as `build`.
    assert!(
        out.contains("centers-implementation") && out.contains("started as `build`"),
        "{out}"
    );
    // No agent ran: creating a journey costs nothing.
    let docker = fs::read_to_string(p.join("docker.log")).unwrap_or_default();
    assert!(!docker.lines().any(|l| l.starts_with("run ")), "{docker}");
    // Ordinary jobs: they show in the status, proposed, and the second starts from the first.
    let status = String::from_utf8_lossy(&orquesta(p, &["status"], false).stdout).to_string();
    assert!(
        status.contains("centers-understanding") && status.contains("centers-implementation"),
        "{status}"
    );
    let second =
        fs::read_to_string(job_dir(p, "centers-implementation").join("state.json")).unwrap();
    assert!(second.contains("centers-understanding"), "{second}");
    let plan = plan_yaml(
        &job_dir(p, "centers-understanding"),
        "combination.proposed.yaml",
    );
    assert!(
        plan.contains("Look into the payments center") && plan.contains("map_divergence"),
        "{plan}"
    );

    // The same name again would replace nothing: refused.
    assert!(!orquesta(p, &args("centers"), false).status.success());
}

#[test]
fn a_journey_can_continue_a_job_and_takes_its_name_from_the_task() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta/chains")).unwrap();
    fs::write(p.join(".orquesta/chains/two.yaml"), TWO).unwrap();
    ok(&orquesta(
        p,
        &[
            "chain",
            "two",
            "the payments center",
            "--name",
            "centers",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        false,
    ));
    // A journey can continue a job of the project: its first job starts from it.
    ok(&orquesta(
        p,
        &[
            "chain",
            "two",
            "more",
            "--name",
            "more",
            "--after",
            "centers-implementation",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        false,
    ));
    let first = fs::read_to_string(job_dir(p, "more-understanding").join("state.json")).unwrap();
    assert!(first.contains("centers-implementation"), "{first}");
    // Without `--name`, it comes from the task.
    let o = orquesta(
        p,
        &[
            "chain",
            "two",
            "Add a login",
            "--harness",
            "claude",
            "--model",
            "m",
        ],
        false,
    );
    ok(&o);
    assert!(String::from_utf8_lossy(&o.stdout).contains("add-a-login-understanding"));
}

#[test]
fn a_template_that_does_not_exist_or_is_broken_says_which_file_and_why() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta/chains")).unwrap();
    fs::write(p.join(".orquesta/chains/broken.yaml"), "jobs: []\n").unwrap();
    fs::write(
        p.join(".orquesta/chains/ghost.yaml"),
        "jobs:\n  - {name: a, intent: ghost}\n",
    )
    .unwrap();
    let args = |t: &'static str| ["chain", t, "m", "--harness", "claude", "--model", "x"];
    for (template, said) in [
        ("broken", "broken.yaml"),
        ("ghost", "ghost"),
        ("nope", "nope"),
    ] {
        let o = orquesta(p, &args(template), false);
        assert!(!o.status.success());
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains(said), "{template}: {err}");
    }
}
