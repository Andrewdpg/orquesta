//! The read-only context of a project: kept by the person, given to every job of it.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests read and write files by hand"
)]
mod common;
use common::*;
use std::fs;

#[test]
fn the_context_of_a_project_reaches_every_job_read_only() {
    let d = build();
    let p = d.path();
    let outside = build();
    let verifier = outside.path().join("verify.py");
    fs::write(&verifier, "").unwrap();
    let verifier = verifier.canonicalize().unwrap().display().to_string();

    // Without a list, nothing changes.
    let o = orquesta(p, &["project", "context"], false);
    ok(&o);
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "");

    let o = orquesta(p, &["project", "context", "--add", &verifier], false);
    ok(&o);
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), verifier);

    // A job started afterwards, with no `--context` of its own, receives it: mounted read-only and named.
    ok(&orquesta(
        p,
        &["new", "t1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(
        run.contains(&format!("-v {verifier}:{verifier}:ro ")),
        "{run}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert!(calls.contains(&verifier), "{calls}");

    // A path inside the project is refused and the list stays.
    let inside = p.canonicalize().unwrap().display().to_string();
    let o = orquesta(p, &["project", "context", "--add", &inside], false);
    assert!(!o.status.success());
    let o = orquesta(p, &["project", "context"], false);
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), verifier);

    // Removing it empties the list.
    let o = orquesta(p, &["project", "context", "--remove", &verifier], false);
    ok(&o);
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "");
}
