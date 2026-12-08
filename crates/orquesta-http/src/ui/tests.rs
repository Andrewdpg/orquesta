use super::*;
use orquesta_domain::run::TraceEvent;
use orquesta_domain::{decisions, research};
use orquesta_engine::JobId;
use orquesta_engine::job::queries;
use orquesta_presentation::view::trace::trace_event;
use serde_json::{Value, json};
use std::fs;

fn id(s: &str) -> JobId {
    JobId::new(s).unwrap()
}

fn json_of<T: serde::Serialize>(v: T) -> serde_json::Value {
    serde_json::to_value(v).unwrap()
}

fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let t = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir();
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: do something\nstage: proposal\nauthor_session: s\n",
    );
    orquesta_store::test_support::write_to(&t, "combination.yaml", "steps: []\n");
    fs::write(t.join("review.md"), "## 1. Missing X\n").unwrap();
    d
}

#[test]
fn approved_map_is_found_even_if_in_subdirectory() {
    let d = project();
    let approved = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir()
        .join("approved-propose-map/.orquesta-map/unido");
    fs::create_dir_all(&approved).unwrap();
    fs::write(approved.join("map.yaml"), research::MAP_EXAMPLE).unwrap();
    let (map, path, error) = queries::map(d.path(), &id("t"));
    let map = serde_json::to_value(map).unwrap();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(
        path.as_deref(),
        Some("approved-propose-map/.orquesta-map/unido/map.yaml")
    );
    assert!(
        map["areas"].as_array().is_some_and(|a| !a.is_empty()),
        "{map}"
    );
}

