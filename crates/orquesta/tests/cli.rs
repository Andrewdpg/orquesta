//! The `orquesta` binary end to end: the two deterministic gates.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

use std::fs;
use std::process::Output;

mod common;

use common::{job_dir, write_job_yaml, write_plan};

// Why: not `common::orquesta`: that one runs in a fake-world project dir with a token; these tests run the bare CLI in the process cwd.
fn orquesta(args: &[&str]) -> Output {
    common::cli().args(args).output().unwrap()
}

fn orquesta_in(dir: &std::path::Path, args: &[&str]) -> Output {
    common::cli().args(args).current_dir(dir).output().unwrap()
}

#[test]
fn a_verdict_is_read_only_once() {
    // A judge that does not write on the next round cannot inherit the previous approval.
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("ver.yaml"), "verdict: approved\n").unwrap();
    assert_eq!(
        orquesta_in(d.path(), &["verdict", "ver.yaml"])
            .status
            .code(),
        Some(0)
    );
    assert!(d.path().join("ver.yaml.leido").exists());
    assert_eq!(
        orquesta_in(d.path(), &["verdict", "ver.yaml"])
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn a_verdict_never_moves_what_is_outside_the_folder_or_behind_a_link() {
    // The gate runs outside the sandbox for an operator agent: it must not rename arbitrary files.
    let (cwd, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let outside = other.path().join("rc");
    fs::write(&outside, "verdict: approved\n").unwrap();
    let out = orquesta_in(cwd.path(), &["verdict", outside.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(outside.exists());
    std::os::unix::fs::symlink(&outside, cwd.path().join("link")).unwrap();
    assert_eq!(
        orquesta_in(cwd.path(), &["verdict", "link"]).status.code(),
        Some(1)
    );
    assert!(outside.exists() && cwd.path().join("link").is_symlink());
}

#[test]
fn valid_form_exits_0_and_invalid_exits_1() {
    let d = tempfile::tempdir().unwrap();
    let plt = d.path().join("plantilla.md");
    let ent = d.path().join("disenio.md");
    fs::write(
        &plt,
        "## Architecture\n<!-- ids: ARQ -->\n## Decisions\n<!-- Explanation -->\n",
    )
    .unwrap();
    let (plt, ent_s) = ("plantilla.md", "disenio.md");

    fs::write(&ent, "## Architecture\nARQ-01: Structured microservices.\n").unwrap();
    let output = orquesta_in(d.path(), &["shape", plt, ent_s]);
    assert_eq!(output.status.code(), Some(1));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("section `## Decisions` is missing"), "{err}");

    fs::write(
        &ent,
        "## Architecture\nARQ-01: Structured microservices.\n\n## Decisions\nRust for performance.\n",
    )
    .unwrap();
    let output = orquesta_in(d.path(), &["shape", plt, ent_s]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("meets the template"));
}

#[test]
fn pending_says_what_it_waits_for_and_exports_json() {
    let d = tempfile::tempdir().unwrap();
    let t = job_dir(d.path(), "t");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: do something\nstage: proposal\nauthor_session: s\n",
    );
    write_plan(&t, "combination.yaml", "steps: []");
    let output = common::cli()
        .args(["pending", "--json"])
        .current_dir(d.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v[0]["job"], "t");
    assert_eq!(v[0]["module"], serde_json::Value::Null);
    assert_eq!(v[0]["action"], "approve_combination");
    assert_eq!(v[0]["command"], "orquesta approve t");
}

#[test]
fn pending_shows_module_in_text_and_json() {
    let d = tempfile::tempdir().unwrap();
    let t = job_dir(d.path(), "t");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: do something\nstage: proposal\nauthor_session: s\nmodule: auth\n",
    );
    write_plan(&t, "combination.yaml", "steps: []");
    let output = common::cli()
        .args(["pending"])
        .current_dir(d.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("t · auth ·"), "{text}");

    let output = common::cli()
        .args(["pending", "--json"])
        .current_dir(d.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v[0]["module"], "auth");
}

#[test]
fn activity_shows_step_in_progress_and_what_it_touched() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    let t = job_dir(&root, "t");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: do something\nstage: ready\nauthor_session: s\n",
    );
    write_plan(
        &t,
        "combination.approved.yaml",
        "steps:\n  - name: write\n    harness: claude\n    model: m\n    session: new\n    task: t\n",
    );
    let file = root.join("docs/x.md");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "x").unwrap();
    let log = serde_json::json!({
        "type": "assistant",
        "message": { "content": [{ "type": "tool_use", "name": "Write", "input": { "file_path": file.to_str().unwrap() } }] }
    })
    .to_string();
    fs::write(t.join("01-write.jsonl"), log).unwrap();
    let output = common::cli()
        .args(["activity", "--json"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v[0]["step"], "write");
    assert_eq!(v[0]["total_steps"], 1);
    assert_eq!(v[0]["agents"][0]["files"][0], "docs/x.md");
}

