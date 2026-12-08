use super::*;
use crate::actions::{Action, RecreateService, ReviewRequest, RunRequest};
use orquesta_core::{Discard, Discardable};
use orquesta_engine::JobId;
use orquesta_owner::operation::State;
use orquesta_owner::operation::{Description, Operation, OperationKind};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn id(s: &str) -> JobId {
    JobId::new(s).unwrap()
}

/// The stable id of the test project, registered: the API addresses it by this, not by the alias.
fn pid(d: &Path) -> String {
    orquesta_env::project::ensure(&d.join("pagos")).unwrap()
}

/// A JSON body written with the alias (the name of the `root` folder), with the stable id in its place.
fn with_pid_of(root: &Path, body: &[u8]) -> Vec<u8> {
    let alias = root.file_name().unwrap().to_string_lossy();
    let id = orquesta_env::project::ensure(root).unwrap();
    String::from_utf8_lossy(body)
        .replace(
            &format!(r#""project":"{alias}""#),
            &format!(r#""project":"{id}""#),
        )
        .into_bytes()
}

fn with_pid(d: &Path, body: &[u8]) -> Vec<u8> {
    with_pid_of(&d.join("pagos"), body)
}

/// The id of the test workspace in the catalog, open: the server does not have one of its own.
fn wid(d: &Path) -> String {
    orquesta_env::catalog::open(d).unwrap().id
}

/// A path written with the alias `payments` (and `{wid}`), with the real ids in its place.
fn to(d: &Path, path: &str) -> String {
    path.replacen("{wid}", &wid(d), 1).replacen(
        "/projects/pagos/",
        &format!("/projects/{}/", pid(d)),
        1,
    )
}

const PORT: u16 = 8787;
const TOKEN: &str = "test-token";

/// A server with the `root` workspace open in the catalog.
fn server(root: &Path, read_only: bool) -> Arc<Server> {
    wid(root);
    Arc::new(Server::new(PORT, read_only, TOKEN.into()))
}

fn handle(root: &Path, p: &Request, read_only: bool) -> Answer {
    router::handle(&server(root, read_only), p)
}

fn workspace() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: pagos, name: Payments API, root: pagos}\n",
    )
    .unwrap();
    fs::create_dir_all(d.path().join("pagos")).unwrap();
    d
}

fn with_job() -> tempfile::TempDir {
    let d = workspace();
    let t = orquesta_core::paths::Project::new(d.path().join("pagos"))
        .jobs()
        .join("A");
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: proposal\nauthor_session: s\n",
    );
    orquesta_store::test_support::write_to(
        &t,
        "combination.yaml",
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: write, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/revisar/]}\n",
    );
    fs::write(t.join("review.md"), "## 1. Missing X\n").unwrap();
    d
}

#[test]
fn dirs_and_files_keep_their_shape() {
    let d = workspace();
    fs::write(d.path().join("pagos/a.txt"), "x").unwrap();
    fs::create_dir_all(d.path().join("pagos/sub")).unwrap();
    fs::write(d.path().join("pagos/sub/b.txt"), "y").unwrap();

    let path = d.path().display().to_string();
    let r = handle(
        d.path(),
        &request("GET", &format!("/api/dirs?path={path}")),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let root = d.path().canonicalize().unwrap();
    assert_eq!(
        v,
        json!({
            "path": root.display().to_string(),
            "parent": root.parent().map(|p| p.display().to_string()),
            "dirs": [{
                "name": "pagos",
                "path": root.join("pagos").display().to_string(),
                "git": false,
                "orquesta": false,
            }],
        })
    );

    let r = handle(
        d.path(),
        &request("GET", &format!("/api/projects/{}/files", pid(d.path()))),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"files": ["a.txt", "sub/", "sub/b.txt"], "truncated": false})
    );
}

#[test]
fn models_keep_contract_shape() {
    let d = workspace();
    let r = handle(
        d.path(),
        &with_token(request("GET", "/api/models?harness=nope")),
        false,
    );
    assert_eq!(r.state, 400);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"error": "unknown harness `nope`: claude, opencode or agy", "code": "http.server.unknown_harness", "kind": "invalid"})
    );

    let r = handle(
        d.path(),
        &with_token(request("GET", "/api/models?harness=claude")),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["harness"], "claude");
    assert!(v["models"].is_array(), "{v}");
    assert!(v["source"].is_string(), "{v}");
    assert!(v.get("error").is_some(), "{v}");
    assert_eq!(v.as_object().unwrap().len(), 4, "{v}");
}

#[test]
fn artifact_and_subagent_keep_their_shape() {
    let d = with_job();
    let t = orquesta_core::paths::Project::new(d.path().join("pagos"))
        .jobs()
        .join("A");
    fs::write(
            t.join("01-author.jsonl"),
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Looking.\"}]}}\n{\"type\":\"result\",\"result\":\"done\"}\n",
        )
        .unwrap();

    let r = handle(
        d.path(),
        &request(
            "GET",
            &format!(
                "/api/projects/{}/jobs/A/artifact?path=review.md&area=0",
                pid(d.path())
            ),
        ),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let bytes = fs::metadata(t.join("review.md")).unwrap().len();
    assert_eq!(
        v,
        json!({"path": "review.md", "text": "## 1. Missing X\n", "bytes": bytes})
    );

    let r = handle(
        d.path(),
        &request(
            "GET",
            &format!("/api/projects/{}/jobs/A/subagent/01-author", pid(d.path())),
        ),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({
            "name": "01-author",
            "events": [{"kind": "text", "text": "Looking."}],
            "total": 1,
            "truncated": false,
        })
    );
}

#[test]
fn plan_writes_keep_shape() {
    let d = with_job();
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    ));
    p.body = br#"{"models":{"author":"sonnet"}}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));

    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/module", pid(d.path())),
    ));
    p.body = br#"{"module":"api"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));

    let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: write, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/revisar/]}\n";
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/plan", pid(d.path())),
    ));
    p.body = serde_json::to_vec(&json!({"combination": combo})).unwrap();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));

    let dag = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: write, writes: [docs/], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/revisar/], depends_on: [author]}\n";
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/plans", pid(d.path())),
    ));
    p.body = serde_json::to_vec(&json!({"id": "C", "combination": dag})).unwrap();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true, "job": "C"}));

    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/C/dependencies", pid(d.path())),
    ));
    p.body = br#"{"dependencies":{"audit":["author"]}}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));
}

#[test]
fn workspace_writes_keep_shape() {
    let d = with_job();

    let mut p = with_token(request(
        "POST",
        &format!("/api/workspaces/{}/projects", wid(d.path())),
    ));
    p.body = serde_json::to_vec(&json!({"name": "New"})).unwrap();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["ok"], true);
    assert!(v["id"].is_string(), "{v}");
    assert_eq!(v.as_object().unwrap().len(), 2, "{v}");

    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/preparation", pid(d.path())),
    ));
    p.body = br#"{"dockerfile":"FROM x\n"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));

    let p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/archive", pid(d.path())),
    ));
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));

    let p = with_token(request(
        "POST",
        &format!(
            "/api/workspaces/{}/projects/{}/archive",
            wid(d.path()),
            pid(d.path())
        ),
    ));
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v, json!({"ok": true}));
}

#[test]
fn errors_keep_shape_and_messages() {
    let d = with_job();

    let mut p = with_token(request(
        "POST",
        &format!("/api/workspaces/{}/projects", wid(d.path())),
    ));
    p.body = br#"{}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"error": "the project needs a name", "code": "http.actions.project_needs_name", "kind": "invalid"})
    );

    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    ));
    p.body = br#"{}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"error": "missing models per step", "code": "http.actions.missing_models", "kind": "invalid"})
    );

    let mut p = with_token(request("POST", "/api/operations/does-not-exist/control"));
    p.body = br#"{}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"error": "missing control action", "code": "http.actions.missing_control_action", "kind": "invalid"})
    );
}

#[test]
fn malformed_changes_keep_head_message() {
    let d = with_job();
    for path in [
        "/api/projects/pagos/jobs/A/models",
        "/api/projects/pagos/jobs/A/dependencies",
    ] {
        let mut p = with_token(request("POST", &to(d.path(), path)));
        p.body = b"{not json".to_vec();
        p = in_spanish(p);
        let r = handle(d.path(), &p, false);
        assert_eq!(
            r.state,
            400,
            "{}: {}",
            path,
            String::from_utf8_lossy(&r.body)
        );
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        let error = v["error"].as_str().unwrap();
        assert!(
            error.starts_with("cambios mal formados: "),
            "{path}: {error}"
        );
    }
}

#[test]
fn action_success_keeps_shape_ui_reads() {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: action-success, name: Actions, root: action-success}\n",
    )
    .unwrap();
    fs::create_dir_all(d.path().join("action-success")).unwrap();
    let t = orquesta_core::paths::Project::new(d.path().join("action-success"))
        .jobs()
        .join("A");
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: x\nstage: proposal\nauthor_session: s\n",
    );
    let mut p = with_token(request("POST", "/api/actions"));
    p.body = with_pid_of(
        &d.path().join("action-success"),
        br#"{"action":"pause","project":"action-success","job":"A"}"#,
    );
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 202, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v.as_object().unwrap().len(), 1, "{v}");
    assert!(v["operation"].is_string(), "{v}");
}

#[test]
fn jobs_that_look_like_paths_reach_detail() {
    let d = workspace();
    for id in ["artefactos-x", "archivos"] {
        let t = orquesta_core::paths::Project::new(d.path().join("pagos"))
            .jobs()
            .join(id);
        fs::create_dir_all(&t).unwrap();
        orquesta_store::test_support::write_to(
            &t,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: webhooks\nstage: proposal\nauthor_session: s\n",
        );
    }
    for id in ["artefactos-x", "archivos"] {
        let r = handle(
            d.path(),
            &request("GET", &format!("/api/projects/{}/jobs/{id}", pid(d.path()))),
            false,
        );
        assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["row"]["job"], id, "{v}");
    }
}

#[test]
fn invented_path_gives_404() {
    let d = workspace();
    for (method, path) in [
        ("GET", "/api/projects/pagos/invented"),
        ("GET", "/api/projects/pagos/jobs/A/invented"),
        ("POST", "/api/invented"),
    ] {
        let r = handle(d.path(), &request(method, path), false);
        assert_eq!(
            r.state,
            404,
            "{method} {path}: {}",
            String::from_utf8_lossy(&r.body)
        );
        let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["error"], "not found", "{method} {path}");
    }
}

#[test]
fn the_405_leaves_table() {
    let d = workspace();
    let r = handle(
        d.path(),
        &request("POST", &format!("/api/workspaces/{}", wid(d.path()))),
        false,
    );
    assert_eq!(r.state, 405);
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    assert!(v["error"].as_str().unwrap().contains("GET"), "{v}");

    let r = handle(
        d.path(),
        &request(
            "PUT",
            &format!("/api/projects/{}/preparation", pid(d.path())),
        ),
        false,
    );
    assert_eq!(r.state, 405);
    let text = String::from_utf8_lossy(&r.body);
    assert!(text.contains("GET"), "{text}");
    assert!(text.contains("POST"), "{text}");
}

#[test]
fn foreign_host_is_rejected() {
    let d = workspace();
    let mut p = request("GET", &format!("/api/workspaces/{}", wid(d.path())));
    p.headers.retain(|(k, _)| k != "host");
    p.headers.push(("host".into(), "example.test:8787".into()));
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 403, "{}", String::from_utf8_lossy(&r.body));

    let mut p = request("GET", &format!("/api/workspaces/{}", wid(d.path())));
    p.headers.retain(|(k, _)| k != "host");
    p.headers.push(("host".into(), "localhost:8787".into()));
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
}

