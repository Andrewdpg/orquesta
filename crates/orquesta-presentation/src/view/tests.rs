use super::activity::Activity;
use super::job::Row as RowView;
use super::pending::Pending;
use super::response::{DagNode, DagStateView};
use super::workspace;
use orquesta_core::{Locale, Text};
use orquesta_domain::baselines::Outcome;
use orquesta_domain::harness::Harness;
use orquesta_domain::job::Stage;
use orquesta_domain::verb::Verb;
use orquesta_engine::job::{Element, InProgress, Lock};
use orquesta_engine::workspace::DeclaredProject;
use orquesta_engine::{Discard, Discardable};
use orquesta_views::pending::Pending as EnginePending;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

#[test]
fn pending_view_keeps_json_as_always() {
    let p = EnginePending {
        job: "t".into(),
        module: Some("api".into()),
        stage: Stage::Run,
        action: Verb::ApproveOutput {
            step: "author".into(),
        },
        reason: Text::same("m"),
        evidence: vec!["review.md".into()],
        consequence: Text::same("c"),
        alternatives: vec![
            orquesta_views::pending::Alternative {
                action: Verb::DecideAnswer {
                    question: "Q-1".into(),
                },
                consequence: Text::same("c"),
                seen: false,
            },
            orquesta_views::pending::Alternative {
                action: Verb::ApproveJob,
                consequence: Text::new(
                    "approves the job with the baselines in red",
                    "da la tarea por aprobada con las bases en rojo",
                ),
                seen: true,
            },
        ],
    };
    let v = serde_json::to_value(Pending::from_engine(&p, Locale::En)).unwrap();
    assert_eq!(v["action"], "approve_output");
    assert_eq!(v["detail"], json!({ "step": "author" }));
    assert_eq!(v["command"], "orquesta approve t");
    assert_eq!(
        v["alternatives"][0]["detail"],
        json!({ "question": "Q-1", "output": "answer" })
    );
    assert_eq!(
        v["alternatives"][1]["consequence"],
        "approves the job with the baselines in red; it has to be confirmed with --seen and it is recorded"
    );
    assert_eq!(v["alternatives"][1]["command"], "orquesta approve t --seen");
    assert_eq!(
        v,
        json!({
            "job": "t",
            "module": "api",
            "stage": "run",
            "action": "approve_output",
            "title": "approve the output of `author`",
            "detail": { "step": "author" },
            "reason": "m",
            "evidence": ["review.md"],
            "consequence": "c",
            "command": "orquesta approve t",
            "alternatives": [
                {
                    "action": "decide_answer",
                    "title": "answer question `Q-1`",
                    "detail": { "question": "Q-1", "output": "answer" },
                    "consequence": "c",
                    "seen": false,
                    "command": "orquesta decide t Q-1 --answer \"<text>\"",
                },
                {
                    "action": "approve_job",
                    "title": "approve the job",
                    "detail": null,
                    "consequence": "approves the job with the baselines in red; it has to be confirmed with --seen and it is recorded",
                    "seen": true,
                    "command": "orquesta approve t --seen",
                },
            ],
        })
    );
}

#[test]
fn activity_view_keeps_json_as_always() {
    let a = orquesta_views::activity::Activity {
        job: "t".into(),
        stage: Stage::Ready,
        cursor: 1,
        total_steps: Some(3),
        step: "write".into(),
        no_activity: Some(4),
        total_agents: Some(2),
        agents: vec![orquesta_views::activity::Agent {
            name: "write".into(),
            ready: false,
            last: "assistant".into(),
            no_activity: 4,
            files: vec!["docs/x.md".into()],
            commands: vec!["cargo test".into()],
        }],
        growths: vec![orquesta_core::Text::new(
            "author added investigar",
            "author sumó investigar",
        )],
    };
    let v = serde_json::to_value(Activity::from_engine(&a, Locale::En)).unwrap();
    assert_eq!(
        v,
        json!({
            "job": "t",
            "stage": "ready",
            "cursor": 1,
            "total_steps": 3,
            "step": "write",
            "no_activity": 4,
            "total_agents": 2,
            "agents": [{
                "name": "write",
                "ready": false,
                "last": "assistant",
                "no_activity": 4,
                "files": ["docs/x.md"],
                "commands": ["cargo test"],
            }],
            "growths": ["author added investigar"],
        })
    );
}