#[test]
fn workspace_joins_projects_and_exports_the_contract() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    let payments = root.join("pagos");
    fs::create_dir_all(&payments).unwrap();
    let t = job_dir(&payments, "A");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: webhooks\nstage: proposal\nauthor_session: s\n",
    );
    write_plan(&t, "combination.yaml", "steps: []");
    fs::write(
        root.join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: pagos, name: payments API, root: pagos}\n  - {id: portal, name: Portal, root: portal}\nreleases:\n  - name: '4.2'\n    projects: [pagos, portal]\n    gates:\n      - {id: security, name: Security review}\n",
    )
    .unwrap();
    let output = common::cli()
        .args(["workspace", "--json"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["name"], "ACME");
    // E2: `id` is the folder's stable one and `alias` is the manifest's.
    assert_eq!(v["projects"][0]["alias"], "pagos");
    let id = v["projects"][0]["id"].clone();
    assert_ne!(id, "pagos");
    assert_eq!(
        v["projects"][0]["pending"][0]["action"],
        "approve_combination"
    );
    assert_eq!(v["projects"][0]["pending"][0]["project"], id);
    assert!(
        v["projects"][1]["error"]
            .as_str()
            .unwrap()
            .contains("does not exist")
    );
    assert_eq!(v["releases"][0]["summary"]["jobs"], 1);
    assert_eq!(v["releases"][0]["summary"]["pending_gates"], 1);

    // The command accepts the directory from another cwd, and the human text is not JSON.
    let outside = tempfile::tempdir().unwrap();
    let output = common::cli()
        .args(["workspace", "--workspace", root.to_str().unwrap()])
        .current_dir(outside.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("ACME · workspace"), "{text}");
    assert!(text.contains("approve the combination"), "{text}");
}

#[test]
fn workspace_expands_home_at_the_root_of_a_project() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().canonicalize().unwrap();
    let payments = home.join("acme/pagos");
    fs::create_dir_all(&payments).unwrap();
    let ws = home.join("acme");
    fs::write(
        ws.join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: pagos, name: payments API, root: '~/acme/pagos'}\n",
    )
    .unwrap();
    let output = common::cli()
        .args(["workspace", "--json"])
        .current_dir(&ws)
        .env("HOME", &home)
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["projects"][0]["root"], payments.display().to_string());
    assert_eq!(v["projects"][0]["error"], serde_json::Value::Null);
}

#[test]
fn too_many_or_too_few_arguments_exit_with_2() {
    assert_eq!(orquesta(&[]).status.code(), Some(2));
    assert_eq!(orquesta(&["shape", "only-one.md"]).status.code(), Some(2));
    assert_eq!(orquesta(&["unknown-command", "g"]).status.code(), Some(2));
}

#[test]
fn plan_does_not_accept_writes_or_context() {
    for extra in [["--writes", "docs/"], ["--context", "docs/"]] {
        let output = orquesta(&["new", "t", "--plan", "x", extra[0], extra[1]]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains(extra[0]), "{err}");
    }
}

#[test]
fn without_home_global_roles_fail_instead_of_reading_relative_to_cwd() {
    let d = tempfile::tempdir().unwrap();
    let output = common::cli()
        .arg("roles")
        .current_dir(d.path())
        .env_remove("HOME")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(69));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("the HOME variable is not set"), "{error}");
}