#[test]
fn post_without_origin_or_with_null_origin_is_rejected() {
    let d = workspace();
    let mut p = with_token(request(
        "POST",
        &format!("/api/workspaces/{}/projects", wid(d.path())),
    ));
    p.headers.retain(|(k, _)| k != "origin");
    p.body = br#"{"name":"New"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("origin"));

    let mut p = with_token(request(
        "POST",
        &format!("/api/workspaces/{}/projects", wid(d.path())),
    ));
    p.headers.retain(|(k, _)| k != "origin");
    p.headers.push(("origin".into(), "null".into()));
    p.body = br#"{"name":"New"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("origin"));
}

#[test]
fn wrong_token_of_same_length_is_rejected() {
    let d = workspace();
    let valid = TOKEN.as_bytes();
    let mut incorrect = valid.to_vec();
    incorrect[0] = if incorrect[0] == b'0' { b'1' } else { b'0' };
    let incorrect = String::from_utf8(incorrect).unwrap();
    assert_eq!(incorrect.len(), valid.len());
    let mut p = request(
        "POST",
        &format!("/api/workspaces/{}/projects", wid(d.path())),
    );
    p.headers.push(("x-orquesta-action".into(), incorrect));
    p.body = br#"{"name":"New"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("token"));
}

#[test]
fn body_field_with_wrong_type_gives_400() {
    let d = with_job();
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    ));
    p.body = br#"{"models":{"author":1}}"#.to_vec();
    p = in_spanish(p);
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let error = v["error"].as_str().unwrap();
    assert!(error.starts_with("cambios mal formados: "), "{error}");
}

#[test]
fn each_table_row_responds() {
    for row in router::TABLE {
        let d = with_job();
        fs::write(
            orquesta_core::paths::Project::new(d.path().join("pagos"))
                .jobs()
                .join("A/01-author.jsonl"),
            "{\"type\":\"result\",\"result\":\"done\"}\n",
        )
        .unwrap();
        let path = path_of(row.pattern, &wid(d.path()), &pid(d.path()));
        let mut p = request(row.method, &path);
        if row.access != router::Access::FileRead {
            p = with_token(p);
        }
        let r = handle(d.path(), &p, false);
        assert!(
            r.state != 404 && r.state != 405,
            "{} {} -> {}: {}",
            row.method,
            row.pattern,
            r.state,
            String::from_utf8_lossy(&r.body)
        );
    }
}

fn path_of(pattern: &str, wid: &str, pid: &str) -> String {
    if pattern.is_empty() {
        return "/".into();
    }
    let parts: Vec<&str> = pattern
        .split('/')
        .map(|part| match part {
            "{wid}" => wid,
            "{pid}" => pid,
            "{id}" => "A",
            "{name}" => "01-author",
            "*" => "x",
            other => other,
        })
        .collect();
    format!("/{}", parts.join("/"))
}

fn request(method: &str, path: &str) -> Request {
    let mut p = Request {
        method: method.into(),
        target: path.into(),
        headers: vec![("host".into(), format!("127.0.0.1:{PORT}"))],
        body: vec![],
        via_socket: false,
    };
    if method != "GET" {
        p.headers
            .push(("origin".into(), format!("http://127.0.0.1:{PORT}")));
    }
    // The browser already entered with the single-use link (see `session`).
    p.headers.push((
        "cookie".into(),
        format!("{}={}", crate::session::COOKIE, crate::server::TEST_SESSION),
    ));
    p
}

/// The same request asking for answers in Spanish (`Accept-Language: es`).
fn in_spanish(mut p: Request) -> Request {
    p.headers.push(("accept-language".into(), "es".into()));
    p
}

fn with_token(mut p: Request) -> Request {
    let token = TOKEN.to_string();
    p.headers.push(("x-orquesta-action".into(), token));
    p
}

#[test]
fn serves_ui_workspace_and_token_only_by_get() {
    let d = workspace();
    // Without `?w=`, the page shows the catalog's first workspace, which in the tests is shared.
    let home = handle(
        d.path(),
        &request("GET", &format!("/?w={}", wid(d.path()))),
        false,
    );
    assert_eq!(home.state, 200);
    let html = String::from_utf8_lossy(&home.body);
    assert!(html.contains("root"));
    assert!(html.contains("ACME"), "{html}");
    assert!(html.contains("window.__ORQUESTA_BOOT__"), "{html}");
    assert!(html.contains("window.__ORQUESTA_ACTIONS__"), "{html}");

    let api = handle(
        d.path(),
        &request("GET", &format!("/api/workspaces/{}", wid(d.path()))),
        false,
    );
    assert_eq!(api.state, 200);
    let v: Value = serde_json::from_slice(&api.body).unwrap();
    assert_eq!(v["name"], "ACME");
    assert_eq!(v["projects"][0]["id"], pid(d.path()));
    assert_eq!(v["projects"][0]["alias"], "pagos");
    assert!(v["operations"].is_array());

    let post = handle(
        d.path(),
        &request("POST", &format!("/api/workspaces/{}", wid(d.path()))),
        false,
    );
    assert_eq!(post.state, 405);
}

#[test]
fn project_lists_used_modules() {
    let d = workspace();
    for (id, module) in [("A", "auth"), ("B", "auth"), ("C", "pagos")] {
        let t = orquesta_core::paths::Project::new(d.path().join("pagos"))
            .jobs()
            .join(id);
        fs::create_dir_all(&t).unwrap();
        orquesta_store::test_support::write_to(
            &t,
            "job.yaml",
            &format!(
                "harness: claude\nmodel: m\ntask: x\nstage: proposal\nauthor_session: s\nmodule: {module}\n"
            ),
        );
    }
    let r = handle(
        d.path(),
        &request("GET", &format!("/api/workspaces/{}", wid(d.path()))),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v["projects"][0]["modules"],
        serde_json::json!(["auth", "pagos"]),
        "{v}"
    );
}

#[test]
fn action_without_token_is_rejected_before_looking_at_body() {
    let d = workspace();
    let mut p = request("POST", "/api/actions");
    p.body = with_pid(
        d.path(),
        br#"{"project":"pagos","action":"approve","job":"A"}"#,
    );
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("token"));
}

#[test]
fn new_with_plan_and_write_responds_400() {
    let d = workspace();
    let mut p = with_token(request("POST", "/api/actions"));
    p.body = with_pid(
        d.path(),
        br#"{"project":"pagos","action":"new","id":"t","task":"x","plan":true,"writes":["docs/"]}"#,
    );
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400, "{}", String::from_utf8_lossy(&r.body));
    assert!(
        String::from_utf8_lossy(&r.body).contains(
            "with plan, each step declares where it writes and what it reads: remove writes and context"
        ),
        "{}",
        String::from_utf8_lossy(&r.body)
    );
}

#[test]
fn unknown_action_with_token_launches_nothing() {
    let d = workspace();
    let mut p = with_token(request("POST", "/api/actions"));
    p.headers
        .push(("origin".into(), "http://127.0.0.1:8787".into()));
    p.body = with_pid(
        d.path(),
        br#"{"project":"pagos","action":"rm -rf","job":"A"}"#,
    );
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"error": "unknown action `rm -rf`: the UI does not run arbitrary commands", "code": "http.actions.unknown_action", "kind": "invalid"})
    );
}

#[test]
fn broken_manifest_gives_500_with_error() {
    let d = workspace();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects: []\n",
    )
    .unwrap();
    let r = handle(
        d.path(),
        &in_spanish(request(
            "GET",
            &format!("/api/workspaces/{}", wid(d.path())),
        )),
        false,
    );
    assert_eq!(r.state, 500);
    assert!(String::from_utf8_lossy(&r.body).contains("al menos un proyecto"));
}

#[test]
fn archiving_project_uses_single_project_criterion() {
    let d = workspace();
    let p = with_token(request(
        "POST",
        &format!(
            "/api/workspaces/{}/projects/does-not-exist/archive",
            wid(d.path())
        ),
    ));
    let r = handle(d.path(), &p, false);
    assert_eq!(
        r.state,
        404,
        "{}: {}",
        "nonexistent project",
        String::from_utf8_lossy(&r.body)
    );

    fs::write(d.path().join("workspace.yaml"), "projects: [\n").unwrap();
    let p = with_token(request(
        "POST",
        &format!(
            "/api/workspaces/{}/projects/{}/archive",
            wid(d.path()),
            pid(d.path())
        ),
    ));
    let r = handle(d.path(), &p, false);
    assert_eq!(
        r.state,
        500,
        "{}: {}",
        "unreadable manifest",
        String::from_utf8_lossy(&r.body)
    );
}

#[test]
fn trailing_slash_is_normalized() {
    let d = with_job();
    for path in [
        "/api/projects/pagos/jobs/A/",
        "/api/projects/pagos/files/",
        "/api/projects/pagos/preparation/",
    ] {
        let r = handle(d.path(), &request("GET", &to(d.path(), path)), false);
        assert_eq!(r.state, 200, "{path}: {}", String::from_utf8_lossy(&r.body));
    }
    let mut p = with_token(request(
        "POST",
        &format!("/api/workspaces/{}/projects/", wid(d.path())),
    ));
    p.body = br#"{"name":"New"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
}

#[test]
fn empty_segments_give_404() {
    let d = workspace();
    for path in [
        "/api/projects//preparation",
        "/api/projects//files",
        "/api/projects/pagos/jobs//artifact?path=x",
    ] {
        let r = handle(d.path(), &request("GET", path), false);
        assert_eq!(r.state, 404, "{path}: {}", String::from_utf8_lossy(&r.body));
    }
}

#[test]
fn in_read_only_post_is_rejected_and_page_says_so() {
    let d = workspace();
    let mut p = request("POST", "/api/actions");
    let token = TOKEN.to_string();
    p.headers.push(("x-orquesta-action".into(), token));
    p.body = with_pid(
        d.path(),
        br#"{"project":"pagos","action":"approve","job":"A"}"#,
    );
    let r = handle(d.path(), &p, true);
    assert_eq!(r.state, 403);
    assert!(
        String::from_utf8_lossy(&r.body).contains("read-only"),
        "{}",
        String::from_utf8_lossy(&r.body)
    );

    let home = handle(d.path(), &request("GET", "/"), true);
    let html = String::from_utf8_lossy(&home.body);
    assert!(
        html.contains("window.__ORQUESTA_READ_ONLY__=true"),
        "{html}"
    );
}

#[test]
fn detail_exposes_policy_audit_and_provenance() {
    let d = workspace();
    let t = orquesta_core::paths::Project::new(d.path().join("pagos"))
        .jobs()
        .join("A");
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: proposal\nauthor_session: s\n",
    );
    orquesta_store::test_support::write_to(
        &t,
        "combination.yaml",
        "steps:\n  - {name: author, harness: claude, model: opus, session: new, task: write, produces: [salida.md]}\n  - {name: audit, approves: author}\n",
    );
    fs::create_dir_all(d.path().join("pagos/.orquesta")).unwrap();
    fs::write(
        d.path().join("pagos/.orquesta/policy.yaml"),
        "models:\n  allowed: [sonnet]\n  require_confirmation: [opus]\n",
    )
    .unwrap();
    let r = handle(
        d.path(),
        &request("GET", &format!("/api/projects/{}/jobs/A", pid(d.path()))),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["combination_file"], "combination.yaml");
    assert_eq!(v["policy"]["source"], "proyecto");
    assert_eq!(v["audit"]["requires_confirmation"], true);
    assert_eq!(v["audit"]["outside_policy"], true);
    assert_eq!(v["proposer"]["file"], "combination.yaml");
    assert!(v["proposer"]["runs"].is_array());
}

