//! The workspace commands that work from outside a project folder.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;

use std::fs;

fn workspace_with_a_job() -> tempfile::TempDir {
    let d = build();
    let p = d.path();
    let project = p.join("pagos");
    fs::create_dir_all(&project).unwrap();
    repo(&project, ".orquesta/\n");
    fs::write(
        p.join("workspace.yaml"),
        "name: W\nprojects:\n  - {id: pagos, name: Pagos, root: pagos}\n",
    )
    .unwrap();
    ok(&orquesta(
        &project,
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
    d
}

#[test]
fn status_reads_the_jobs_of_every_project_from_the_workspace_folder() {
    let d = workspace_with_a_job();
    let p = d.path();
    let o = orquesta(p, &["status", "--workspace", "."], false);
    ok(&o);
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("== Pagos") && text.contains("t1"), "{text}");

    let json = orquesta(p, &["status", "--workspace", ".", "--json"], false);
    ok(&json);
    let rows: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(rows[0]["project"], "pagos", "{rows}");
}

#[test]
fn workspace_init_shows_the_proposal_and_writes_it_only_with_yes() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join("repos/api/.git")).unwrap();
    fs::create_dir_all(p.join("web/.git")).unwrap();
    let shown = orquesta(p, &["workspace", "init", ".", "--name", "ACME"], false);
    ok(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("repos-api") && text.contains("web"), "{text}");
    assert!(!p.join("workspace.yaml").exists());
    ok(&orquesta(p, &["workspace", "init", ".", "--yes"], false));
    assert!(p.join("workspace.yaml").is_file());
    let again = orquesta(p, &["workspace", "init", ".", "--yes"], false);
    assert!(!again.status.success(), "it does not replace a manifest");
}