#[test]
fn row_view_keeps_json_as_always() {
    let f = orquesta_engine::job::Row {
        id: orquesta_engine::JobId::new("t").unwrap(),
        job: {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "something".into(),
                "s".into(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = Some("api".into());
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        },
        runs: 2,
        cost_usd: 0.5,
        seconds: 7,
        no_cost_data: 0,
        rejections: 1,
        last_run: Some("02-author".into()),
        cursor: 0,
        steps_total: 2,
        in_progress: Some(InProgress {
            step: "author".into(),
            total: 1,
            ready_nodes: 0,
            no_activity: Some(3),
            elements: vec![Element {
                name: "author".into(),
                events: 2,
                tools: 1,
                errors: 0,
                last: "assistant".into(),
                seconds: 3,
                ready: false,
                files: vec!["a.md".into()],
                commands: vec!["ls".into()],
            }],
        }),
        lock: Some(Lock {
            pid: 7,
            origin: "cli".into(),
            step: orquesta_engine::job::Operation::Review,
            from: 9,
        }),
        interrupted: Some("stopped".into()),
        out_of_date: vec!["t0".into()],
        changed_unix: 1700000000,
    };
    let v = serde_json::to_value(RowView::from_engine(&f)).unwrap();
    assert_eq!(
        v,
        json!({
            "job": "t",
            "stage": "ready",
            "module": "api",
            "archived": false,
            "rejection": null,
            "harness": "claude",
            "model": "m",
            "task": "something",
            "cursor": 0,
            "steps_total": 2,
            "approval": null,
            "runs": 2,
            "cost_usd": 0.5,
            "runs_without_cost_data": 0,
            "seconds": 7,
            "rejections": 1,
            "last_run": "02-author",
            "in_progress": {
                "step": "author",
                "total": 1,
                "ready_nodes": 0,
                "no_activity": 3,
                "elements": [{
                    "name": "author",
                    "events": 2,
                    "tools": 1,
                    "errors": 0,
                    "last": "assistant",
                    "seconds": 3,
                    "ready": false,
                    "files": ["a.md"],
                    "commands": ["ls"],
                }],
            },
            "lock": { "pid": 7, "origin": "cli", "step": "review", "from": 9 },
            "interrupted": "stopped",
            "out_of_date": ["t0"],
            "changed_unix": 1700000000,
        })
    );
}

#[test]
fn dag_state_serializes_as_read_value() {
    let raw = r#"{"pending_baselines":["c"],"nodes":{"a":{"run":"01-a","state":"done","session":"s"},"b":{"state":"running"}},"retained":["b"]}"#;
    let state: DagStateView = serde_json::from_str(raw).unwrap();
    assert_eq!(
        serde_json::to_value(&state).unwrap(),
        serde_json::from_str::<Value>(raw).unwrap()
    );
    assert_eq!(
        state.nodes.get("a").unwrap().state,
        super::response::NodeState::Done
    );
    let empty = DagStateView::default();
    assert_eq!(
        serde_json::to_value(&empty).unwrap(),
        json!({ "nodes": {} })
    );
    let node = DagNode::default();
    assert_eq!(
        serde_json::to_value(node).unwrap(),
        json!({ "state": "pending" })
    );
}

fn save(root: &Path, id: &str, stage: Stage) {
    let d = orquesta_core::paths::Project::new(root).jobs().join(id);
    fs::create_dir_all(&d).unwrap();
    orquesta_store::test_support::write_to(
        &d,
        "job.yaml",
        &format!(
            "harness: claude\nmodel: m\ntask: do something\nstage: {}\nauthor_session: s\n",
            stage.name()
        ),
    );
}

fn value(root: &Path) -> Value {
    serde_json::to_value(workspace::view(root, Locale::En).unwrap()).unwrap()
}

fn old_project(root: &Path, p: &DeclaredProject) -> Value {
    let Some(path) = orquesta_engine::workspace::resolve(root, &p.root).discard(Discard::View)
    else {
        return json!({
            "id": &p.id,
            "alias": &p.id,
            "name": &p.name,
            "root": &p.root,
            "error": "cannot resolve the project path",
            "jobs": [],
            "pending": [],
            "activity": [],
            "summary": { "jobs": 0, "pending": 0, "activity": 0 },
            "modules": [],
            "notices": [],
            "preparation": { "dockerfile": false, "services": false, "baselines": false, "last_run": Value::Null, "error": Value::Null },
            "worktree": Value::Null,
            "context": [],
            "chains": [],
            "default_model": orquesta_domain::models::DEFAULT_MODEL,
        });
    };
    // E2: the id is the folder's stable one; the manifest's id is kept as the alias.
    let id = orquesta_engine::workspace::stable_id(&path).0;
    if !path.is_dir() {
        return json!({
            "id": &id,
            "alias": &p.id,
            "name": &p.name,
            "root": path.display().to_string(),
            "error": format!("the root `{}` does not exist", path.display()),
            "jobs": [],
            "pending": [],
            "activity": [],
            "summary": { "jobs": 0, "pending": 0, "activity": 0 },
            "modules": [],
            "notices": [],
            "preparation": { "dockerfile": false, "services": false, "baselines": false, "last_run": Value::Null, "error": Value::Null },
            "worktree": Value::Null,
            "context": [],
            "chains": [],
            "default_model": orquesta_domain::models::DEFAULT_MODEL,
        });
    }
    let rows = orquesta_views::rows::state(&path);
    let jobs: Vec<Value> = rows
        .iter()
        .map(|f| match f {
            Ok(f) => {
                let mut v = serde_json::to_value(RowView::from_engine(f)).unwrap();
                v["project"] = json!(&id);
                v
            }
            Err(e) => json!({ "project": &id, "error": e.to_string() }),
        })
        .collect();
    let pending = match orquesta_views::pending::pending_of(&path, &rows) {
        Ok(l) => Value::Array(
            l.iter()
                .map(|x| {
                    let mut v = serde_json::to_value(Pending::from_engine(x, Locale::En)).unwrap();
                    v["project"] = json!(&id);
                    v
                })
                .collect(),
        ),
        Err(e) => json!([{ "project": &id, "error": e.to_string() }]),
    };
    let activity = match orquesta_views::activity::activity_of(&path, &rows) {
        Ok(l) => Value::Array(
            l.iter()
                .map(|x| {
                    let mut v = serde_json::to_value(Activity::from_engine(x, Locale::En)).unwrap();
                    v["project"] = json!(&id);
                    v
                })
                .collect(),
        ),
        Err(e) => json!([{ "project": &id, "error": e.to_string() }]),
    };
    let summary = json!({
        "jobs": jobs.len(),
        "pending": pending.as_array().map_or(0, Vec::len),
        "activity": activity.as_array().map_or(0, Vec::len),
    });
    let modules: Vec<String> = jobs
        .iter()
        .filter_map(|t| t["module"].as_str())
        .map(String::from)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let preparation = match orquesta_engine::preparation::state(&path) {
        Ok(e) => json!({
            "dockerfile": e.dockerfile.is_some(),
            "services": e.services.text.is_some(),
            "baselines": e.baselines.text.is_some(),
            "last_run": e.last_run,
            "error": Value::Null,
        }),
        Err(e) => {
            json!({ "dockerfile": false, "services": false, "baselines": false, "last_run": Value::Null, "error": e.to_string() })
        }
    };
    json!({
        "id": &id,
        "alias": &p.id,
        "name": &p.name,
        "root": path.display().to_string(),
        "error": Value::Null,
        "jobs": jobs,
        "pending": pending,
        "activity": activity,
        "summary": summary,
        "modules": modules,
        "notices": orquesta_engine::baselines::notices(&path),
        "preparation": preparation,
        "worktree": Value::Null,
        "context": [],
        "chains": [],
        "default_model": orquesta_domain::models::DEFAULT_MODEL,
    })
}

fn old_workspace(root: &Path) -> Value {
    let m = orquesta_engine::workspace::read(root).unwrap();
    let active: Vec<&DeclaredProject> = m.projects.iter().filter(|p| !p.archived).collect();
    let projects: Vec<Value> = active.iter().map(|p| old_project(root, p)).collect();
    let projects_by_id: HashMap<&str, &Value> = active
        .iter()
        .zip(projects.iter())
        .map(|(p, v)| (p.id.as_str(), v))
        .collect();
    let summary = json!({
        "projects": projects.len(),
        "jobs": projects.iter().filter_map(|p| p["summary"]["jobs"].as_u64()).sum::<u64>(),
        "pending": projects.iter().filter_map(|p| p["summary"]["pending"].as_u64()).sum::<u64>(),
        "activity": projects.iter().filter_map(|p| p["summary"]["activity"].as_u64()).sum::<u64>(),
    });
    let releases: Vec<Value> = m
        .releases
        .iter()
        .map(|r| {
            let included: Vec<&Value> = r
                .projects
                .iter()
                .filter_map(|id| projects_by_id.get(id.as_str()).copied())
                .collect();
            let jobs: u64 = included
                .iter()
                .filter_map(|p| p["summary"]["jobs"].as_u64())
                .sum();
            let pending: u64 = included
                .iter()
                .filter_map(|p| p["summary"]["pending"].as_u64())
                .sum();
            let pending_gates = r.gates.iter().filter(|c| !c.done).count();
            json!({
                "name": &r.name,
                "projects": r.projects.iter().map(|id| projects_by_id.get(id.as_str()).map_or(json!(id), |p| p["id"].clone())).collect::<Vec<_>>(),
                "gates": r.gates.iter().map(|c| json!({
                    "id": &c.id,
                    "name": &c.name,
                    "done": c.done,
                })).collect::<Vec<_>>(),
                "summary": {
                    "projects": included.len(),
                    "jobs": jobs,
                    "pending": pending,
                    "pending_gates": pending_gates,
                },
                "checklist_complete": pending_gates == 0,
            })
        })
        .collect();
    json!({
        "name": &m.name,
        "root": m.root.clone().unwrap_or_else(|| root.canonicalize().unwrap_or_else(|_| root.to_path_buf()).display().to_string()),
        "context": [],
        "summary": summary,
        "projects": projects,
        "releases": releases,
    })
}

#[test]
fn workspace_aggregates_pending_jobs_and_release() {
    let d = tempfile::tempdir().unwrap();
    let payments = d.path().join("pagos");
    fs::create_dir_all(&payments).unwrap();
    let t = orquesta_core::paths::Project::new(&payments)
        .jobs()
        .join("t");
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: do something\nstage: proposal\nauthor_session: s\n",
    );
    orquesta_store::test_support::write_to(&t, "combination.yaml", "steps: []");
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: pagos, name: payments API, root: pagos}\n  - {id: portal, name: Portal, root: does-not-exist}\nreleases:\n  - name: '4.2'\n    projects: [pagos, portal]\n    gates:\n      - {id: security, name: Security review}\n",
    )
    .unwrap();
    let v = value(d.path());
    assert_eq!(v["name"], "ACME");
    assert_eq!(
        v["projects"][0]["pending"][0]["action"],
        "approve_combination"
    );
    let id = orquesta_engine::workspace::stable_id(&d.path().join("pagos")).0;
    assert_eq!(v["projects"][0]["id"], id.as_str());
    assert_eq!(v["projects"][0]["alias"], "pagos");
    assert_eq!(v["projects"][0]["pending"][0]["project"], id.as_str());
    assert_eq!(v["releases"][0]["projects"][0], id.as_str());
    assert_eq!(v["projects"][0]["summary"]["jobs"], 1);
    assert!(
        v["projects"][1]["error"]
            .as_str()
            .unwrap()
            .contains("does not exist")
    );
    assert_eq!(v["releases"][0]["summary"]["jobs"], 1);
    assert_eq!(v["releases"][0]["summary"]["pending_gates"], 1);
    assert_eq!(v["releases"][0]["checklist_complete"], false);
    assert!(
        workspace::text(d.path(), Locale::En)
            .unwrap()
            .contains("ACME · workspace")
    );
    assert!(orquesta_engine::workspace::signature(d.path()) > 0);
    assert_eq!(v, old_workspace(d.path()));
}

