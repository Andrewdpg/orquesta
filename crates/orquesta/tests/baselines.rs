//! The environment and the checks in `.orquesta/baselines.yaml` run in the container: here with a fake
//! `docker` that runs whatever comes after the image.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

use orquesta_domain::baselines::Outcome;
use orquesta_engine::baselines::{self, BaselineCheck, Baselines};
use orquesta_env::check::Failure;
use orquesta_env::origin::Origin;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

const FAKE_DOCKER: &str = r#"#!/bin/sh
printf '%s ' "$@" >> "$DOCKER_LOG"; echo >> "$DOCKER_LOG"
[ "$1" = image ] && exit 0
while [ $# -gt 0 ]; do
  case "$1" in orquesta-agents|orquesta-project-*) shift; break ;; esac
  shift
done
exec "$@"
"#;

/// The tests in this binary share the process's `PATH` and `DOCKER_LOG`: they run one at a time, or
/// one would overwrite the other's environment while it runs.
static ENVIRONMENT: Mutex<()> = Mutex::new(());

fn prepare(d: &tempfile::TempDir) {
    let bin = d.path().join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("docker"), FAKE_DOCKER).unwrap();
    fs::set_permissions(bin.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    unsafe {
        std::env::set_var(
            "PATH",
            format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
        );
        std::env::set_var("CLAUDE_CODE_OAUTH_TOKEN", "x");
        std::env::set_var("OPENROUTER_API_KEY", "x");
        std::env::set_var("DOCKER_LOG", d.path().join("docker.log"));
    }
}

fn turn() -> std::sync::MutexGuard<'static, ()> {
    ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn check_result(name: &str, command: &str) -> BaselineCheck {
    BaselineCheck {
        name: name.into(),
        command: command.into(),
        ..Default::default()
    }
}

fn baselines(environment: Vec<BaselineCheck>, checks: Vec<BaselineCheck>) -> Baselines {
    Baselines {
        environment,
        checks,
        guidelines: vec![],
        attempts: 3,
    }
}

#[test]
fn they_pass() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(vec![], vec![check_result("x", "true")]);
    assert_eq!(
        baselines::check(d.path(), d.path(), "01", &b, &Origin::cli()),
        Outcome::Pass
    );
}

#[test]
fn a_red_check_does_not_meet() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(vec![], vec![check_result("x", "echo red; exit 1")]);
    match baselines::check(d.path(), d.path(), "01", &b, &Origin::cli()) {
        Outcome::NotMet { reason, check } => {
            assert!(
                reason.get(orquesta_core::Locale::En).contains("red"),
                "{reason}"
            );
            let check = check.expect("the failed check travels as data");
            assert_eq!(check.name, "x");
            assert_eq!(check.exit, orquesta_domain::baselines::CheckExit::Code(1));
            assert!(check.tail.contains("red"), "{}", check.tail);
        }
        other => panic!("expected NotMet, got {other:?}"),
    }
}

#[test]
fn the_start_measures_every_check_and_its_reds_do_not_judge_the_job() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(
        vec![],
        vec![
            check_result("old", "echo seedbed; exit 1"),
            check_result("ok", "true"),
            check_result("also-old", "exit 1"),
        ],
    );
    // It does not stop at the first red: both red checks are known, the green one is not listed.
    let red = baselines::red_checks(d.path(), d.path(), "01", &b, &Origin::cli()).unwrap();
    let names: Vec<_> = red.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["old", "also-old"]);
    assert!(red[0].tail.contains("seedbed"));
    // What was red at the start is skipped; a new red is still the job's.
    let skip = vec!["old".to_string(), "also-old".to_string()];
    let (outcome, _) = baselines::check_except(d.path(), d.path(), "02", &b, &Origin::cli(), &skip);
    assert_eq!(outcome, Outcome::Pass);
    let (outcome, _) =
        baselines::check_except(d.path(), d.path(), "03", &b, &Origin::cli(), &skip[..1]);
    assert!(matches!(outcome, Outcome::NotMet { check: Some(c), .. } if c.name == "also-old"));
}

#[test]
fn a_start_whose_environment_does_not_come_up_excuses_nothing() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(
        vec![check_result("deps", "exit 1")],
        vec![check_result("x", "exit 1")],
    );
    assert!(baselines::red_checks(d.path(), d.path(), "01", &b, &Origin::cli()).is_none());
}

#[test]
fn a_red_check_brings_the_typed_failure() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(vec![], vec![check_result("x", "echo red; exit 1")]);
    let (outcome, failure) =
        baselines::check_with_failure(d.path(), d.path(), "01", &b, &Origin::cli());
    assert!(matches!(outcome, Outcome::NotMet { .. }));
    assert!(matches!(failure, Some(Failure::NotMet { .. })));
}

#[test]
fn a_red_environment_could_not_and_does_not_run_the_checks() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(
        vec![check_result("java", "exit 1")],
        vec![check_result("x", "touch ran")],
    );
    assert!(matches!(
        baselines::check(d.path(), d.path(), "01", &b, &Origin::cli()),
        Outcome::CouldNot { .. }
    ));
    assert!(!d.path().join("ran").exists());
}