#[test]
fn the_model_policy_is_saved_read_back_and_a_bad_role_is_refused() {
    let d = workspace();
    let url = format!("/api/projects/{}/policy", pid(d.path()));
    let file = d.path().join("pagos/.orquesta/policy.yaml");
    let post = |body: Value| {
        let mut p = with_token(request("POST", &url));
        p.body = serde_json::to_vec(&body).unwrap();
        handle(d.path(), &p, false)
    };
    let ok = post(
        json!({"by_default": "sonnet", "allowed": ["sonnet"], "by_role": {"review": {"harness": null, "model": "fuerte"}}}),
    );
    assert_eq!(ok.state, 200, "{}", String::from_utf8_lossy(&ok.body));
    let r = handle(d.path(), &request("GET", &url), false);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["allowed"], json!(["sonnet"]));
    assert_eq!(v["by_role"]["review"], "fuerte");
    let before = fs::read_to_string(&file).unwrap();
    let bad = post(json!({"by_role": {"author": {"harness": null, "model": "x"}}}));
    assert_eq!(bad.state, 400, "{}", String::from_utf8_lossy(&bad.body));
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn get_preparation_returns_three_pieces() {
    let d = workspace();
    fs::create_dir_all(d.path().join("pagos/.orquesta")).unwrap();
    fs::create_dir_all(d.path().join("pagos/.orquesta")).unwrap();
    fs::write(
        d.path().join("pagos/.orquesta/baselines.yaml"),
        "checks:\n  - { name: x, command: 'true' }\n",
    )
    .unwrap();
    let r = handle(
        d.path(),
        &request(
            "GET",
            &format!("/api/projects/{}/preparation", pid(d.path())),
        ),
        false,
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["baselines"]["value"]["checks"][0]["name"], "x");
    assert!(v["services"]["value"].is_null());
    assert!(v["dockerfile"].is_null());
}

#[test]
fn post_preparation_without_token_is_rejected() {
    let d = workspace();
    let mut p = request(
        "POST",
        &format!("/api/projects/{}/preparation", pid(d.path())),
    );
    p.body = br#"{"dockerfile":"FROM x\n"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("token"));
    assert!(!d.path().join("pagos/.orquesta/Dockerfile").exists());
}

#[test]
fn post_invalid_preparation_returns_error() {
    let d = workspace();
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/preparation", pid(d.path())),
    ));
    p.body = br#"{"dockerfile":"FROM x\n","baselines":{"guidelines":["NO.md"]}}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400, "{}", String::from_utf8_lossy(&r.body));
    assert!(String::from_utf8_lossy(&r.body).contains("NO.md"));
    assert!(!d.path().join("pagos/.orquesta/Dockerfile").exists());
    assert!(!d.path().join("pagos/.orquesta/baselines.yaml").exists());
}

#[test]
fn editing_models_requires_token_and_does_not_write_read_only() {
    let d = workspace();
    let body = br#"{"models":{"author":"sonnet"}}"#;
    let mut p = request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    );
    p.body = body.to_vec();
    assert_eq!(handle(d.path(), &p, false).state, 403);
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    ));
    p.body = body.to_vec();
    assert_eq!(handle(d.path(), &p, true).state, 403);
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    ));
    p.body = br#"{"models":{"does-not-exist":"sonnet"}}"#.to_vec();
    assert_eq!(
        handle(d.path(), &p, false).state,
        404,
        "the job has no plan to edit"
    );
}

#[test]
fn editing_the_map_requires_token_a_map_and_a_job_that_waits_for_one() {
    let d = workspace();
    let url = format!("/api/projects/{}/jobs/A/map", pid(d.path()));
    let body = br#"{"expected":"","map":{"areas":[{"name":"pricing","decision":"research","why":"","questions":["how much?"]}]}}"#;
    let mut p = request("POST", &url);
    p.body = body.to_vec();
    assert_eq!(handle(d.path(), &p, false).state, 403, "no token");
    let mut p = with_token(request("POST", &url));
    p.body = body.to_vec();
    assert_eq!(handle(d.path(), &p, true).state, 403, "read-only");
    let mut p = with_token(request("POST", &url));
    p.body = br#"{"expected":""}"#.to_vec();
    assert_eq!(handle(d.path(), &p, false).state, 400, "no map");
    let mut p = with_token(request("POST", &url));
    p.body = br#"{"map":{"areas":[]}}"#.to_vec();
    assert_eq!(
        handle(d.path(), &p, false).state,
        400,
        "no fingerprint of the map seen"
    );
    let mut p = with_token(request("POST", &url));
    p.body = body.to_vec();
    assert_eq!(
        handle(d.path(), &p, false).state,
        404,
        "the job does not exist"
    );
}

#[test]
fn editing_models_changes_only_proposal() {
    let d = workspace();
    let t = orquesta_core::paths::Project::new(d.path().join("pagos"))
        .jobs()
        .join("A");
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: proposal\nauthor_session: s\n",
    );
    orquesta_store::test_support::write_to(
        &t,
        "combination.yaml",
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: write, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/revisar/]}\n",
    );
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/jobs/A/models", pid(d.path())),
    ));
    p.body = br#"{"models":{"author":"sonnet"}}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(t.join("state.json")).unwrap()).unwrap();
    let text = state["plans"]["draft"].as_str().unwrap();
    assert!(text.contains("model: sonnet"), "{text}");
    assert!(state["plans"].get("approved").is_none());
}

#[test]
fn control_requires_token_origin_and_does_not_write_read_only() {
    let d = workspace();
    let body = br#"{"action":"pause"}"#;
    let mut without_token = request("POST", "/api/operations/1/control");
    without_token.body = body.to_vec();
    let r = handle(d.path(), &without_token, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("token"));

    let mut read = with_token(request("POST", "/api/operations/1/control"));
    read.body = body.to_vec();
    let r = handle(d.path(), &read, true);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("read-only"));

    let mut origin = with_token(request("POST", "/api/operations/1/control"));
    origin.headers.retain(|(k, _)| k != "origin");
    origin
        .headers
        .push(("origin".into(), "https://example.test".into()));
    origin.body = body.to_vec();
    let r = handle(d.path(), &origin, false);
    assert_eq!(r.state, 403);
    assert!(String::from_utf8_lossy(&r.body).contains("origin"));
}

#[test]
fn control_of_missing_or_malformed_operation_does_not_touch_engine() {
    let d = workspace();
    let mut p = in_spanish(with_token(request(
        "POST",
        "/api/operations/does-not-exist/control",
    )));
    p.body = br#"{"action":"pause"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    assert!(
        String::from_utf8_lossy(&r.body).contains("no existe"),
        "{}",
        String::from_utf8_lossy(&r.body)
    );

    let mut p = in_spanish(with_token(request(
        "POST",
        "/api/operations/does-not-exist/control",
    )));
    p.body = b"not json".to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    assert!(String::from_utf8_lossy(&r.body).contains("mal formado"));

    let mut p = in_spanish(with_token(request(
        "POST",
        "/api/operations/does-not-exist/control",
    )));
    p.body = br#"{"action":"volar"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    assert!(
        String::from_utf8_lossy(&r.body).contains("no existe")
            || String::from_utf8_lossy(&r.body).contains("desconocido")
    );
}

#[test]
fn unknown_control_keeps_exact_message() {
    let d = with_job();
    let s = server(d.path(), false);
    let mut o = test_operation(d.path().join("pagos"));
    o.id = "op-control-unknown".into();
    o.state = State::running(false, false, None);
    s.ops.take().insert(o.id.clone(), o);

    let mut p = with_token(request(
        "POST",
        "/api/operations/op-control-unknown/control",
    ));
    p.body = br#"{"action":"volar"}"#.to_vec();
    let r = router::handle(&s, &p);
    assert_eq!(r.state, 400);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        v,
        json!({"error": "unknown control `volar`", "code": "http.operations.unknown_control", "kind": "invalid"})
    );
}

#[test]
fn malformed_control_keeps_head_messages() {
    let d = with_job();
    let s = server(d.path(), false);
    let mut o = test_operation(d.path().join("pagos"));
    o.id = "op-control-malformed".into();
    o.state = State::running(false, false, None);
    s.ops.take().insert(o.id.clone(), o);

    for (body, expected) in [
        (
            br#"{"action":123}"#.as_slice(),
            "control mal formado: invalid type: integer `123`, expected a string at line 1 column 13",
        ),
        (
            br#"{"action":"volar","reason":123}"#.as_slice(),
            "control mal formado: invalid type: integer `123`, expected a string at line 1 column 30",
        ),
        (b"[]".as_slice(), "falta la acción de control"),
    ] {
        let mut p = with_token(request(
            "POST",
            "/api/operations/op-control-malformed/control",
        ));
        p.body = body.to_vec();
        p = in_spanish(p);
        let r = router::handle(&s, &p);
        assert_eq!(r.state, 400);
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["error"], expected);
        assert_eq!(v["kind"], "invalid");
    }
}

#[test]
fn control_success_keeps_shape_ui_reads() {
    // The shape that `actions::apply_control` builds to pause, stop or resume.
    let from_engine = json!({"operation": "op-1", "state": "pausing"});
    let created: view::ControlCreated = serde_json::from_value(from_engine).unwrap();
    let v = serde_json::to_value(&created).unwrap();
    assert_eq!(v, json!({"operation": "op-1", "state": "pausing"}));
    // `postControl` reads `operation`; `state` travels with the same type in all three cases.
    assert!(v["operation"].is_string(), "{v}");
    assert!(v["state"].is_string(), "{v}");
}

#[test]
fn reads_headers_and_body_even_if_arriving_in_two_parts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let thread = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        super::server::read_request(&mut s).unwrap()
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client
        .write_all(
            b"POST /api/actions HTTP/1.1\r\nContent-Length: 7\r\nX-Orquesta-Action: abc\r\n\r\n",
        )
        .unwrap();
    client.write_all(b"{\"a\":1}").unwrap();
    let p = thread.join().unwrap();
    assert_eq!(p.method, "POST");
    assert_eq!(p.target, "/api/actions");
    assert_eq!(p.header("x-orquesta-action"), Some("abc"));
    assert_eq!(p.body, b"{\"a\":1}");
}
fn request_http(port: u16, p: &Request) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut req = format!("{} {} HTTP/1.1\r\n", p.method, p.target);
    for (k, v) in &p.headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!("Content-Length: {}\r\n\r\n", p.body.len()));
    s.write_all(req.as_bytes()).unwrap();
    s.write_all(&p.body).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    resp
}

fn body_json(resp: &str) -> Value {
    let body = resp.split_once("\r\n\r\n").map(|(_, c)| c).unwrap_or("");
    serde_json::from_str(body).unwrap()
}

fn test_operation(root: PathBuf) -> Operation {
    let project = orquesta_env::project::key(&root);
    Operation {
        id: "op-only-in-a".into(),
        root,
        project: project.clone(),
        project_name: "Payments".into(),
        kind: OperationKind::Action(Description::from(&Action::RecreateService(
            RecreateService {
                project,
                job: None,
                service: Some("x".into()),
            },
        ))),
        job: None,
        state: State::running(false, false, None),
        message: orquesta_core::Text::same("in progress"),
        error: None,
        detail: Default::default(),
        start: 0,
    }
}