#[test]
fn detail_brings_combination_and_runs() {
    let d = project();
    let v = json_of(
        job_json_with(
            d.path(),
            "t",
            orquesta_engine::workspace::project_signature(d.path()),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap(),
    );
    assert_eq!(v["row"]["job"], "t");
    assert_eq!(v["combination_file"], "combination.yaml");
    assert!(
        v["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["path"] == "review.md")
    );
}

#[test]
fn detail_lists_questions_under_research() {
    let d = project();
    let p: decisions::Decision = serde_json::from_value(json!({
        "id": "Q-1", "question": "x", "level": "partial", "depends": "y",
        "is_discovered": "the regulation", "step": "author", "mark": "open", "unix": 1
    }))
    .unwrap();
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir(),
        "decisions.yaml",
        &serde_json::to_string(&[p]).unwrap(),
    );
    let v = json_of(
        job_json_with(
            d.path(),
            "t",
            orquesta_engine::workspace::project_signature(d.path()),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap(),
    );
    // Without an approved plan with its step `discover-q-1`, the question waits for the person.
    assert_eq!(v["in_discovery"], json!([]));
}

#[test]
fn detail_does_not_cache_git_state() {
    let d = project();
    let root = d.path();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .args(args)
                .current_dir(root)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "a@b.c"]);
    git(&["config", "user.name", "a"]);
    fs::write(root.join("a.txt"), "one\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "one"]);
    fs::write(root.join("a.txt"), "two\n").unwrap();
    let c = orquesta_core::paths::Project::new(root)
        .job(&id("t"))
        .dir()
        .join("changes");
    fs::create_dir_all(&c).unwrap();
    fs::write(
            c.join("01-author.json"),
            r#"{"step":"author","run":"01-author","files":[{"repo":".","file":"a.txt","deleted":false}]}"#,
        )
        .unwrap();
    let f = orquesta_engine::workspace::project_signature(root);
    let before = json_of(job_json_with(root, "t", f, false, orquesta_core::Locale::En).unwrap());
    assert_eq!(
        before["changes"][0]["files"][0]["pending"], true,
        "{before}"
    );
    git(&["commit", "-qam", "two"]);
    let after = json_of(job_json_with(root, "t", f, false, orquesta_core::Locale::En).unwrap());
    assert_eq!(after["changes"][0]["files"][0]["pending"], false, "{after}");
}

#[test]
fn detail_marks_who_requested_each_step() {
    let d = project();
    let t = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir();
    orquesta_store::test_support::write_to(
        &t,
        "combination.yaml",
        "steps:\n  - name: author\n    harness: claude\n    model: m\n    session: new\n    task: do\n    writes: [.]\n  - name: research\n    harness: claude\n    model: m\n    session: new\n    task: research\n    writes: [.orquesta-research/]\n  - name: write-more\n    harness: claude\n    model: m\n    session: new\n    task: write\n    writes: [docs/mas/]\n",
    );
    orquesta_store::test_support::edit(
        &orquesta_core::paths::Project::new(d.path()).job(&id("t")),
        |e| {
            e.growth.history = vec![
                serde_json::from_str(r#"{"asked":"author","why":"research is needed","steps":["research"],"outcome":"applied","unix":1}"#)
                    .unwrap(),
            ];
            e.growth.pending = vec![
                serde_json::from_str(r#"{"asked":"author","unchanged":false,"why":"writing is needed","keep_going":false,"steps":[{"name":"write-more","harness":"claude","model":"m","session":"new","task":"write","writes":["docs/mas/"]}]}"#)
                    .unwrap(),
            ];
        },
    );

    let v = json_of(
        job_json_with(
            d.path(),
            "t",
            orquesta_engine::workspace::project_signature(d.path()),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap(),
    );
    assert_eq!(v["growths"][0]["asked"], "author");
    assert_eq!(v["combination"]["steps"][1]["requested_by"], "author");
    assert_eq!(v["combination"]["steps"][2]["requested_by"], "author");
    assert_eq!(v["pending_growth"][0]["why"], "writing is needed");
}

#[test]
fn provenance_exposes_previous_plan_when_exists() {
    let d = project();
    let t = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir();
    orquesta_store::test_support::write_to(&t, "combination.approved.yaml", "steps: []\n");
    orquesta_store::test_support::write_to(&t, "combination.proposed.yaml", "steps: []\n");
    let v = json_of(
        job_json_with(
            d.path(),
            "t",
            orquesta_engine::workspace::project_signature(d.path()),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap(),
    );
    assert_eq!(v["proposer"]["file"], "combination.proposed.yaml");
    assert_eq!(v["proposer"]["previous"], "combination.approved.yaml");
}

// An end-to-end scenario: splitting it hides the order of its steps.
#[test]
fn detail_keeps_contract_shapes() {
    let d = project();
    let t = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir();
    orquesta_store::test_support::write_to(
        &t,
        "combination.yaml",
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: do, writes: [.]}\n  - {name: audit, harness: claude, model: m, session: new, task: audit, shape: review, writes: [.orquesta-review/audit/]}\n",
    );
    let p: decisions::Decision = serde_json::from_value(json!({
        "id": "other/Q-1", "question": "x", "level": "partial", "depends": "y",
        "is_discovered": "the regulation", "step": "author", "mark": "open", "unix": 1
    }))
    .unwrap();
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir(),
        "decisions.yaml",
        &serde_json::to_string(&[p]).unwrap(),
    );
    // The assumption marks are searched for in the repo: without `.git`, `marks_error` reports the failure.
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(d.path())
            .status()
            .unwrap()
            .success()
    );
    let v = json_of(
        job_json_with(
            d.path(),
            "t",
            orquesta_engine::workspace::project_signature(d.path()),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap(),
    );

    assert_eq!(
        v["graph"],
        json!({
            "mode": "lineal",
            "dependencies": {"author": [], "audit": ["author"]},
            "waves": [["author"], ["audit"]],
            "max_width": 1,
            "errors": [],
        })
    );
    assert_eq!(
        v["proposer"],
        json!({
            "task": "do something",
            "file": "combination.yaml",
            "current": "combination.yaml",
            "previous": null,
            "harness": null,
            "model": null,
            "source": "unregistered",
            "runs": [],
        })
    );
    assert_eq!(v["runs"], json!([]));
    assert_eq!(
        v["combination"],
        json!({
            "steps": [
                {
                    "name": "author",
                    "harness": "claude",
                    "model": "m",
                    "session": "new",
                    "task": "do",
                    "writes": ["."],
                },
                {
                    "name": "audit",
                    "harness": "claude",
                    "model": "m",
                    "session": "new",
                    "task": "audit",
                    "shape": "review",
                    "writes": [".orquesta-review/audit/"],
                },
            ],
        })
    );
    assert_eq!(
        v["decisions"][0],
        json!({
            "id": "other/Q-1",
            "question": "x",
            "level": "partial",
            "options": [],
            "depends": "y",
            "is_discovered": "the regulation",
            "step": "author",
            "mark": "open",
            "unix": 1,
            "history": [],
            "de": "other",
        })
    );
    assert!(
        v["combination"]["steps"][0].get("requested_by").is_none(),
        "{v}"
    );
    // `Option`s without data travel as `null`, not absent: the UI distinguishes `null` from
    // `undefined` in these fields.
    for field in [
        "baselines",
        "combination_error",
        "map_path",
        "map_error",
        "area",
        "marks_error",
        "decisions_error",
        "activity",
        "dag_state",
    ] {
        assert!(v.get(field).is_some(), "missing `{field}`: {v}");
        assert!(v[field].is_null(), "`{field}` should be null: {v}");
    }
    assert_eq!(v["map_edit"], "no", "{v}");
    assert!(
        v["map_confirm"].as_array().is_some_and(Vec::is_empty),
        "{v}"
    );
    assert!(v["changes"].is_array(), "{v}");
    assert!(v["foreign"].is_array(), "{v}");
    let bytes = fs::metadata(t.join("review.md")).unwrap().len();
    assert_eq!(
        v["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["path"] == "review.md"),
        Some(&json!({
            "path": "review.md",
            "bytes": bytes,
            "kind": "md",
            "large": false,
        }))
    );
}

#[test]
fn detail_keeps_shape_of_run() {
    let d = project();
    let t = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir();
    fs::write(
            t.join("01-author.jsonl"),
            "{\"type\":\"result\",\"session_id\":\"s1\",\"total_cost_usd\":0.5,\"duration_ms\":2000,\"result\":\"done\"}\n",
        )
        .unwrap();
    fs::write(
            t.join("02-proposer.jsonl"),
            "{\"type\":\"result\",\"session_id\":\"s2\",\"total_cost_usd\":0.7,\"duration_ms\":3000,\"result\":\"proposed\"}\n",
        )
        .unwrap();
    let v = json_of(
        job_json_with(
            d.path(),
            "t",
            orquesta_engine::workspace::project_signature(d.path()),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap(),
    );

    let run = &v["runs"][0];
    assert_eq!(run["name"], "01-author");
    assert_eq!(run["state"], "");
    assert!(run["interrupted_reason"].is_null(), "{run}");
    assert_eq!(run["closed"], true);
    assert_eq!(run["events"], 1);
    assert_eq!(run["tools"], 0);
    assert_eq!(run["errors"], 0);
    assert_eq!(run["last"], "result");
    assert_eq!(run["cost_usd"], 0.5);
    assert_eq!(run["session"], "s1");
    assert_eq!(run["seconds"], 2);
    assert_eq!(run["rejections"], 0);
    assert_eq!(run["final_text"], "done");
    assert!(run["prompt"].is_null(), "{run}");
    assert_eq!(run["files"], json!([]));
    assert_eq!(run["commands"], json!([]));
    assert!(run["when"].is_u64(), "{run}");
    assert_eq!(run["log"], "01-author.jsonl");

    let proposer = &v["proposer"]["runs"][0];
    assert_eq!(proposer["name"], "02-proposer");
    assert_eq!(proposer["session"], "s2");
    assert!(proposer["when"].is_u64(), "{proposer}");
    assert_eq!(proposer["cost_usd"], 0.7);
    assert_eq!(proposer["seconds"], 3);
    assert_eq!(proposer["closed"], true);
    assert_eq!(proposer["state"], "");
    assert!(proposer["interrupted_reason"].is_null(), "{proposer}");
    assert!(proposer["prompt"].is_null(), "{proposer}");
}

#[test]
fn trace_and_artifact_keep_shape() {
    let d = project();
    let log = concat!(
        "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Looking.\"},{\"type\":\"tool_use\",\"name\":\"Bash\",\"input\":{\"command\":\"ls\"}}]}}\n",
        "{\"type\":\"result\",\"result\":\"done\"}\n",
    );
    fs::write(
        orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir()
            .join("01-author.jsonl"),
        log,
    )
    .unwrap();
    let v = json_of(trace_json(d.path(), "t", "01-author").unwrap());
    assert_eq!(
        v,
        json!({
            "name": "01-author",
            "events": [
                {"kind": "text", "text": "Looking."},
                {"kind": "tool", "tool": "Bash", "summary": "ls"},
            ],
            "total": 2,
            "truncated": false,
        })
    );
    let a = json_of(read_artifact(d.path(), "t", "review.md", false).unwrap());
    let bytes = fs::metadata(
        orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir()
            .join("review.md"),
    )
    .unwrap()
    .len();
    assert_eq!(
        a,
        json!({"path": "review.md", "text": "## 1. Missing X\n", "bytes": bytes})
    );
    let event = serde_json::to_value(trace_event(&TraceEvent::Tool {
        tool: "Bash".into(),
        summary: "ls".into(),
        state: Some("error".into()),
        error: Some(true),
    }))
    .unwrap();
    assert_eq!(
        event,
        json!({
            "kind": "tool",
            "tool": "Bash",
            "summary": "ls",
            "state": "error",
            "error": true,
        })
    );
}

#[test]
fn trace_reads_text_and_tools_without_close() {
    let d = project();
    let log = concat!(
        "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Looking at the project.\"},{\"type\":\"tool_use\",\"name\":\"Bash\",\"input\":{\"command\":\"ls -la\"}}]}}\n",
        "{\"type\":\"result\",\"result\":\"done\"}\n",
    );
    fs::write(
        orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir()
            .join("01-author.jsonl"),
        log,
    )
    .unwrap();
    let v = json_of(trace_json(d.path(), "t", "01-author").unwrap());
    assert_eq!(v["events"].as_array().unwrap().len(), 2);
    assert_eq!(v["events"][0]["text"], "Looking at the project.");
    assert_eq!(v["events"][1]["tool"], "Bash");
    assert_eq!(v["events"][1]["summary"], "ls -la");
}

#[test]
fn artifact_is_read_and_cannot_leave_job() {
    let d = project();
    let v = json_of(read_artifact(d.path(), "t", "review.md", false).unwrap());
    assert!(v["text"].as_str().unwrap().contains("Missing X"));
    fs::write(
        orquesta_core::paths::Project::new(d.path())
            .jobs()
            .join("fuera.md"),
        "not served",
    )
    .unwrap();
    assert_eq!(
        read_artifact(d.path(), "t", "../fuera.md", false)
            .unwrap_err()
            .kind()
            .http_status(),
        400
    );
    // An area file outside the folders the job researches into is not served.
    assert_eq!(
        read_artifact(d.path(), "t", "x.md", true)
            .unwrap_err()
            .kind()
            .http_status(),
        404
    );
}

/// The HTTP edge still emits the keys in the alphabetical order of the usual `Value`.
/// Comparing against `Value` normalizes the order and would prove nothing: here the text is compared.
#[test]
fn detail_serializes_keys_in_usual_order() {
    let d = project();
    let t = orquesta_core::paths::Project::new(d.path())
        .job(&id("t"))
        .dir();
    let map_dir = t.join("approved-propose-map/.orquesta-map");
    fs::create_dir_all(&map_dir).unwrap();
    fs::write(
        map_dir.join("map.yaml"),
        "areas:\n  - name: business\n    decision: research\n    questions:\n      - \"who pays?\"\n",
    )
    .unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(d.path())
            .status()
            .unwrap()
            .success()
    );
    fs::write(d.path().join("notas.md"), "ASSUMPTION(t/Q-1)\n").unwrap();

    let v = job_json_with(
        d.path(),
        "t",
        orquesta_engine::workspace::project_signature(d.path()),
        false,
        orquesta_core::Locale::En,
    )
    .unwrap();
    let text = serde_json::to_string(&v).unwrap();
    let normal: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(text, serde_json::to_string(&normal).unwrap());
    assert!(
        text.contains(
            r#""map":{"areas":[{"decision":"research","name":"business","questions":["who pays?"],"why":""}]}"#
        ),
        "{text}"
    );
    assert!(
        text.contains(r#""marks":{"Q-1":[["notas.md",1]]}"#),
        "{text}"
    );
}

#[test]
fn trace_and_artifact_serialize_keys_in_usual_order() {
    let d = project();
    let log = concat!(
        "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Looking.\"}]}}\n",
        "{\"type\":\"result\",\"result\":\"done\"}\n",
    );
    fs::write(
        orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir()
            .join("01-author.jsonl"),
        log,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_string(&trace_json(d.path(), "t", "01-author").unwrap()).unwrap(),
        serde_json::to_string(&json!({
            "name": "01-author",
            "events": [{"kind": "text", "text": "Looking."}],
            "total": 1,
            "truncated": false,
        }))
        .unwrap()
    );
    let bytes = fs::metadata(
        orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir()
            .join("review.md"),
    )
    .unwrap()
    .len();
    assert_eq!(
        serde_json::to_string(&read_artifact(d.path(), "t", "review.md", false).unwrap()).unwrap(),
        serde_json::to_string(&json!({
            "path": "review.md",
            "text": "## 1. Missing X\n",
            "bytes": bytes,
        }))
        .unwrap()
    );
}

/// An unreadable job is not answered as nonexistent (404): it is an orquesta error (8s).
#[test]
fn unreadable_job_is_not_answered_as_missing() {
    let d = tempfile::tempdir().unwrap();
    let dir = orquesta_core::paths::Project::new(d.path())
        .job(&orquesta_engine::JobId::new("t").unwrap())
        .dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("state.json"),
        r#"{"schema": 4, "version": 1, "job": {"stage": [}"#,
    )
    .unwrap();
    let e = crate::ui::read_artifact(d.path(), "t", "x.md", false).unwrap_err();
    assert_ne!(e.kind(), orquesta_core::Kind::NotFound, "{e}");
    let e = crate::ui::read_artifact(d.path(), "other", "x.md", false).unwrap_err();
    assert_eq!(e.kind(), orquesta_core::Kind::NotFound, "{e}");
}

/// The detail of an unreadable job is not 404 either: the row with the error is not skipped as if the
/// job did not exist (review 9, A3; the `_ => None` of `detail::build`).
#[test]
fn detail_of_unreadable_job_is_not_missing() {
    let d = tempfile::tempdir().unwrap();
    let dir = orquesta_core::paths::Project::new(d.path())
        .job(&orquesta_engine::JobId::new("t").unwrap())
        .dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("state.json"),
        r#"{"schema": 4, "version": 1, "job": {"stage": [}"#,
    )
    .unwrap();
    let e =
        crate::ui::job_json_with(d.path(), "t", 0, false, orquesta_core::Locale::En).unwrap_err();
    assert_ne!(e.kind(), orquesta_core::Kind::NotFound, "{e}");
    let e = crate::ui::job_json_with(d.path(), "other", 0, false, orquesta_core::Locale::En)
        .unwrap_err();
    assert_eq!(e.kind(), orquesta_core::Kind::NotFound, "{e}");
}