#[test]
fn archived_project_does_not_appear_in_view() {
    let d = tempfile::tempdir().unwrap();
    let payments = d.path().join("pagos");
    fs::create_dir_all(&payments).unwrap();
    fs::create_dir_all(&payments).unwrap();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: W\nprojects:\n  - {id: pagos, name: Payments, root: pagos, archived: true}\n",
    )
    .unwrap();
    let v = value(d.path());
    assert_eq!(v["projects"], json!([]));
    assert_eq!(v["summary"]["projects"], 0);
}

#[test]
fn red_baseline_offers_approve_with_sign_off() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    save(root, "t", Stage::Run);
    let t = orquesta_core::paths::Project::new(root).jobs().join("t");
    let last_run = orquesta_domain::baselines::Last {
        outcome: Outcome::NotMet {
            reason: orquesta_core::Text::new("the tests fail", "los tests fallan"),
            check: None,
        },
        unix: 0,
        already_red: None,
    };
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        &format!(
            "harness: claude\nmodel: m\ntask: do something\nstage: run\nauthor_session: s\nbaselines: {}\n",
            serde_json::to_string(&last_run).unwrap()
        ),
    );
    fs::create_dir_all(root.join(".orquesta")).unwrap();
    fs::write(
        root.join(".orquesta/baselines.yaml"),
        "checks:\n  - { name: x, command: 'true' }\n",
    )
    .unwrap();
    let ps = orquesta_views::pending::pending(root).unwrap();
    let p = &ps[0];
    let v = serde_json::to_value(Pending::from_engine(p, Locale::En)).unwrap();
    let approve = v["alternatives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["action"] == "approve_job")
        .unwrap();
    assert_eq!(approve["seen"], true);
    assert!(approve["command"].as_str().unwrap().contains("--seen"));
    assert!(approve["consequence"].as_str().unwrap().contains("--seen"));
}