#[test]
fn pending_text_does_not_mark_seen_in_alternatives() {
    let d = tempfile::tempdir().unwrap();
    let t = job_dir(d.path(), "t");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: do something\nstage: run\nauthor_session: s\nbaselines:\n  state: not_met\n  reason: {en: the tests fail, es: los tests fallan}\n  unix: 0\n",
    );
    write_plan(&t, "combination.yaml", "steps: []");
    fs::create_dir_all(d.path().join(".orquesta")).unwrap();
    fs::write(
        d.path().join(".orquesta/baselines.yaml"),
        "checks:\n  - { name: x, command: 'true' }\n",
    )
    .unwrap();

    let output = common::cli()
        .args(["pending"])
        .current_dir(d.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("  or         approve the job · orquesta approve t\n"),
        "{text}"
    );
    assert!(!text.contains("approve t --seen"), "{text}");

    let output = common::cli()
        .args(["pending", "--json"])
        .current_dir(d.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let alternative = v[0]["alternatives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["action"] == "approve_job")
        .expect("the JSON keeps the approve alternative");
    assert_eq!(alternative["command"], "orquesta approve t --seen");
}

/// `decide … --level short` without `--block` fails in the binary itself, with a message that has
/// both texts: it shows which language was chosen.
fn level_without_block(lang: Option<&str>, env_lang: Option<&str>) -> String {
    let mut c = common::cli();
    c.env_remove("LANG").env("ORQUESTA_LOCAL", "1");
    if let Some(l) = env_lang {
        c.env("LANG", l);
    }
    if let Some(l) = lang {
        c.args(["--lang", l]);
    }
    let out = c
        .args(["decide", "t1", "Q-1", "--level", "short"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn the_message_language_is_lang_then_the_environment_then_english() {
    let en = "--level only goes with --block";
    assert!(level_without_block(None, None).contains(en));
    assert!(level_without_block(Some("en"), Some("es_CO.UTF-8")).contains(en));
}

#[test]
fn spanish_the_message_language_follows_the_environment_and_lang() {
    let es = "--level solo acompaña a --block";
    assert!(level_without_block(None, Some("es_CO.UTF-8")).contains(es));
    assert!(level_without_block(Some("es"), None).contains(es));
}

#[test]
fn an_unsupported_language_is_a_usage_error() {
    let o = orquesta(&["--lang", "fr", "decide", "t1", "Q-1"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("unsupported language `fr`"));
}

#[test]
fn a_query_speaks_the_language_that_lang_asks_for() {
    let d = tempfile::tempdir().unwrap();
    let run = |lang: &str| {
        let o = common::cli()
            .args(["--lang", lang, "activity"])
            .current_dir(d.path())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    assert_eq!(run("en"), "no step is running");
}

#[test]
fn spanish_a_query_speaks_the_language_that_lang_asks_for() {
    let d = tempfile::tempdir().unwrap();
    let run = |lang: &str| {
        let o = common::cli()
            .args(["--lang", lang, "activity"])
            .current_dir(d.path())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    assert_eq!(run("es"), "no hay ningún paso corriendo");
}

#[test]
fn pending_text_speaks_the_language_that_lang_asks_for() {
    let d = tempfile::tempdir().unwrap();
    let t = job_dir(d.path(), "t");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: do something\nstage: proposal\nauthor_session: s\n",
    );
    write_plan(&t, "combination.yaml", "steps: []");
    let run = |lang: &str| {
        let o = common::cli()
            .args(["--lang", lang, "pending"])
            .current_dir(d.path())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    let en = run("en");
    assert!(en.contains("approve the combination"), "{en}");
    assert!(en.contains("the combination is proposed and waits"), "{en}");
    assert!(en.contains("why"), "{en}");
}

#[test]
fn spanish_pending_text_speaks_the_language_that_lang_asks_for() {
    let d = tempfile::tempdir().unwrap();
    let t = job_dir(d.path(), "t");
    fs::create_dir_all(&t).unwrap();
    write_job_yaml(
        &t,
        "harness: claude\nmodel: m\ntask: do something\nstage: proposal\nauthor_session: s\n",
    );
    write_plan(&t, "combination.yaml", "steps: []");
    let es = String::from_utf8_lossy(
        &common::cli()
            .args(["--lang", "es", "pending"])
            .current_dir(d.path())
            .output()
            .unwrap()
            .stdout,
    )
    .to_string();
    assert!(es.contains("aprobar la combinación"), "{es}");
    assert!(
        es.contains("la combinación está propuesta y espera"),
        "{es}"
    );
    assert!(es.contains("por qué"), "{es}");
}
