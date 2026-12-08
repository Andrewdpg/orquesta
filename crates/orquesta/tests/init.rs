//! `orquesta init claude`: the configuration that lets an agent launch orquesta without being able to
//! bend it.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// Temporary HOME in the child: the credentials path comes from there and not from the real HOME.
fn init(home: &Path, args: &[&str]) -> Output {
    common::cli()
        .arg("init")
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap()
}

fn build() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let project = d.path().join("project");
    fs::create_dir(&project).unwrap();
    // Through a symlink: the configuration has to carry the real path, not the one that was passed.
    std::os::unix::fs::symlink(&project, d.path().join("link")).unwrap();
    (d, project)
}

fn json(o: &Output) -> Value {
    assert_eq!(
        o.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

fn texts(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect()
}

#[test]
fn config_blocks_orquesta_and_exempts_only_what_agent_can_use() {
    let (d, project) = build();
    let link = d.path().join("link");
    let v = json(&init(
        d.path(),
        &["claude", "--project", link.to_str().unwrap()],
    ));
    let real = d.path().canonicalize().unwrap();
    let state = real.join("project/.orquesta");
    let cred = real.join(".config/orquesta");
    let store = common::home().canonicalize().unwrap().join("credentials");
    let bin = Path::new(env!("CARGO_BIN_EXE_orquesta"))
        .canonicalize()
        .unwrap();
    assert_eq!(project.canonicalize().unwrap(), real.join("project"));

    let s = &v["sandbox"];
    assert_eq!(s["enabled"], true);
    assert_eq!(s["failIfUnavailable"], true);
    assert_eq!(s["allowUnsandboxedCommands"], false);
    let deny_write = texts(&s["filesystem"]["denyWrite"]);
    for r in [&state, &cred, &store, &bin] {
        assert!(
            deny_write.contains(&r.to_str().unwrap()),
            "{r:?} is not in {deny_write:?}"
        );
    }
    let deny = texts(&v["permissions"]["deny"]);
    assert!(
        deny.contains(&format!("Edit(/{}/**)", state.display()).as_str()),
        "{deny:?}"
    );
    assert!(
        deny.contains(&format!("Edit(/{}/**)", cred.display()).as_str()),
        "{deny:?}"
    );
    assert!(
        deny.contains(&format!("Edit(/{})", bin.display()).as_str()),
        "{deny:?}"
    );

    let exempt = texts(&s["excludedCommands"]);
    let b = bin.display();
    for sub in [
        "new",
        "run",
        "status",
        "pending",
        "activity",
        "workspace",
        "review",
    ] {
        assert!(
            exempt.contains(&format!("{b} {sub}*").as_str()),
            "missing {sub} in {exempt:?}"
        );
    }
    for sub in ["approve", "reject", "providers", "init", "close", "open"] {
        assert!(
            !exempt.iter().any(|e| e.contains(sub)),
            "{sub} was exempted: {exempt:?}"
        );
    }
    assert!(
        exempt.iter().all(|e| e.starts_with(&format!("{b} "))),
        "{exempt:?}"
    );
}

#[test]
fn without_project_uses_the_current_dir() {
    let (d, project) = build();
    let v = common::cli()
        .args(["init", "claude"])
        .current_dir(&project)
        .env("HOME", d.path())
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    let state = project.canonicalize().unwrap().join(".orquesta");
    assert!(
        texts(&json(&v)["sandbox"]["filesystem"]["denyWrite"]).contains(&state.to_str().unwrap())
    );
}

#[test]
fn does_not_write_inside_project_claude() {
    let (d, project) = build();
    let target = project.join(".claude/settings.json");
    // Also through the symlink: the comparison is made with real paths.
    let via_link = d.path().join("link/.claude/settings.json");
    for dest in [&target, &via_link] {
        let o = init(
            d.path(),
            &[
                "claude",
                "--project",
                project.to_str().unwrap(),
                "--write",
                dest.to_str().unwrap(),
            ],
        );
        assert_eq!(o.status.code(), Some(64));
        let e = String::from_utf8_lossy(&o.stderr);
        assert!(e.contains(".claude") && e.contains("containers"), "{e}");
        assert!(!target.exists());
    }
}

#[test]
fn write_saves_same_as_prints() {
    let (d, project) = build();
    let p = project.to_str().unwrap();
    let printed = init(d.path(), &["claude", "--project", p]);
    let target = d.path().join("claude-orquesta.json");
    let o = init(
        d.path(),
        &[
            "claude",
            "--project",
            p,
            "--write",
            target.to_str().unwrap(),
        ],
    );
    assert_eq!(
        o.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(fs::read(&target).unwrap(), printed.stdout);
    assert!(String::from_utf8_lossy(&printed.stderr).contains("orquesta providers connect claude"));
}