#[test]
fn a_nonexistent_command_could_not_run() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let b = baselines(vec![], vec![check_result("x", "exit 127")]);
    assert!(matches!(
        baselines::check(d.path(), d.path(), "01", &b, &Origin::cli()),
        Outcome::CouldNot { .. }
    ));
}

fn env_with_inputs(command: &str) -> BaselineCheck {
    BaselineCheck {
        inputs: vec!["lock.txt".into()],
        ..check_result("install", command)
    }
}

#[test]
fn an_environment_is_not_repeated_until_its_inputs_change() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let job = d.path().join("job");
    fs::create_dir(&job).unwrap();
    fs::write(d.path().join("lock.txt"), "v1").unwrap();
    let marks = d.path().join("marks");
    let b = baselines(
        vec![env_with_inputs(&format!("echo x >> {}", marks.display()))],
        vec![],
    );
    let run = |label: &str| baselines::check(d.path(), &job, label, &b, &Origin::cli());
    assert_eq!(run("01"), Outcome::Pass);
    assert_eq!(run("02"), Outcome::Pass);
    assert_eq!(
        fs::read_to_string(&marks).unwrap().lines().count(),
        1,
        "same inputs: once"
    );
    fs::write(d.path().join("lock.txt"), "v2").unwrap();
    assert_eq!(run("03"), Outcome::Pass);
    assert_eq!(
        fs::read_to_string(&marks).unwrap().lines().count(),
        2,
        "changed lockfile: again"
    );
}

#[test]
fn an_environment_without_inputs_always_runs_and_a_symlinked_input_never_skips() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    let job = d.path().join("job");
    fs::create_dir(&job).unwrap();
    let marks = d.path().join("marks");
    let cmd = format!("echo x >> {}", marks.display());
    let plain = baselines(vec![check_result("install", &cmd)], vec![]);
    baselines::check(d.path(), &job, "01", &plain, &Origin::cli());
    baselines::check(d.path(), &job, "02", &plain, &Origin::cli());
    assert_eq!(fs::read_to_string(&marks).unwrap().lines().count(), 2);
    fs::write(d.path().join("real.txt"), "v").unwrap();
    std::os::unix::fs::symlink("real.txt", d.path().join("lock.txt")).unwrap();
    let linked = baselines(vec![env_with_inputs(&cmd)], vec![]);
    baselines::check(d.path(), &job, "03", &linked, &Origin::cli());
    baselines::check(d.path(), &job, "04", &linked, &Origin::cli());
    assert_eq!(
        fs::read_to_string(&marks).unwrap().lines().count(),
        4,
        "a link is not trusted"
    );
}

#[test]
fn checks_with_paths_run_only_for_the_modules_the_scope_covers() {
    let scope = |inside: &[&str]| orquesta_domain::scope::Scope {
        inside: inside.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let mut web = check_result("web", "true");
    web.paths = vec!["web/".into()];
    let mut api = check_result("api", "true");
    api.paths = vec!["api".into()];
    let b = baselines(vec![], vec![web, api, check_result("all", "true")]);
    let names = |s: &orquesta_domain::scope::Scope| {
        b.for_scope(s)
            .checks
            .iter()
            .map(|c| c.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&scope(&[])),
        ["web", "api", "all"],
        "no scope limits nothing"
    );
    assert_eq!(
        names(&scope(&["web/src"])),
        ["web", "all"],
        "inside a path of the check"
    );
    assert_eq!(names(&scope(&["api"])), ["api", "all"]);
    assert_eq!(names(&scope(&["docs"])), ["all"]);
}

#[test]
fn inputs_and_paths_must_be_relative_inside_the_project() {
    let d = tempfile::tempdir().unwrap();
    for bad in ["/etc/passwd", "../x", ""] {
        let text = format!("checks:\n  - {{ name: a, command: 'true', paths: ['{bad}'] }}\n");
        let e = baselines::from_text(d.path(), &text).unwrap_err();
        assert!(e.to_string().contains("paths"), "{bad}: {e}");
    }
    let ok = "environment:\n  - { name: i, command: 'true', inputs: [pnpm-lock.yaml] }\n";
    assert!(baselines::from_text(d.path(), ok).is_ok());
}

#[test]
fn a_proposed_dockerfile_is_built_before_accepting_and_its_error_is_shown() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    // The base image exists; a project image does not and its build fails when the Dockerfile says so.
    let docker = d.path().join("bin/docker");
    fs::write(
        &docker,
        "#!/bin/sh\n[ \"$1\" = image ] && { case \"$3\" in orquesta-project-*) exit 1;; *) exit 0;; esac; }\n\
         if [ \"$1\" = build ]; then\n  while [ $# -gt 0 ]; do [ \"$1\" = -f ] && { shift; grep -q BROKEN \"$1\" && { echo 'E: unable to locate package nonsense'; exit 1; }; }; shift; done\n  exit 0\nfi\nexit 0\n",
    )
    .unwrap();
    let root = d.path();
    assert!(orquesta_env::container::try_build(root, "FROM orquesta-agents\nRUN true\n").is_ok());
    let e =
        orquesta_env::container::try_build(root, "FROM orquesta-agents\nRUN BROKEN\n").unwrap_err();
    assert!(
        e.to_string().contains("unable to locate package nonsense"),
        "{e}"
    );
    assert!(
        !root.join(".orquesta/Dockerfile").exists(),
        "nothing was written to the project"
    );
}