#[test]
fn direct_edit_uses_context_of_its_own_operation() {
    let d = workspace();
    let s = server(d.path(), false);
    // A finished operation of the same project and a live one from another do not occupy `payments`.
    {
        let mut ops = s.ops.take();
        let mut done = test_operation(d.path().join("pagos"));
        done.id = "op-done".into();
        done.state = State::done(0);
        ops.insert(done.id.clone(), done);
        let mut other = test_operation(d.path().join("pagos"));
        other.id = "op-of-other".into();
        other.project = "other".into();
        ops.insert(other.id.clone(), other);
    }
    let (origin, operation) = actions::with_free_project(
        &s,
        &pid(d.path()),
        None,
        crate::error::operations::Error::ProjectBusySimple.into(),
        |ctx| {
            Ok::<_, Answer>((
                ctx.environment(".").origin.name().to_string(),
                ctx.environment(".").origin.operation().map(str::to_string),
            ))
        },
    )
    .map_err(|r| r.state)
    .unwrap();
    assert_eq!(origin, "ui");
    assert!(operation.is_some());
    assert!(
        !s.ops
            .take()
            .values()
            .any(|o| { o.project == pid(d.path()) && o.state.in_progress() }),
        "the synchronous operation is removed when it finishes"
    );
}

#[test]
fn two_mutations_on_same_project_let_only_one_pass() {
    let d = workspace();
    let s = server(d.path(), false);
    let (started, waiting) = std::sync::mpsc::channel();
    let (release, free) = std::sync::mpsc::channel();
    let first = {
        let s = Arc::clone(&s);
        let pid_p = pid(d.path());
        std::thread::spawn(move || {
            actions::with_free_project(
                &s,
                &pid_p,
                None,
                crate::error::operations::Error::ProjectBusySimple.into(),
                |_| {
                    started.send(()).unwrap();
                    free.recv().unwrap();
                    Ok::<_, Answer>(())
                },
            )
        })
    };
    waiting.recv().unwrap();
    let second = {
        let s = Arc::clone(&s);
        let pid_p = pid(d.path());
        std::thread::spawn(move || {
            actions::with_free_project(
                &s,
                &pid_p,
                None,
                crate::error::operations::Error::ProjectBusySimple.into(),
                |_| -> Result<(), Answer> {
                    panic!("the second mutation must not run");
                },
            )
            .unwrap_err()
            .state
        })
    };
    assert_eq!(second.join().unwrap(), 409);
    release.send(()).unwrap();
    assert!(first.join().unwrap().is_ok());
}

#[test]
fn saving_preparation_still_allowed_with_project_in_progress() {
    let d = workspace();
    let s = server(d.path(), false);
    s.ops
        .take()
        .insert("op-running".into(), test_operation(d.path().join("pagos")));
    let mut p = with_token(request(
        "POST",
        &format!("/api/projects/{}/preparation", pid(d.path())),
    ));
    p.body = br#"{"dockerfile":"FROM x\n"}"#.to_vec();
    let r = router::handle(&s, &p);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let dockerfile = d.path().join("pagos/.orquesta/Dockerfile");
    assert_eq!(fs::read_to_string(dockerfile).unwrap(), "FROM x\n");
}

#[test]
fn with_taken_project_409_wins_over_malformed_body() {
    let d = with_job();
    let s = server(d.path(), false);
    s.ops
        .take()
        .insert("op-running".into(), test_operation(d.path().join("pagos")));
    for path in [
        "/api/projects/pagos/jobs/A/plan",
        "/api/projects/pagos/jobs/A/module",
    ] {
        let mut p = in_spanish(with_token(request("POST", &to(d.path(), path))));
        p.body = b"not json".to_vec();
        let r = router::handle(&s, &p);
        assert_eq!(r.state, 409, "{path}: {}", String::from_utf8_lossy(&r.body));
        assert!(
            String::from_utf8_lossy(&r.body).contains("acción en curso"),
            "{}",
            String::from_utf8_lossy(&r.body)
        );
    }
}

#[test]
fn project_mutations_respond_409_if_live_operation() {
    let d = with_job();
    let s = server(d.path(), false);
    s.ops
        .take()
        .insert("op-running".into(), test_operation(d.path().join("pagos")));
    let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: write, writes: [docs/]}\n";
    let cases: Vec<(&str, Option<String>)> = vec![
        (
            "/api/projects/pagos/jobs/A/models",
            Some(r#"{"models":{"author":"sonnet"}}"#.into()),
        ),
        (
            "/api/projects/pagos/jobs/A/dependencies",
            Some(r#"{"dependencies":{}}"#.into()),
        ),
        (
            "/api/projects/pagos/jobs/A/plan",
            Some(serde_json::to_string(&json!({"combination": combo})).unwrap()),
        ),
        (
            "/api/projects/pagos/jobs/A/module",
            Some(r#"{"module":"api"}"#.into()),
        ),
        ("/api/projects/pagos/jobs/A/archive", None),
        ("/api/workspaces/{wid}/projects/pagos/archive", None),
        (
            "/api/projects/pagos/plans",
            Some(serde_json::to_string(&json!({"id": "C", "combination": combo})).unwrap()),
        ),
    ];
    for (path, body) in cases {
        let mut p = with_token(request("POST", &to(d.path(), path)));
        if let Some(c) = body {
            p.body = c.into_bytes();
        }
        let r = router::handle(&s, &p);
        assert_eq!(r.state, 409, "{path}: {}", String::from_utf8_lossy(&r.body));
    }
}

#[test]
fn not_allowed_control_responds_409_by_http() {
    let d = with_job();
    let s = server(d.path(), false);
    let mut o = test_operation(d.path().join("pagos"));
    o.id = "op-audit".into();
    o.kind = OperationKind::Action(Description::from(&Action::Review(ReviewRequest {
        project: pid(d.path()),
        job: Some("A".into()),
        harness: None,
        model: None,
        focus: None,
        seen: false,
        max_cost: None,
    })));
    o.job = Some(id("A"));
    o.state = State::stopped(None, 0, false, false);
    s.ops.take().insert(o.id.clone(), o);
    let mut p = in_spanish(with_token(request(
        "POST",
        "/api/operations/op-audit/control",
    )));
    p.body = br#"{"action":"resume"}"#.to_vec();
    let r = router::handle(&s, &p);
    assert_eq!(r.state, 409, "{}", String::from_utf8_lossy(&r.body));
    assert!(
        String::from_utf8_lossy(&r.body).contains("no se puede reanudar"),
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(s.ops.take().len(), 1, "no other operation was launched");
}

#[test]
fn control_without_job_responds_400_like_head() {
    let d = with_job();
    let s = server(d.path(), false);
    let mut pause = test_operation(d.path().join("pagos"));
    pause.id = "op-no-job-pause".into();
    pause.job = None;
    pause.state = State::running(false, false, None);
    let mut resume = pause.clone();
    resume.id = "op-no-job-resume".into();
    resume.state = State::stopped(None, 0, false, false);
    {
        let mut ops = s.ops.take();
        ops.insert(pause.id.clone(), pause);
        ops.insert(resume.id.clone(), resume);
    }

    for (id, action, text) in [
        ("op-no-job-pause", "pause", "no tiene una tarea que pausar"),
        (
            "op-no-job-resume",
            "resume",
            "no tiene una tarea para reanudar",
        ),
    ] {
        let mut p = in_spanish(with_token(request(
            "POST",
            &format!("/api/operations/{id}/control"),
        )));
        p.body = format!(r#"{{"action":"{action}"}}"#).into_bytes();
        let r = router::handle(&s, &p);
        let body = String::from_utf8_lossy(&r.body);
        assert_eq!(r.state, 400, "{id}: {body}");
        assert!(body.contains(text), "{id}: {body}");
    }
}

#[test]
fn resume_with_leased_project_responds_409() {
    let d = with_job();
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(d.path().join("pagos"))
            .jobs()
            .join("A"),
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: paused\nauthor_session: s\n",
    );
    let s = server(d.path(), false);
    let mut paused = test_operation(d.path().join("pagos"));
    paused.id = "op-paused".into();
    paused.kind = OperationKind::Action(Description::from(&Action::RunJob(RunRequest {
        project: pid(d.path()),
        job: Some("A".into()),
        parallel: None,
        seen: false,
        reason: None,
        max_cost: None,
    })));
    paused.job = Some(id("A"));
    paused.state = State::stopped(None, 0, false, false);
    let mut running = test_operation(d.path().join("pagos"));
    running.id = "op-running".into();
    running.state = State::running(false, false, None);
    {
        let mut ops = s.ops.take();
        ops.insert(paused.id.clone(), paused);
        ops.insert(running.id.clone(), running);
    }

    let mut p = in_spanish(with_token(request(
        "POST",
        "/api/operations/op-paused/control",
    )));
    p.body = br#"{"action":"resume"}"#.to_vec();
    let r = router::handle(&s, &p);
    let body = String::from_utf8_lossy(&r.body);
    assert_eq!(r.state, 409, "{body}");
    assert!(body.contains("ya tiene una acción en curso"), "{body}");
    assert_eq!(s.ops.take().len(), 2, "no other operation was launched");
}

#[test]
fn mutation_via_endpoint_competes_with_live_operation() {
    let d = workspace();
    let s = server(d.path(), false);
    let (started, waiting) = std::sync::mpsc::channel();
    let (release, free) = std::sync::mpsc::channel();
    let first = {
        let s = Arc::clone(&s);
        let pid_p = pid(d.path());
        std::thread::spawn(move || {
            actions::with_free_project(
                &s,
                &pid_p,
                None,
                crate::error::operations::Error::ProjectBusySimple.into(),
                |_| {
                    started.send(()).unwrap();
                    free.recv().unwrap();
                    Ok::<_, Answer>(())
                },
            )
        })
    };
    waiting.recv().unwrap();
    let second = {
        let s = Arc::clone(&s);
        std::thread::spawn(move || {
            let p = with_token(request(
                "POST",
                &format!(
                    "/api/workspaces/{}/projects/{}/archive",
                    wid(d.path()),
                    pid(d.path())
                ),
            ));
            router::handle(&s, &p).state
        })
    };
    assert_eq!(second.join().unwrap(), 409);
    release.send(()).unwrap();
    assert!(first.join().unwrap().is_ok());
}

#[test]
fn with_free_project_drops_operation_on_failure_or_panic() {
    let d = workspace();
    let s = server(d.path(), false);
    let r = actions::with_free_project(
        &s,
        &pid(d.path()),
        None,
        crate::error::operations::Error::ProjectBusySimple.into(),
        |_| {
            Err::<(), _>(Answer::json_status(
                400,
                orquesta_presentation::view::Error::new("mutation failed"),
            ))
        },
    );
    assert_eq!(r.unwrap_err().state, 400);
    assert!(
        !s.ops
            .take()
            .values()
            .any(|o| o.project == pid(d.path()) && o.state.in_progress()),
        "a failed mutation does not leave the operation alive"
    );

    let panic_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        actions::with_free_project(
            &s,
            &pid(d.path()),
            None,
            crate::error::operations::Error::ProjectBusySimple.into(),
            |_| -> Result<(), Answer> { panic!("mutation failed") },
        )
        .ignore(Discard::Accessory);
    }));
    assert!(panic_result.is_err());
    assert!(
        !s.ops
            .take()
            .values()
            .any(|o| o.project == pid(d.path()) && o.state.in_progress()),
        "a panic does not leave the operation alive either"
    );
}

