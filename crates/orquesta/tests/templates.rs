//! The template catalog from the binary: the global place depends on HOME, so each test runs
//! `orquesta` in a separate process with HOME in a tempdir.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;

use std::fs;
use std::path::Path;
use std::process::Output;

// Why: not `common::orquesta`: that one sets a fake token and PATH; templates need the bare CLI in a plain dir.
fn orquesta(d: &Path, args: &[&str]) -> Output {
    common::cli()
        .args(args)
        .current_dir(d)
        .env("HOME", d)
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn template(dir: &Path, name: &str, phase: &str, confirmed: bool) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join(format!("{name}.yaml")),
        format!("name: {name}\nphase: {phase}\nconfirmed: {confirmed}\n"),
    )
    .unwrap();
}

fn project(d: &Path) -> std::path::PathBuf {
    d.join(".orquesta/templates")
}

fn global(d: &Path) -> std::path::PathBuf {
    d.join(".config/orquesta/templates")
}

#[test]
fn list_puts_project_before_global_and_confirmed_first() {
    let d = tempfile::tempdir().unwrap();
    template(&global(d.path()), "a-global-unconfirmed", "design", false);
    template(&global(d.path()), "b-global-confirmed", "design", true);
    template(&project(d.path()), "c-project-unconfirmed", "design", false);
    template(&project(d.path()), "d-project-confirmed", "design", true);
    template(&project(d.path()), "e-other-phase", "plan", true);
    let o = orquesta(d.path(), &["templates"]);
    assert!(o.status.success(), "{}", text(&o));
    let names: Vec<String> = String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| l.split_whitespace().next().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "d-project-confirmed",
            "e-other-phase",
            "c-project-unconfirmed",
            "b-global-confirmed",
            "a-global-unconfirmed"
        ]
    );
}

#[test]
fn list_shows_name_phase_place_and_state() {
    let d = tempfile::tempdir().unwrap();
    template(&global(d.path()), "system-design", "design", false);
    template(&project(d.path()), "short-plan", "plan", true);
    fs::write(project(d.path()).join("rota.yaml"), "phase: [\n").unwrap();
    let o = orquesta(d.path(), &["templates"]);
    assert!(o.status.success(), "{}", text(&o));
    let output = String::from_utf8_lossy(&o.stdout);
    let rows: Vec<Vec<&str>> = output
        .lines()
        .map(|l| l.split_whitespace().collect())
        .collect();
    assert_eq!(
        rows,
        [
            vec!["short-plan", "plan", "project", "confirmed"],
            vec!["system-design", "design", "global", "unconfirmed"]
        ]
    );
    // A broken file is reported with its path, and does not hide the others.
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("rota.yaml"),
        "{}",
        text(&o)
    );
}

#[test]
fn extract_copies_unconfirmed_and_does_not_overwrite() {
    let d = tempfile::tempdir().unwrap();
    let origin = d.path().join("structure.yaml");
    fs::write(
        &origin,
        "name: other\nphase: design\nconfirmed: true\ntypes:\n  INDEX: { sections: [] }\n",
    )
    .unwrap();
    let o = orquesta(
        d.path(),
        &[
            "templates",
            "extract",
            "structure.yaml",
            "--name",
            "mia",
            "--project",
        ],
    );
    assert!(o.status.success(), "{}", text(&o));
    let copy = fs::read_to_string(project(d.path()).join("mia.yaml")).unwrap();
    assert_eq!(
        copy,
        "name: mia\nphase: design\nconfirmed: false\ntypes:\n  INDEX: { sections: [] }\n"
    );

    let o = orquesta(
        d.path(),
        &[
            "templates",
            "extract",
            "structure.yaml",
            "--name",
            "mia",
            "--project",
        ],
    );
    assert_eq!(o.status.code(), Some(65));
    assert!(text(&o).contains("mia.yaml"), "{}", text(&o));
    assert_eq!(
        fs::read_to_string(project(d.path()).join("mia.yaml")).unwrap(),
        copy
    );

    // Without --project it goes to the global catalog, and without `confirmed` in the origin it is added.
    fs::write(&origin, "phase: design\n").unwrap();
    let o = orquesta(
        d.path(),
        &["templates", "extract", "structure.yaml", "--name", "mia"],
    );
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(
        fs::read_to_string(global(d.path()).join("mia.yaml")).unwrap(),
        "phase: design\nname: mia\nconfirmed: false\n"
    );
}

#[test]
fn extract_accepts_structure_without_phase_and_rejects_name_unusable_as_file() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("e.yaml"), "name: x\n").unwrap();
    let o = orquesta(d.path(), &["templates", "extract", "e.yaml", "--name", "x"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(global(d.path()).join("x.yaml").is_file());
    let o = orquesta(
        d.path(),
        &["templates", "extract", "e.yaml", "--name", "../x"],
    );
    assert_eq!(o.status.code(), Some(64));
    assert!(text(&o).contains("../x"), "{}", text(&o));
}

#[test]
fn confirming_changes_only_the_state() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(global(d.path())).unwrap();
    let rest = "# comment that stays\nname: mia\nphase: design\nconfirmed: false\ntypes:\n  INDEX:\n    sections: []\n";
    fs::write(global(d.path()).join("mia.yaml"), rest).unwrap();
    let o = orquesta(d.path(), &["templates", "confirm", "mia"]);
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(
        fs::read_to_string(global(d.path()).join("mia.yaml")).unwrap(),
        rest.replace("confirmed: false", "confirmed: true")
    );

    let o = orquesta(d.path(), &["templates", "confirm", "mia", "--project"]);
    assert_eq!(o.status.code(), Some(66));
    assert!(
        text(&o).contains(".orquesta/templates/mia.yaml"),
        "{}",
        text(&o)
    );
}

#[test]
fn example_template_is_unconfirmed() {
    let d = tempfile::tempdir().unwrap();
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/templates/system-design.yaml");
    fs::create_dir_all(project(d.path())).unwrap();
    fs::copy(&example, project(d.path()).join("system-design.yaml")).unwrap();
    let o = orquesta(d.path(), &["templates"]);
    assert!(o.status.success(), "{}", text(&o));
    let row: Vec<&str> = std::str::from_utf8(&o.stdout)
        .unwrap()
        .split_whitespace()
        .collect();
    assert_eq!(
        row,
        ["system-design", "design", "project", "unconfirmed"],
        "{}",
        text(&o)
    );
}

#[test]
fn example_template_passes_structure_validation() {
    // The catalog only looks at name and phase; this reads the whole YAML, with its types, prefixes
    // and files, so that a change in the template does not break the author's path unnoticed.
    let text = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/templates/system-design.yaml"),
    )
    .unwrap();
    let clean = orquesta_domain::templates::for_author(&text);
    let diagrams = orquesta_domain::structure::from_template(&text).unwrap();
    let e = orquesta_domain::structure::read(&clean, &diagrams)
        .expect("the example template must be readable");
    assert!(
        e.types.contains_key("PRODUCTION"),
        "the template must include production"
    );
    assert!(
        e.prefixes.contains_key("SUP"),
        "assumptions must have a prefix"
    );
    assert_eq!(
        e.types["PRODUCTION"].defines,
        vec!["SUP".to_string()],
        "production defines assumptions"
    );
    assert!(
        e.structure.iter().any(|x| matches!(x, orquesta_domain::structure::Entry::File { file, .. } if file == "06-production.md")),
        "the template must request 06-production.md"
    );
}