#[test]
fn unseparated_copy_shows_error_not_original_id() {
    let d = tempfile::tempdir().unwrap();
    let original = d.path().join("original");
    let copy = d.path().join("copia");
    fs::create_dir_all(&original).unwrap();
    fs::create_dir_all(copy.join(".orquesta")).unwrap();
    orquesta_env::project::ensure(&original).unwrap();
    fs::copy(
        original.join(".orquesta/project.yaml"),
        copy.join(".orquesta/project.yaml"),
    )
    .unwrap();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: W\nprojects:\n  - {id: original, name: O, root: original}\n  - {id: copia, name: C, root: copia}\n",
    )
    .unwrap();
    let v = value(d.path());
    assert_eq!(v["projects"][0]["error"], Value::Null);
    let error = v["projects"][1]["error"].as_str().unwrap();
    assert!(error.contains("it is a copy of"), "{error}");
    assert_eq!(v["projects"][1]["jobs"], json!([]));
}

#[test]
fn worktree_shows_its_main_project_and_branch() {
    let d = tempfile::tempdir().unwrap();
    let base = d.path().canonicalize().unwrap();
    let (main, wt) = (base.join("main"), base.join("wt"));
    fs::create_dir_all(&main).unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .current_dir(&main)
                .args(["-c", "user.email=a@b", "-c", "user.name=a"])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    git(&["worktree", "add", "-q", "-b", "feature", "../wt"]);
    let main_id = orquesta_env::project::ensure(&main).unwrap();
    orquesta_env::project::ensure(&wt).unwrap();
    fs::write(
        base.join("workspace.yaml"),
        "name: W\nprojects:\n  - {id: main, name: M, root: main}\n  - {id: wt, name: T, root: wt}\n",
    )
    .unwrap();
    let v = value(&base);
    assert_eq!(v["projects"][0]["worktree"], Value::Null);
    assert_eq!(
        v["projects"][1]["worktree"],
        json!({"of": main_id, "branch": "feature"})
    );
}

#[test]
fn the_workspace_context_is_shown_resolved_and_read_by_its_projects() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("pagos")).unwrap();
    fs::write(d.path().join("AGENTS.md"), "x").unwrap();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\ncontext: [AGENTS.md]\nprojects:\n  - {id: pagos, name: payments API, root: pagos}\n",
    )
    .unwrap();
    let v = value(d.path());
    let agents = d.path().join("AGENTS.md").canonicalize().unwrap();
    assert_eq!(v["context"], json!([agents.display().to_string()]), "{v}");
}