#[test]
fn two_servers_do_not_share_operations_or_token() {
    let d = workspace();
    let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
    let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
    let port_a = listener_a.local_addr().unwrap().port();
    let port_b = listener_b.local_addr().unwrap().port();
    assert_ne!(port_a, port_b);

    let token_a = orquesta_env::token::generate_token().unwrap();
    let token_b = orquesta_env::token::generate_token().unwrap();
    assert_ne!(token_a, token_b, "each start generates its token");

    let a = Arc::new(Server::new(port_a, false, token_a.clone()));
    let b = Arc::new(Server::new(port_b, false, token_b.clone()));
    a.ops.take().insert(
        "op-only-in-a".into(),
        test_operation(d.path().join("pagos")),
    );

    let thread_a = {
        let a = Arc::clone(&a);
        std::thread::spawn(move || server::listen(a, listener_a))
    };
    let thread_b = {
        let b = Arc::clone(&b);
        std::thread::spawn(move || server::listen(b, listener_b))
    };
    // The listeners are already open; we only wait for their threads to accept and respond.
    let mut ws_a = String::new();
    for _ in 0..100 {
        let mut p = request("GET", &format!("/api/workspaces/{}", wid(d.path())));
        p.headers[0].1 = format!("127.0.0.1:{port_a}");
        ws_a = request_http(port_a, &p);
        if ws_a.starts_with("HTTP/1.1 200") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut p = request("GET", &format!("/api/workspaces/{}", wid(d.path())));
    p.headers[0].1 = format!("127.0.0.1:{port_b}");
    let ws_b = request_http(port_b, &p);

    let a_ops = body_json(&ws_a)["operations"].as_array().unwrap().len();
    let b_ops = body_json(&ws_b)["operations"].as_array().unwrap().len();
    assert_eq!(a_ops, 1, "A has its own operation: {ws_a}");
    assert_eq!(b_ops, 0, "B does not see A's operation: {ws_b}");

    // A body that is valid JSON but has no name passes authentication and fails with 400: it serves as
    // a positive control without writing to the workspace. With the other token, the same request gets 403.
    let with_token = |port: u16, token: &str| {
        let mut p = request(
            "POST",
            &format!("/api/workspaces/{}/projects", wid(d.path())),
        );
        p.headers[0].1 = format!("127.0.0.1:{port}");
        p.headers[1].1 = format!("http://127.0.0.1:{port}");
        p.headers.push(("x-orquesta-action".into(), token.into()));
        p.body = br#"{}"#.to_vec();
        request_http(port, &p)
    };
    assert!(with_token(port_a, &token_a).starts_with("HTTP/1.1 400"));
    assert!(with_token(port_b, &token_b).starts_with("HTTP/1.1 400"));

    // A's token is not valid in B, and B's is not valid in A.
    assert!(with_token(port_b, &token_a).starts_with("HTTP/1.1 403"));
    assert!(with_token(port_a, &token_b).starts_with("HTTP/1.1 403"));

    drop(thread_a);
    drop(thread_b);
}

#[test]
fn http_responses_include_security_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let s = Arc::new(Server::new(port, false, TOKEN.into()));
    let thread = std::thread::spawn(move || server::listen(s, listener));

    let mut p = request("GET", "/index.html");
    p.headers[0].1 = format!("127.0.0.1:{port}");
    let resp = request_http(port, &p);

    assert!(resp.contains("X-Frame-Options: DENY"), "{resp}");
    assert!(
        resp.contains("Content-Security-Policy: frame-ancestors 'none'"),
        "{resp}"
    );
    assert!(resp.contains("X-Content-Type-Options: nosniff"), "{resp}");

    drop(thread);
}

#[test]
fn dirs_outside_allowed_roots_respond_403_json() {
    let d = workspace();
    let s_local = server(d.path(), false);
    let r = router::handle(&s_local, &in_spanish(request("GET", "/api/dirs?path=/etc")));
    assert_eq!(r.state, 403, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("fuera de las raíces permitidas")
    );

    let remote_server = Arc::new(Server::with_mode(
        PORT,
        false,
        TOKEN.into(),
        "session-not-valid-remote".into(),
        true,
        Vec::new(),
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ));

    let mut p = request("GET", "/api/dirs?path=/");
    p.headers
        .push(("authorization".into(), format!("Bearer {TOKEN}")));
    let remote_response = router::handle(&remote_server, &p);
    assert_eq!(
        remote_response.state,
        403,
        "{}",
        String::from_utf8_lossy(&remote_response.body)
    );

    let payments_dir = d.path().join("pagos").canonicalize().unwrap();
    let mut p_ok = request("GET", &format!("/api/dirs?path={}", payments_dir.display()));
    p_ok.headers
        .push(("authorization".into(), format!("Bearer {TOKEN}")));
    let r_ok = router::handle(&remote_server, &p_ok);
    assert_eq!(r_ok.state, 200, "{}", String::from_utf8_lossy(&r_ok.body));
}

