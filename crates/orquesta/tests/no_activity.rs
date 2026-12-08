//! An agent that stops writing does not leave the run hanging: the step is cut for inactivity.
//! A provider error in the log fails the step without waiting for that cap, and one that uses more
//! tools than the step's cap is stopped.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;
use orquesta_env::environment::Environment;

use orquesta_engine::cases;
use orquesta_engine::job::{Halt, Stoppage};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// These tests share `PATH`, `HOME` and the process's current directory: they run one at a time.
static ENVIRONMENT: Mutex<()> = Mutex::new(());

fn comb(harness: &str, task: &str) -> String {
    format!(
        "steps:
  - name: author
    harness: {harness}
    model: m
    session: new
    task: {task}
    writes: [.orquesta-author/]
"
    )
}

fn prepare(p: &Path, id: &str, harness: &str, task: &str) {
    repo(p, "");
    propose(p, id, &comb(harness, task));
    ok(&orquesta(p, &["approve", id], false));
}

fn run_with(p: &Path, id: &str, cap: Duration) -> Result<(), Halt> {
    cases::RunJob {
        job: orquesta_engine::JobId::new(id).unwrap(),
        parallel: None,
        max_cost: None,
        reason: None,
    }
    .execute(
        &Environment::cli(p, std::sync::Arc::new(orquesta_core::Owner::for_test())).with_idle(cap),
    )
    .map(|_| ())
}

fn environment(p: &Path, wait: Option<&Path>) {
    unsafe {
        std::env::set_var(
            "PATH",
            format!("{}:{}", bin().display(), std::env::var("PATH").unwrap()),
        );
        std::env::set_var("HOME", p);
        // The engine's threads do not see the test thread's home: in this binary the tests run one at a
        // time (`ENVIRONMENT`), so the test's home can be the process's home.
        std::env::set_var("ORQUESTA_HOME", home());
        std::env::set_var("CLAUDE_CODE_OAUTH_TOKEN", TOKEN);
        std::env::set_current_dir(p).unwrap();
        match wait {
            Some(e) => std::env::set_var("FAKE_WAIT_PAUSE", e),
            None => std::env::remove_var("FAKE_WAIT_PAUSE"),
        }
    }
}

#[test]
fn a_step_without_activity_is_cut_and_resumes() {
    let _turn = ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner());
    let original = std::env::current_dir().unwrap();
    let d = build();
    let p = d.path();
    let wait = p.join("wait");
    fs::create_dir_all(&wait).unwrap();
    prepare(p, "t1", "claude", "WAIT");
    environment(p, Some(&wait));

    let start = Instant::now();
    let r = run_with(p, "t1", Duration::from_secs(2));
    assert!(
        matches!(r, Err(Halt::Stopped(Stoppage::NoActivity { .. }))),
        "{r:?}"
    );
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "the cap cut it but took too long: {:?}",
        start.elapsed()
    );
    let docker = fs::read_to_string(p.join("docker.log")).unwrap_or_default();
    assert!(docker.contains("kill cont-paso"), "{docker}");

    fs::write(wait.join("seguir"), "").unwrap();
    ok(&orquesta_vars(
        p,
        &["resume", "t1"],
        &[("FAKE_WAIT_PAUSE", wait.to_str().unwrap())],
    ));

    std::env::set_current_dir(original).unwrap();
}

#[test]
fn a_provider_error_fails_the_step_with_its_text() {
    let _turn = ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner());
    let original = std::env::current_dir().unwrap();
    let d = build();
    let p = d.path();
    prepare(p, "t2", "opencode", "PROVIDER_ERROR");
    environment(p, None);

    let start = Instant::now();
    let r = run_with(p, "t2", Duration::from_secs(5));
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "the provider error waited for the inactivity cap: {:?}",
        start.elapsed()
    );
    match r {
        Err(Halt::Failure(e)) => match *e {
            orquesta_engine::Error::Job(t) => match *t {
                orquesta_engine::job::Error::ProviderFailed { text, .. } => {
                    assert_eq!(text, "OpenCode Go usage limit reached");
                }
                other => panic!("no fue un fallo del proveedor: {other:?}"),
            },
            other => panic!("no fue un fallo del proveedor: {other:?}"),
        },
        other => panic!("no fue un fallo del proveedor: {other:?}"),
    }
    let docker = fs::read_to_string(p.join("docker.log")).unwrap_or_default();
    assert!(docker.contains("kill cont-paso"), "{docker}");

    std::env::set_current_dir(original).unwrap();
}

#[test]
fn an_agent_that_keeps_writing_is_not_cut_by_duration() {
    let _turn = ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner());
    let original = std::env::current_dir().unwrap();
    let d = build();
    let p = d.path();
    prepare(p, "t3", "claude", "ACTIVE_LONG");
    environment(p, None);

    let start = Instant::now();
    let r = run_with(p, "t3", Duration::from_secs(2));
    assert!(r.is_ok(), "{r:?}");
    assert!(
        start.elapsed() >= Duration::from_secs(3),
        "the step did not last longer than the cap: {:?}",
        start.elapsed()
    );

    std::env::set_current_dir(original).unwrap();
}

#[test]
fn a_step_that_passes_the_tool_cap_stops_and_resumes() {
    let _turn = ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner());
    let original = std::env::current_dir().unwrap();
    let d = build();
    let p = d.path();
    prepare(p, "t9", "claude", "MANY_TOOLS");
    environment(p, None);

    let start = Instant::now();
    let r = cases::RunJob {
        job: orquesta_engine::JobId::new("t9").unwrap(),
        parallel: None,
        max_cost: None,
        reason: None,
    }
    .execute(
        &Environment::cli(p, std::sync::Arc::new(orquesta_core::Owner::for_test()))
            .with_max_tools(3),
    )
    .map(|_| ());
    match &r {
        Err(Halt::Stopped(Stoppage::ToolCap { cap, step, .. })) => {
            assert_eq!(*cap, 3);
            assert_eq!(step, "author");
        }
        other => panic!("{other:?}"),
    }
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    let docker = fs::read_to_string(p.join("docker.log")).unwrap_or_default();
    assert!(docker.contains("kill cont-paso"), "{docker}");

    // With the default cap, the same 5 uses fit and the step finishes.
    ok(&orquesta(p, &["resume", "t9"], false));
    std::env::set_current_dir(original).unwrap();
}