#[test]
fn smoke_remote_server_flow_create_list_detail() {
    // Only the HTTP flow with a token: `new` without a plan does not launch agents (the flow with an
    // agent is tested by the CLI's integration tests). Nothing touches PATH: the tests run in parallel.

    let d = workspace();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let token = "remote-secret-token";

    let srv = Arc::new(Server::with_mode(
        port,
        false,
        token.to_string(),
        "session-not-valid-remote".into(),
        true,
        Vec::new(),
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ));

    let server_thread = Arc::clone(&srv);
    let thread = std::thread::spawn(move || server::listen(server_thread, listener));

    // 1. Request without a token -> 401 JSON
    let mut req_without_token = request("GET", &format!("/api/workspaces/{}", wid(d.path())));
    req_without_token.headers[0].1 = format!("127.0.0.1:{port}");
    let response_without = request_http(port, &req_without_token);
    assert!(
        response_without.starts_with("HTTP/1.1 401 Unauthorized"),
        "{response_without}"
    );
    let value_without = body_json(&response_without);
    assert!(
        value_without["error"]
            .as_str()
            .unwrap()
            .contains("authentication is missing")
    );

    // 2. Request with a token -> 200 JSON
    let mut req_with_token = request("GET", &format!("/api/workspaces/{}", wid(d.path())));
    req_with_token.headers[0].1 = format!("127.0.0.1:{port}");
    req_with_token
        .headers
        .push(("authorization".into(), format!("Bearer {token}")));
    let response_with = request_http(port, &req_with_token);
    assert!(
        response_with.starts_with("HTTP/1.1 200 OK"),
        "{response_with}"
    );

    // 3. Agent flow: create a job
    let mut req_create = request("POST", "/api/actions");
    req_create.headers[0].1 = format!("127.0.0.1:{port}");
    req_create
        .headers
        .push(("authorization".into(), format!("Bearer {token}")));
    req_create.body = serde_json::to_vec(&json!({
        "project": pid(d.path()),
        "action": "new",
        "id": "t1",
        "task": "make endpoint",
        "harness": "claude",
        "model": "claude-sonnet-5-5",
        "plan": false
    }))
    .unwrap();
    let response_create = request_http(port, &req_create);
    assert!(
        response_create.starts_with("HTTP/1.1 202 Accepted"),
        "{response_create}"
    );
    let op_id = body_json(&response_create)["operation"]
        .as_str()
        .unwrap()
        .to_string();

    // Wait for the background operation to finish
    for _ in 0..100 {
        let ws = request_http(port, &req_with_token);
        let val = body_json(&ws);
        if let Some(ops) = val["operations"].as_array() {
            if let Some(op) = ops.iter().find(|o| o["id"].as_str() == Some(&op_id)) {
                if op["end"].as_u64().is_some() || op["state"] == "hecha" {
                    break;
                }
            } else {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    // 4. Agent flow: list jobs
    let response_list = request_http(port, &req_with_token);
    assert!(
        response_list.starts_with("HTTP/1.1 200 OK"),
        "{response_list}"
    );
    let ws = body_json(&response_list);
    let jobs = ws["projects"][0]["jobs"]
        .as_array()
        .expect("a list of jobs must be present");
    assert!(
        jobs.iter().any(|t| t["job"].as_str() == Some("t1")),
        "job t1 must appear in the listing: {ws:?}"
    );

    // 5. Agent flow: job detail
    let mut req_detail = request("GET", &format!("/api/projects/{}/jobs/t1", pid(d.path())));
    req_detail.headers[0].1 = format!("127.0.0.1:{port}");
    req_detail
        .headers
        .push(("authorization".into(), format!("Bearer {token}")));
    let response_detail = request_http(port, &req_detail);
    assert!(
        response_detail.starts_with("HTTP/1.1 200 OK"),
        "{response_detail}"
    );
    let det = body_json(&response_detail);
    assert_eq!(det["row"]["job"], "t1");

    drop(thread);
}

#[test]
fn providers_show_state_without_values_and_validate_before_touching_store() {
    let d = workspace();
    let r = handle(d.path(), &request("GET", "/api/providers"), false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let harnesses: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["harness"].as_str().unwrap())
        .collect();
    assert_eq!(harnesses, ["claude", "opencode", "agy"]);
    for p in v.as_array().unwrap() {
        let keys: Vec<&String> = p.as_object().unwrap().keys().collect();
        for c in &keys {
            assert!(
                [
                    "harness",
                    "connected",
                    "origin",
                    "error",
                    "shape",
                    "providers",
                    "connection"
                ]
                .contains(&c.as_str()),
                "unexpected field {c}"
            );
        }
    }
    assert_eq!(v[1]["shape"], "api_key");
    assert_eq!(v[2]["shape"], "oauth");

    // Without a login in progress there is nowhere to send the code.
    let mut p = with_token(request("POST", "/api/providers/agy/code"));
    p.body = br#"{"code":"abc"}"#.to_vec();
    assert_eq!(handle(d.path(), &p, false).state, 404);

    // A provider that opencode does not know is rejected before anything is written.
    let mut p = with_token(request("POST", "/api/providers/opencode/connect"));
    p.body = br#"{"provider":"other","key":"k"}"#.to_vec();
    let r = handle(d.path(), &p, false);
    assert_eq!(r.state, 400);
    assert!(String::from_utf8_lossy(&r.body).contains("opencode-go"));

    // Connecting is a write: in read-only mode it is not allowed.
    assert_eq!(handle(d.path(), &p, true).state, 403);
    // And without the action token, neither.
    let mut p = request("POST", "/api/providers/agy/disconnect");
    p.headers.retain(|(k, _)| k != "origin");
    assert_ne!(handle(d.path(), &p, false).state, 200);
}

#[test]
fn in_remote_mode_page_brings_neither_token_nor_workspace() {
    let d = workspace();
    let remote = Arc::new(Server::with_mode(
        PORT,
        false,
        TOKEN.into(),
        "session-not-valid-remote".into(),
        true,
        Vec::new(),
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ));
    let r = router::handle(&remote, &request("GET", "/"));
    assert_eq!(r.state, 200);
    let html = String::from_utf8_lossy(&r.body);
    assert!(
        !html.contains("ACME"),
        "the remote page carries the workspace"
    );
    assert!(!html.contains("window.__ORQUESTA_BOOT__="), "{html}");
    assert!(!html.contains(TOKEN), "the remote page carries the token");
    assert!(html.contains("window.__ORQUESTA_ACTIONS__=\"\""), "{html}");
    // With the token in the header the UI sends, the API responds.
    let r = router::handle(
        &remote,
        &with_token(request(
            "GET",
            &format!("/api/workspaces/{}", wid(d.path())),
        )),
    );
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(
        router::handle(&remote, &request("GET", "/api/providers")).state,
        401
    );
}

#[test]
fn loopback_page_does_not_carry_install_token() {
    let d = workspace();
    let home = handle(d.path(), &request("GET", "/"), false);
    let html = String::from_utf8_lossy(&home.body);
    assert!(
        !html.contains(TOKEN),
        "the page hands the install token to whoever asks for it: {html}"
    );
    // The token it does carry is the session one, and with it a write goes through.
    let s = server(d.path(), false);
    let page = router::handle(&s, &request("GET", "/"));
    let html = String::from_utf8_lossy(&page.body);
    let (_, rest) = html
        .split_once("window.__ORQUESTA_ACTIONS__=\"")
        .expect("token in the page");
    let session = rest.split_once('"').expect("closing quote").0.to_string();
    assert!(!session.is_empty() && session != TOKEN);
    let mut p = request(
        "POST",
        &format!("/api/workspaces/{}/projects", wid(d.path())),
    );
    p.headers.push(("x-orquesta-action".into(), session));
    p.body = br#"{"name": "New"}"#.to_vec();
    let r = router::handle(&s, &p);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
}

#[test]
fn list_models_launches_process_and_requests_token() {
    let d = workspace();
    let sin = handle(
        d.path(),
        &request("GET", "/api/models?harness=claude"),
        false,
    );
    assert_eq!(sin.state, 403, "{}", String::from_utf8_lossy(&sin.body));
    let with = handle(
        d.path(),
        &with_token(request("GET", "/api/models?harness=claude")),
        false,
    );
    assert_eq!(with.state, 200);
}

#[test]
fn in_remote_create_project_does_not_leave_allowed_roots() {
    let d = workspace();
    let outside = tempfile::tempdir().unwrap();
    let remote = Arc::new(Server::with_mode(
        PORT,
        false,
        TOKEN.into(),
        "session-not-valid-remote".into(),
        true,
        Vec::new(),
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ));
    let send_request = |path: &str| {
        let mut p = request(
            "POST",
            &format!("/api/workspaces/{}/projects", wid(d.path())),
        );
        p.headers
            .push(("authorization".into(), format!("Bearer {TOKEN}")));
        p.body = serde_json::to_vec(&json!({"name": "Other", "path": path})).unwrap();
        router::handle(&remote, &p)
    };
    let target = outside.path().join("new");
    let r = send_request(&target.display().to_string());
    assert_eq!(r.state, 403, "{}", String::from_utf8_lossy(&r.body));
    assert!(!target.exists(), "created the folder outside the roots");
    let escape = d.path().join("pagos/../../leave");
    let r = send_request(&escape.display().to_string());
    assert_eq!(r.state, 403, "{}", String::from_utf8_lossy(&r.body));
    // Inside an allowed root (that of a workspace project) it is allowed.
    let r = send_request(&d.path().join("pagos/sub").display().to_string());
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
}

fn without_session(mut p: Request) -> Request {
    p.headers.retain(|(k, _)| k != "cookie");
    p
}

/// Review 11, C1.12: on loopback, another process or user on the machine does not get the token from
/// the page nor read the API: the cookie that the single-use link gives is required.
#[test]
fn without_session_page_brings_no_token_and_api_responds() {
    let d = workspace();
    let s = server(d.path(), false);
    let home = router::handle(&s, &without_session(request("GET", "/")));
    let html = String::from_utf8_lossy(&home.body);
    assert!(!html.contains("__ORQUESTA_ACTIONS__"), "{html}");
    assert!(!html.contains(&s.session_token_value), "{html}");
    assert!(!html.contains("ACME"), "no workspace data: {html}");
    let api = router::handle(
        &s,
        &without_session(request(
            "GET",
            &format!("/api/workspaces/{}", wid(d.path())),
        )),
    );
    assert_eq!(api.state, 401);
}

#[test]
fn single_use_link_leaves_cookie_and_is_not_reused() {
    let d = workspace();
    let s = server(d.path(), false);
    let n = s.sessions.new_link().unwrap();
    let r = router::handle(
        &s,
        &without_session(request("GET", &format!("/login?n={n}"))),
    );
    assert_eq!(r.state, 303);
    let cookie = r
        .headers
        .iter()
        .find(|(k, _)| *k == "Set-Cookie")
        .map(|(_, v)| v.clone())
        .expect("Set-Cookie");
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    let value = cookie.split(';').next().unwrap().to_string();
    let mut p = without_session(request(
        "GET",
        &format!("/api/workspaces/{}", wid(d.path())),
    ));
    p.headers.push(("cookie".into(), value));
    assert_eq!(router::handle(&s, &p).state, 200);
    let other = router::handle(
        &s,
        &without_session(request("GET", &format!("/login?n={n}"))),
    );
    assert_ne!(other.state, 303, "the link was already used");
}

#[test]
fn via_socket_no_credential_but_tcp_yes() {
    use std::io::{Read, Write};
    let d = workspace();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.sock");
    let unix = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = tcp.local_addr().unwrap().port();
    let s = Arc::new(Server::new(port, false, TOKEN.into()));
    server::listen_socket(Arc::clone(&s), unix);
    drop(std::thread::spawn(move || server::listen(s, tcp)));

    let raw = format!(
        "GET /api/workspaces/{} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n",
        wid(d.path())
    );
    let read = |mut c: Box<dyn ReadWrite>| {
        c.write_all(raw.as_bytes()).unwrap();
        let mut r = String::new();
        c.read_to_string(&mut r).unwrap();
        r
    };
    let via_socket = read(Box::new(
        std::os::unix::net::UnixStream::connect(&path).unwrap(),
    ));
    assert!(via_socket.starts_with("HTTP/1.1 200"), "{via_socket}");
    let by_tcp = read(Box::new(
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap(),
    ));
    assert!(by_tcp.starts_with("HTTP/1.1 401"), "{by_tcp}");
}

trait ReadWrite: std::io::Read + std::io::Write {}
impl<T: std::io::Read + std::io::Write> ReadWrite for T {}

#[test]
fn operation_is_queried_by_its_id() {
    let d = workspace();
    let s = server(d.path(), false);
    s.ops.take().insert(
        "op-only-in-a".into(),
        test_operation(d.path().join("pagos")),
    );
    let r = router::handle(&s, &request("GET", "/api/operations/op-only-in-a"));
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["id"], "op-only-in-a");
    assert_eq!(v["state"], "running");
    // 400 like the control of a nonexistent one: the router reserves 404 for routes that do not exist.
    let r = router::handle(&s, &request("GET", "/api/operations/missing"));
    assert_eq!(r.state, 400, "{}", String::from_utf8_lossy(&r.body));
}

fn open_ws(s: &Arc<Server>, path: &Path, via_socket: bool) -> Answer {
    let mut p = with_token(request("POST", "/api/workspaces"));
    p.body = json!({ "path": path }).to_string().into_bytes();
    p.via_socket = via_socket;
    router::handle(s, &p)
}

/// E3: the server has no workspace of its own. Opening one adds it to the catalog, its view is
/// requested by its id, and closing it removes it without touching the manifest.
#[test]
fn workspace_opens_lists_and_closes_by_its_id() {
    let d = workspace();
    let s = Arc::new(Server::new(PORT, false, TOKEN.into()));
    let r = open_ws(&s, d.path(), false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    assert!(
        v.get("login").is_none(),
        "over TCP there is already a session: {v}"
    );

    let r = router::handle(&s, &request("GET", "/api/workspaces"));
    let list: Value = serde_json::from_slice(&r.body).unwrap();
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == id.as_str())
        .unwrap_or_else(|| panic!("{list}"));
    assert_eq!(row["name"], "ACME");

    let path = format!("/api/workspaces/{id}");
    assert_eq!(router::handle(&s, &request("GET", &path)).state, 200);
    let close = router::handle(&s, &with_token(request("DELETE", &path)));
    assert_eq!(close.state, 200, "{}", String::from_utf8_lossy(&close.body));
    assert_eq!(router::handle(&s, &request("GET", &path)).state, 404);
    assert_eq!(
        router::handle(&s, &with_token(request("DELETE", &path))).state,
        404
    );
    assert!(d.path().join("workspace.yaml").is_file());
    let create = router::handle(
        &s,
        &with_token(request("POST", &format!("{path}/projects"))),
    );
    assert_eq!(
        create.state,
        404,
        "{}",
        String::from_utf8_lossy(&create.body)
    );
}

#[test]
fn opening_a_non_workspace_does_not_add_it_to_catalog() {
    let d = tempfile::tempdir().unwrap();
    let s = Arc::new(Server::new(PORT, false, TOKEN.into()));
    let r = open_ws(&s, d.path(), false);
    assert_eq!(r.state / 100, 4, "{}", String::from_utf8_lossy(&r.body));
    let root = d.path().canonicalize().unwrap();
    assert!(
        !orquesta_env::catalog::list_open()
            .unwrap()
            .iter()
            .any(|a| a.root == root)
    );
}

/// Through the owner's socket (the person's CLI), opening returns the single-use link, and the link
/// enters that workspace directly.
#[test]
fn opening_via_socket_gives_link_into_that_workspace() {
    let d = workspace();
    let s = Arc::new(Server::new(PORT, false, TOKEN.into()));
    let r = open_ws(&s, d.path(), true);
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let id = v["id"].as_str().unwrap();
    let login = v["login"].as_str().unwrap_or_else(|| panic!("{v}"));
    let target = login.split_once(&format!(":{PORT}")).unwrap().1;
    assert!(target.ends_with(&format!("&w={id}")), "{target}");
    let mut p = request("GET", target);
    p.headers.retain(|(k, _)| k != "cookie");
    let r = router::handle(&s, &p);
    assert_eq!(r.state, 303);
    assert!(
        r.headers
            .iter()
            .any(|(k, v)| *k == "Location" && *v == format!("/?w={id}")),
        "{:?}",
        r.headers
    );
}

/// Reopening registers what was added to the manifest by hand while the server was running (the gap
/// that E2 left).
#[test]
fn reopen_workspace_registers_project_added_by_hand() {
    let d = workspace();
    let s = Arc::new(Server::new(PORT, false, TOKEN.into()));
    assert_eq!(open_ws(&s, d.path(), false).state, 200);
    fs::create_dir_all(d.path().join("portal")).unwrap();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: pagos, name: Payments API, root: pagos}\n  - {id: portal, name: Portal, root: portal}\n",
    )
    .unwrap();
    let portal = d.path().join("portal").canonicalize().unwrap();
    let id = orquesta_env::project::key(&portal);
    assert_eq!(orquesta_env::project::path_of(&id), None);
    assert_eq!(open_ws(&s, d.path(), false).state, 200);
    assert_eq!(orquesta_env::project::path_of(&id), Some(portal));
}

#[test]
fn client_talks_to_server_via_its_socket() {
    let d = workspace();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.sock");
    let unix = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let s = Arc::new(Server::new(PORT, false, TOKEN.into()));
    server::listen_socket(Arc::clone(&s), unix);
    let body = json!({ "path": d.path() }).to_string();
    let (state, answer) = crate::client::send_request(
        &path,
        "POST",
        "/api/workspaces",
        &body,
        orquesta_core::Locale::En,
    )
    .unwrap();
    assert_eq!(state, 200, "{answer}");
    let v: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(v["id"], wid(d.path()));
    assert!(v["login"].is_string(), "{v}");
}

#[test]
fn an_error_speaks_the_language_of_accept_language_and_english_by_default() {
    let d = tempfile::tempdir().unwrap();
    let say = |accept: Option<&str>| {
        let mut r = request("GET", "/api/invented");
        if let Some(a) = accept {
            r.headers.push(("accept-language".into(), a.into()));
        }
        let a = handle(d.path(), &r, false);
        assert_eq!(a.state, 404);
        let v: serde_json::Value = serde_json::from_slice(&a.body).unwrap();
        (v["error"].as_str().unwrap().to_string(), v["code"].clone())
    };
    assert_eq!(say(None).0, "not found");
    assert_eq!(say(Some("fr, en;q=0.5")).0, "not found");
}

#[test]
fn spanish_an_error_speaks_the_language_of_accept_language() {
    let d = tempfile::tempdir().unwrap();
    let say = |accept: Option<&str>| {
        let mut r = request("GET", "/api/invented");
        if let Some(a) = accept {
            r.headers.push(("accept-language".into(), a.into()));
        }
        let a = handle(d.path(), &r, false);
        assert_eq!(a.state, 404);
        let v: serde_json::Value = serde_json::from_slice(&a.body).unwrap();
        (v["error"].as_str().unwrap().to_string(), v["code"].clone())
    };
    assert_eq!(say(Some("es-CO,es;q=0.9,en;q=0.8")).0, "no está");
    // The code and the class do not depend on the language.
    assert_eq!(say(Some("es")).1, say(None).1);
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.email=a@b", "-c", "user.name=a"])
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn post_worktree(d: &Path, pid: &str, body: Value) -> (u16, Value) {
    let mut p = with_token(request("POST", &format!("/api/projects/{pid}/worktrees")));
    p.body = serde_json::to_vec(&body).unwrap();
    let r = handle(d, &p, false);
    (r.state, serde_json::from_slice(&r.body).unwrap())
}

/// Phase A.3: a worktree created from the UI's API is a sibling folder on its branch, with its own
/// project id, declared in the workspace and shown nested under its main project.
#[test]
fn new_worktree_is_a_project_of_its_own_in_the_workspace() {
    let d = workspace();
    let base = d.path().canonicalize().unwrap();
    let main = base.join("pagos");
    git_in(&main, &["init", "-q", "-b", "main"]);
    let main_id = pid(d.path());
    // A committed `project.yaml`: the worktree inherits the main id and must get its own.
    git_in(&main, &["add", ".orquesta/project.yaml"]);
    git_in(&main, &["commit", "-q", "-m", "one"]);

    let (state, v) = post_worktree(d.path(), &main_id, json!({"branch": "feat/x"}));
    assert_eq!(state, 200, "{v}");
    let wt = base.join("pagos-feat-x");
    assert_eq!(v["root"], wt.display().to_string());
    assert_eq!(v["workspaces"], 1);
    let id = v["id"].as_str().unwrap();
    assert_ne!(id, main_id);
    assert_eq!(orquesta_env::project::key(&wt), id);
    assert_eq!(
        git_in(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feat/x"
    );

    let m = orquesta_engine::workspace::read(d.path()).unwrap();
    let declared = orquesta_engine::workspace::declared_in(d.path(), &m, &wt).unwrap();
    assert_eq!(
        (declared.name.as_str(), declared.root.as_str()),
        ("feat/x", "./pagos-feat-x")
    );

    let r = handle(
        d.path(),
        &request("GET", &format!("/api/workspaces/{}", wid(d.path()))),
        false,
    );
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let p = v["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .unwrap();
    assert_eq!(p["worktree"], json!({"of": main_id, "branch": "feat/x"}));

    let code = |body: Value| {
        let (state, v) = post_worktree(d.path(), &main_id, body);
        (state, v["code"].as_str().unwrap_or_default().to_string())
    };
    assert_eq!(
        code(json!({"branch": "feat/x"})),
        (409, "worktree.folder_exists".into())
    );
    assert_eq!(
        code(json!({"branch": "main"})),
        (409, "worktree.branch_checked_out".into())
    );
    assert_eq!(
        code(json!({"branch": " "})),
        (400, "http.actions.worktree_needs_branch".into())
    );
}

/// The project page lists the links that leave the project; allowing reading marks the link, and
/// replacing deletes only the link (the target survives) and leaves a real folder.
#[test]
fn outside_links_are_listed_allowed_and_replaced() {
    let d = workspace();
    let target = d.path().join("repo/node_modules");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("kept"), "x").unwrap();
    std::os::unix::fs::symlink(&target, d.path().join("pagos/node_modules")).unwrap();
    let id = pid(d.path());
    let list = || {
        let r = handle(
            d.path(),
            &request("GET", &format!("/api/projects/{id}/links")),
            false,
        );
        assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
        serde_json::from_slice::<Value>(&r.body).unwrap()
    };
    assert_eq!(list()[0]["link"], "node_modules");
    assert_eq!(list()[0]["readable"], false);
    let post = |action: &str, body: &[u8], read_only: bool| {
        let mut p = with_token(request(
            "POST",
            &format!("/api/projects/{id}/links/{action}"),
        ));
        p.body = body.to_vec();
        handle(d.path(), &p, read_only)
    };
    // Read-only mode, a missing link and one the scan does not report change nothing.
    assert_eq!(
        post("replace", br#"{"link":"node_modules"}"#, true).state,
        403
    );
    assert_eq!(post("replace", br#"{}"#, false).state, 400);
    let r = post("replace", br#"{"link":"../repo"}"#, false);
    assert_eq!(r.state, 400, "{}", String::from_utf8_lossy(&r.body));
    assert!(String::from_utf8_lossy(&r.body).contains("not a link that leaves the project"));
    let r = post("allow", br#"{"link":"node_modules"}"#, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(list()[0]["readable"], true);
    let r = post("replace", br#"{"link":"node_modules"}"#, false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let md = fs::symlink_metadata(d.path().join("pagos/node_modules")).unwrap();
    assert!(md.is_dir() && !md.file_type().is_symlink());
    assert!(target.join("kept").exists());
    assert_eq!(list(), json!([]));
}

/// A folder with git repos and no manifest gets one proposed, and written only when asked.
#[test]
fn init_proposes_the_manifest_and_writes_it_only_when_asked() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("api/.git")).unwrap();
    let s = Arc::new(Server::new(PORT, false, TOKEN.into()));
    let post = |create: bool| {
        let mut p = with_token(request("POST", "/api/workspaces/init"));
        p.body = json!({ "path": d.path(), "name": "ACME", "create": create })
            .to_string()
            .into_bytes();
        router::handle(&s, &p)
    };
    let r = post(false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["projects"][0][0], "api", "{v}");
    assert_eq!(v["written"], false);
    assert!(!d.path().join("workspace.yaml").exists());
    let r = post(true);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    assert!(d.path().join("workspace.yaml").is_file());
    // It never replaces a manifest, and asking about the folder now says it can only be opened.
    assert_ne!(post(true).state, 200);
    let r = post(false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(v["exists"], true, "{v}");
    assert_eq!(v["projects"][0][0], "api", "{v}");
}

/// The read-only context of a project: saved from its settings page, validated like `--context`, and
/// shown in the project the workspace serves.
#[test]
fn a_project_context_is_saved_validated_and_shown() {
    let d = workspace();
    let outside = tempfile::tempdir().unwrap();
    let verifier = outside.path().join("verify.py");
    fs::write(&verifier, "").unwrap();
    let verifier = verifier.canonicalize().unwrap();
    let id = pid(d.path());
    let post = |body: Value| {
        let mut p = with_token(request("POST", &format!("/api/projects/{id}/context")));
        p.body = serde_json::to_vec(&body).unwrap();
        let r = handle(d.path(), &p, false);
        (r.state, serde_json::from_slice::<Value>(&r.body).unwrap())
    };
    let (state, v) = post(json!({"paths": [verifier]}));
    assert_eq!(state, 200, "{v}");
    assert_eq!(v["paths"], json!([verifier.display().to_string()]));

    let page = handle(
        d.path(),
        &with_token(request(
            "GET",
            &format!("/api/workspaces/{}", wid(d.path())),
        )),
        false,
    );
    let w: Value = serde_json::from_slice(&page.body).unwrap();
    let shown = w["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .unwrap();
    assert_eq!(
        shown["context"],
        json!([verifier.display().to_string()]),
        "{w}"
    );

    // Inside the project, or a path that does not exist: refused, and the list stays.
    let inside = d.path().join("pagos");
    assert_ne!(post(json!({"paths": [inside]})).0, 200);
    assert_ne!(post(json!({"paths": ["/does/not/exist"]})).0, 200);
    assert_eq!(post(json!({"paths": []})).1["paths"], json!([]));
}

/// The intents of a project from the UI's API: the built-in ones, the project's own over them, the
/// invalid with their reason; `fix` says it degrades to `build` while the project verifies nothing.
#[test]
fn the_intents_of_a_project_are_listed_valid_or_with_the_reason_they_are_not() {
    let d = workspace();
    let base = d.path().canonicalize().unwrap();
    let main = base.join("pagos");
    fs::create_dir_all(main.join(".orquesta/intents")).unwrap();
    fs::write(
        main.join(".orquesta/intents/broken.yaml"),
        "label: B\nsteps: []\n",
    )
    .unwrap();
    let id = pid(d.path());
    let get = |id: &str| {
        let r = handle(
            d.path(),
            &with_token(request("GET", &format!("/api/projects/{id}/intents"))),
            false,
        );
        (r.state, serde_json::from_slice::<Value>(&r.body).unwrap())
    };
    let (state, v) = get(&id);
    assert_eq!(state, 200, "{v}");
    let by = |n: &str| {
        v.as_array()
            .unwrap()
            .iter()
            .find(|i| i["name"] == n)
            .unwrap()
            .clone()
    };
    assert!(v.as_array().unwrap().len() >= 4, "{v}");
    assert_eq!(by("build")["options"][0]["name"], "tdd");
    assert_eq!(by("build")["built_in"], true);
    assert!(
        by("build")["source"]
            .as_str()
            .unwrap()
            .contains("label: Build")
    );
    // An invalid own template carries its text and what it says: it is the one a person opens to fix.
    assert_eq!(by("broken")["source"], "label: B\nsteps: []\n");
    assert_eq!(by("broken")["definition"]["label"], "B");
    assert_eq!(
        by("build")["definition"]["options"]["tdd"]["label"],
        "Tests first"
    );
    assert_eq!(by("build")["degrades_to"], Value::Null);
    assert_eq!(by("fix")["requires"], "tests");
    assert_eq!(by("fix")["degrades_to"], "build");
    assert_eq!(by("fix")["steps"][0]["name"], "tests");
    let kinds = |n: &str| -> Vec<String> {
        by(n)["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["kind"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(kinds("fix"), ["instrument", "work", "review"]);
    assert_eq!(
        kinds("investigate"),
        ["divergence", "map", "approval", "research"]
    );
    assert!(
        by("broken")["error"]
            .as_str()
            .unwrap()
            .contains("broken.yaml")
    );
    assert_eq!(by("broken")["steps"], json!([]));

    // With baselines that verify, `fix` no longer degrades.
    fs::write(
        main.join(".orquesta/baselines.yaml"),
        "checks:\n  - {name: tests, command: cargo test}\n",
    )
    .unwrap();
    assert_eq!(by_name(&get(&id).1, "fix")["degrades_to"], Value::Null);
    assert_ne!(get("no-such-project").0, 200);
}

fn by_name(v: &Value, n: &str) -> Value {
    v.as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == n)
        .unwrap()
        .clone()
}

/// Saving an own template from the page: written only if the loader of its kind and the rules floor accept
/// it (the same reason the list would give), never over an existing one without asking, never in read-only
/// mode, and a template that is a link is shown as unusable instead of being followed.
#[test]
fn an_own_template_is_saved_only_if_the_loader_accepts_it() {
    let d = workspace();
    let main = d.path().canonicalize().unwrap().join("pagos");
    let id = pid(d.path());
    let post = |body: Value, read_only: bool| {
        let mut p = with_token(request("POST", &format!("/api/projects/{id}/templates")));
        p.body = serde_json::to_vec(&body).unwrap();
        let r = handle(d.path(), &p, read_only);
        (r.state, String::from_utf8_lossy(&r.body).to_string())
    };
    let quick = "label: Quick\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n  - {name: review, session: new, task: r, shape: review, writes: [.orquesta-review/review/]}\n";
    let data = |text: &str| orquesta_engine::templates::definition(text).unwrap();
    let intent = |name: &str, source: &str, overwrite: bool| json!({"kind": "intent", "name": name, "definition": data(source), "overwrite": overwrite});

    let (state, v) = post(intent("quick", quick, false), false);
    assert_eq!(state, 200, "{v}");
    assert!(v.contains(".orquesta/intents/quick.yaml"), "{v}");
    // The file is what the definition says, written by the engine.
    let written = fs::read_to_string(main.join(".orquesta/intents/quick.yaml")).unwrap();
    assert_eq!(data(&written), data(quick));
    let listed = handle(
        d.path(),
        &with_token(request("GET", &format!("/api/projects/{id}/intents"))),
        false,
    );
    let listed: Value = serde_json::from_slice(&listed.body).unwrap();
    assert_eq!(by_name(&listed, "quick")["built_in"], false);

    // Existing: refused, until the person says to replace it.
    let (state, v) = post(intent("quick", quick, false), false);
    assert_ne!(state, 200);
    assert!(v.contains("already exists"), "{v}");
    assert_eq!(post(intent("quick", quick, true), false).0, 200);

    // The floor's reason comes back, and nothing is written.
    let author_only =
        "label: Hot\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n";
    let (state, v) = post(intent("hotfix", author_only, false), false);
    assert_ne!(state, 200);
    assert!(v.contains("review"), "{v}");
    assert!(!main.join(".orquesta/intents/hotfix.yaml").exists());
    assert_ne!(post(intent("../out", quick, false), false).0, 200);

    // A journey is checked against the intents it names.
    let journey =
        |source: &str| json!({"kind": "journey", "name": "path", "definition": data(source)});
    assert_ne!(
        post(journey("jobs:\n  - {name: one, intent: nope}\n"), false).0,
        200
    );
    assert_eq!(
        post(journey("jobs:\n  - {name: one, intent: quick}\n"), false).0,
        200
    );
    assert!(main.join(".orquesta/chains/path.yaml").is_file());

    // Read-only mode writes nothing.
    assert_ne!(post(intent("more", quick, false), true).0, 200);
    assert!(!main.join(".orquesta/intents/more.yaml").exists());
}

/// The diff of a file comes from the job's own record: without one (a job from before the record) the
/// answer says it is not available, and a request without a file is refused.
#[test]
fn the_diff_of_a_job_without_a_record_says_it_is_not_available() {
    let d = with_job();
    let get = |query: &str| {
        let r = handle(
            d.path(),
            &request(
                "GET",
                &format!("/api/projects/{}/jobs/A/diff{query}", pid(d.path())),
            ),
            false,
        );
        (
            r.state,
            serde_json::from_slice::<Value>(&r.body).unwrap_or(Value::Null),
        )
    };
    let (state, v) = get("?file=a.txt");
    assert_eq!(state, 200, "{v}");
    assert_eq!(v["available"], false);
    assert_eq!(v["diff"], "");
    assert_eq!(v["repo"], ".");
    assert_ne!(get("").0, 200, "a file is required");
    assert_eq!(
        get("?file=a.txt&step=nope&repo=..%2Fx").1["available"],
        false
    );
}

/// Docker's state for the first-run screen: reading it is allowed and starts nothing; starting the
/// build is a write, so read-only mode refuses it (the build itself needs Docker and is tested in `env`).
#[test]
fn docker_state_is_readable_and_the_build_is_a_write() {
    let d = workspace();
    let r = handle(d.path(), &with_token(request("GET", "/api/docker")), false);
    assert_eq!(r.state, 200, "{}", String::from_utf8_lossy(&r.body));
    let v: Value = serde_json::from_slice(&r.body).unwrap();
    let state = v["state"].as_str().unwrap();
    assert!(
        [
            "not_installed",
            "not_running",
            "image_missing",
            "building",
            "ready"
        ]
        .contains(&state),
        "{v}"
    );
    assert_eq!(v["build"]["tail"], json!([]).clone(), "{v}");
    let refused = handle(
        d.path(),
        &with_token(request("POST", "/api/docker/build")),
        true,
    );
    assert_ne!(refused.state, 200);
    assert!(
        !orquesta_env::docker::progress().running,
        "a refused request starts no build"
    );
}

/// Deleting an own template: the file goes, an intent an own journey names stays until the journey is
/// deleted, and read-only mode deletes nothing.
#[test]
fn an_own_template_is_deleted_unless_a_journey_uses_it() {
    let d = workspace();
    let main = d.path().canonicalize().unwrap().join("pagos");
    let id = pid(d.path());
    let call = |path: &str, body: Value, read_only: bool| {
        let mut p = with_token(request(
            "POST",
            &format!("/api/projects/{id}/templates{path}"),
        ));
        p.body = serde_json::to_vec(&body).unwrap();
        let r = handle(d.path(), &p, read_only);
        (r.state, String::from_utf8_lossy(&r.body).to_string())
    };
    let quick = "label: Quick\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n  - {name: review, session: new, task: r, shape: review, writes: [.orquesta-review/review/]}\n";
    let data = |text: &str| orquesta_engine::templates::definition(text).unwrap();
    let save = |kind: &str, name: &str, text: &str| {
        call(
            "",
            json!({"kind": kind, "name": name, "definition": data(text)}),
            false,
        )
        .0
    };
    assert_eq!(save("intent", "quick", quick), 200);
    assert_eq!(
        save("journey", "path", "jobs:\n  - {name: one, intent: quick}\n"),
        200
    );
    let del = |kind: &str, name: &str, read_only: bool| {
        call("/delete", json!({"kind": kind, "name": name}), read_only)
    };

    let (state, v) = del("intent", "quick", false);
    assert_ne!(state, 200);
    assert!(v.contains("path"), "{v}");
    assert!(main.join(".orquesta/intents/quick.yaml").is_file());
    assert_ne!(
        del("journey", "path", true).0,
        200,
        "read-only deletes nothing"
    );
    assert!(main.join(".orquesta/chains/path.yaml").is_file());
    assert_eq!(del("journey", "path", false).0, 200);
    assert!(!main.join(".orquesta/chains/path.yaml").exists());
    assert_eq!(del("intent", "quick", false).0, 200);
    assert!(!main.join(".orquesta/intents/quick.yaml").exists());
    assert_ne!(
        del("intent", "quick", false).0,
        200,
        "nothing left to delete"
    );
}

/// A chain from the UI's API: the jobs of a module from a template, in the project or in a new worktree
/// named after the module; they are listed in the project and nothing is launched.
#[test]
fn a_chain_creates_linked_jobs_in_the_project_or_in_a_worktree_of_it() {
    let d = workspace();
    let base = d.path().canonicalize().unwrap();
    let main = base.join("pagos");
    fs::create_dir_all(main.join(".orquesta/chains")).unwrap();
    fs::write(
        main.join(".orquesta/chains/two.yaml"),
        "description: Understand and implement\njobs:\n  - {name: understanding, intent: investigate, task: \"Look into {task}\"}\n  - {name: implementation, intent: build}\n",
    )
    .unwrap();
    fs::write(main.join(".orquesta/chains/broken.yaml"), "jobs: []\n").unwrap();
    git_in(&main, &["init", "-q", "-b", "main"]);
    git_in(&main, &["add", "."]);
    git_in(&main, &["commit", "-q", "-m", "one"]);
    let id = pid(d.path());
    let post = |body: Value| {
        let mut p = with_token(request("POST", &format!("/api/projects/{id}/chains")));
        p.body = serde_json::to_vec(&body).unwrap();
        let r = handle(d.path(), &p, false);
        (r.state, serde_json::from_slice::<Value>(&r.body).unwrap())
    };
    let chosen = json!({"template": "two", "harness": "claude", "model": "m"});
    let with = |extra: Value| {
        let mut v = chosen.clone();
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };

    // In the project.
    let (state, v) = post(with(
        json!({"task": "the centers", "name": "centers", "module": "pay"}),
    ));
    assert_eq!(state, 200, "{v}");
    assert_eq!(v["project"], id.as_str());
    assert_eq!(
        v["jobs"],
        json!(["centers-understanding", "centers-implementation"])
    );
    // The project page lists the templates, the invalid one with its reason.
    let page = handle(
        d.path(),
        &with_token(request(
            "GET",
            &format!("/api/workspaces/{}", wid(d.path())),
        )),
        false,
    );
    let w: Value = serde_json::from_slice(&page.body).unwrap();
    let shown = w["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id.as_str())
        .unwrap();
    let chains = shown["chains"].as_array().unwrap();
    assert_eq!(
        chains.iter().find(|c| c["name"] == "two").unwrap()["jobs"],
        json!([
            {"name": "understanding", "intent": "investigate", "options": [], "after": []},
            {"name": "implementation", "intent": "build", "options": [], "after": ["understanding"]}
        ])
    );
    assert!(
        chains.iter().find(|c| c["name"] == "two").unwrap()["source"]
            .as_str()
            .unwrap()
            .contains("intent: investigate")
    );
    assert!(
        chains.iter().find(|c| c["name"] == "broken").unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("broken.yaml")
    );

    // A journey that continues a job: its first job starts from it; not together with a worktree.
    let (state, v) = post(with(
        json!({"task": "more", "name": "more", "after": "centers-implementation"}),
    ));
    assert_eq!(state, 200, "{v}");
    assert_ne!(
        post(with(json!({"task": "x", "name": "lost", "after": "centers-implementation", "worktree": true}))).0,
        200
    );
    assert_ne!(
        post(with(json!({"task": "x", "name": "lost2", "after": "nope"}))).0,
        200
    );

    // A taken module, an unknown template, a broken one: refused.
    assert_ne!(
        post(with(json!({"task": "again", "name": "centers"}))).0,
        200
    );
    assert_ne!(
        post(json!({"template": "nope", "task": "x", "harness": "claude", "model": "m"})).0,
        200
    );
    assert_ne!(
        post(json!({"template": "broken", "task": "x", "harness": "claude", "model": "m"})).0,
        200
    );

    // A journey that cannot be made leaves no worktree behind: the task is checked before it is made.
    let (state, _) = post(with(
        json!({"task": "", "name": "orphan", "worktree": true}),
    ));
    assert_ne!(state, 200);
    assert!(!base.join("pagos-orphan").exists());

    // In a worktree named after the module: another project, with the jobs in it.
    let (state, v) = post(with(json!({"task": "billing", "worktree": true})));
    assert_eq!(state, 200, "{v}");
    assert_ne!(v["project"], id.as_str(), "{v}");
    assert_eq!(v["root"], base.join("pagos-billing").display().to_string());
    assert!(base.join("pagos-billing").is_dir());
}

/// Both one-use links, with and without a workspace, go to a route the server has: a link to a route that
/// does not exist (`/entrar`, once) answers «not found» instead of opening the session.
#[test]
fn the_one_use_links_open_the_session_with_and_without_a_workspace() {
    let d = workspace();
    let s = server(d.path(), false);
    let path_of = |url: String| url.trim_start_matches("http://127.0.0.1:8787").to_string();
    for link in [
        path_of(bare_entry_link(
            "http://127.0.0.1:8787/",
            &s.sessions.new_link().unwrap(),
        )),
        path_of(entry_link(
            &s,
            &s.sessions.new_link().unwrap(),
            &wid(d.path()),
        )),
    ] {
        let r = router::handle(&s, &without_session(request("GET", &link)));
        assert_eq!(r.state, 303, "{link}: {}", String::from_utf8_lossy(&r.body));
    }
}
