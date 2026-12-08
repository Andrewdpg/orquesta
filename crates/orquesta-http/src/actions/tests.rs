use super::*;
use crate::server::Server;
use orquesta_domain::job::Stage;
use orquesta_engine::job::{self};
use orquesta_owner::operation::State;
use orquesta_owner::operation::{Control, Description, Operation, OperationKind};

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use orquesta_engine::JobId;

fn id(s: &str) -> JobId {
    JobId::new(s).unwrap()
}

/// The stable id of the test project, registered: the API addresses it by this, not by the alias.
fn pid(d: &Path) -> String {
    orquesta_env::project::ensure(&d.join("acciones-pagos")).unwrap()
}

/// A JSON body written with the alias, with the stable id in its place.
fn with_pid(d: &Path, body: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(body)
        .replace(
            r#""project":"acciones-pagos""#,
            &format!(r#""project":"{}""#, pid(d)),
        )
        .into_bytes()
}

fn server() -> Arc<Server> {
    Arc::new(Server::new(8787, false, "test-token".into()))
}

fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("acciones-pagos");
    fs::create_dir_all(&root).unwrap();
    let t = orquesta_core::paths::Project::new(&root).jobs().join("A");
    fs::create_dir_all(&t).unwrap();
    orquesta_store::test_support::write_to(
        &t,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: proposal\nauthor_session: s\n",
    );
    orquesta_store::test_support::write_to(
        &t,
        "combination.yaml",
        "steps:\n  - name: instrument\n    harness: claude\n    model: m\n    session: new\n    task: tests\n    writes: [services/acciones-pagos/, .orquesta-instrument/]\n    instrument: true\n  - name: dev\n    harness: claude\n    model: m\n    session: new\n    task: dev\n    writes: [services/acciones-pagos/]\n    measures: instrument\n  - name: audit\n    harness: claude\n    model: m\n    session: new\n    task: revisar\n    shape: review\n    writes: [.orquesta-review/audit/]\n",
    );
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: acciones-pagos, name: acciones-pagos API, root: acciones-pagos}\n",
    )
    .unwrap();
    d
}

/// For what does not get to resolve the project (the verb, the description): the alias is enough.
fn action_request(action: &str) -> Action {
    request_of(action, "acciones-pagos".into())
}

fn request_of(action: &str, project: String) -> Action {
    let job = Some("A".to_string());
    match action {
        "new" => Action::NewJob(NewJobRequest {
            project,
            ..Default::default()
        }),
        "approve" => Action::Approve(ApproveRequest {
            project,
            job,
            ..Default::default()
        }),
        "reject" => Action::Reject(RejectRequest {
            project,
            job,
            ..Default::default()
        }),
        "run" => Action::RunJob(RunRequest {
            project,
            job,
            ..Default::default()
        }),
        "resume" => Action::Resume(RunRequest {
            project,
            job,
            ..Default::default()
        }),
        "review" => Action::Review(ReviewRequest {
            project,
            job,
            ..Default::default()
        }),
        "fix" => Action::Fix(FixRequest {
            project,
            job,
            ..Default::default()
        }),
        "continue" => Action::FollowUp(FollowUpRequest {
            project,
            job,
            ..Default::default()
        }),
        "catch-up" => Action::CatchUp(CatchUpRequest {
            project,
            job,
            ..Default::default()
        }),
        "add-step" => Action::AddStep(AddStepRequest {
            project,
            job,
            ..Default::default()
        }),
        other => management_request(other, project, job),
    }
}

fn management_request(action: &str, project: String, job: Option<String>) -> Action {
    match action {
        "module" => Action::Module(ModuleRequest {
            project,
            job,
            ..Default::default()
        }),
        "scope" => Action::Scope(ScopeRequest {
            project,
            job,
            ..Default::default()
        }),
        "adopt-scope" => Action::AdoptScope(AdoptScopeRequest {
            project,
            job,
            ..Default::default()
        }),
        "scope-ack" => Action::ScopeAck(ScopeAckRequest {
            project,
            job,
            ..Default::default()
        }),
        "rounds" => Action::Rounds(RoundsRequest {
            project,
            job,
            extra: 1,
            ..Default::default()
        }),
        "accept-base" => Action::AcceptBase(AcceptBaseRequest {
            project,
            job,
            ..Default::default()
        }),
        "link" => Action::Link(LinkRequest {
            project,
            job,
            ..Default::default()
        }),
        "check" => Action::CheckBaselines(CheckRequest {
            project,
            job,
            ..Default::default()
        }),
        "decide" => Action::Decide(DecideRequest {
            project,
            job,
            ..Default::default()
        }),
        "research" => Action::ResearchQuestion(ResearchRequest {
            project,
            job,
            ..Default::default()
        }),
        "pause" => Action::Pause(PauseRequest {
            project,
            job,
            ..Default::default()
        }),
        "close" => Action::Close(CloseRequest {
            project,
            job,
            ..Default::default()
        }),
        "prepare-propose" => Action::PreparePropose(PreparePropose {
            project,
            job,
            ..Default::default()
        }),
        "prepare-test" => Action::PrepareTest(PrepareTest { project, job }),
        "recreate-service" => Action::RecreateService(RecreateService {
            project,
            job,
            ..Default::default()
        }),
        other => panic!("unknown test action `{other}`"),
    }
}

/// The `Action` variant that corresponds to each wire tag. The `match` has no `_`: a new variant
/// does not compile until its tag is assigned here.
fn label_of(action: &Action) -> &'static str {
    match action {
        Action::NewJob(_) => "new",
        Action::Approve(_) => "approve",
        Action::Reject(_) => "reject",
        Action::RunJob(_) => "run",
        Action::Resume(_) => "resume",
        Action::Review(_) => "review",
        Action::Fix(_) => "fix",
        Action::FollowUp(_) => "continue",
        Action::CatchUp(_) => "catch-up",
        Action::AddStep(_) => "add-step",
        Action::Module(_) => "module",
        Action::Scope(_) => "scope",
        Action::AdoptScope(_) => "adopt-scope",
        Action::ScopeAck(_) => "scope-ack",
        Action::AcceptBase(_) => "accept-base",
        Action::Rounds(_) => "rounds",
        Action::Link(_) => "link",
        Action::CheckBaselines(_) => "check",
        Action::Decide(_) => "decide",
        Action::ResearchQuestion(_) => "research",
        Action::Pause(_) => "pause",
        Action::Close(_) => "close",
        Action::Reopen(_) => "reopen",
        Action::PreparePropose(_) => "prepare-propose",
        Action::PrepareTest(_) => "prepare-test",
        Action::RecreateService(_) => "recreate-service",
    }
}

#[test]
fn wire_label_of_each_variant_is_its_verb_name() {
    const LABELS: [&str; 26] = [
        "new",
        "approve",
        "reject",
        "run",
        "resume",
        "review",
        "fix",
        "continue",
        "catch-up",
        "add-step",
        "module",
        "scope",
        "adopt-scope",
        "scope-ack",
        "accept-base",
        "rounds",
        "link",
        "check",
        "decide",
        "research",
        "pause",
        "close",
        "reopen",
        "prepare-propose",
        "prepare-test",
        "recreate-service",
    ];
    // The list is complete: serde enumerates all valid tags when it rejects an unknown one.
    let error = serde_json::from_value::<Action>(serde_json::json!({"action": "__none__"}))
        .expect_err("an invented tag does not deserialize")
        .to_string();
    let valid: std::collections::BTreeSet<&str> = error
        .split_once("expected one of ")
        .unwrap_or_else(|| panic!("serde did not list the labels: {error}"))
        .1
        .split(", ")
        .map(|e| e.split('`').nth(1).unwrap_or(e))
        .collect();
    assert_eq!(
        valid,
        LABELS.into_iter().collect(),
        "LABELS does not cover all Action variants"
    );
    for label in LABELS {
        let json = serde_json::json!({"action": label, "project": "acciones-pagos"});
        let action: Action = serde_json::from_value(json)
            .unwrap_or_else(|e| panic!("`{label}` does not deserialize: {e}"));
        assert_eq!(
            label_of(&action),
            label,
            "the label `{label}` deserializes into another variant"
        );
        assert_eq!(
            action.name(),
            label,
            "the wire label of `{label}` diverges from Verbo::nombre_de_accion"
        );
    }
}

fn job_with_baselines(root: &Path, stage: &str, state: &str) {
    let orquesta = root.join(".orquesta");
    fs::create_dir_all(&orquesta).unwrap();
    fs::write(
        orquesta.join("baselines.yaml"),
        "checks:\n  - { name: x, command: 'true' }\n",
    )
    .unwrap();
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(root).jobs().join("A"),
        "job.yaml",
        &format!(
            "harness: claude\nmodel: m\ntask: webhooks\nstage: {stage}\nauthor_session: s\nbaselines:\n  state: {state}\n  reason: {{en: red, es: rojo}}\n  unix: 0\n"
        ),
    );
}

/// What the UI offers job `A`: its own pending action or one of the alternatives named like `action`.
fn assert_offered(root: &Path, action: &str) {
    let list = orquesta_views::pending::pending(root).unwrap();
    assert!(
        list.iter().filter(|p| p.job == "A").any(|p| {
            p.action.action_name() == action
                || p.alternatives
                    .iter()
                    .any(|a| a.action.action_name() == action)
        }),
        "`{action}` is not offered for A: {list:?}"
    );
}

#[test]
fn review_as_alternative_with_red_baselines_is_accepted() {
    let d = project();
    let root = d.path().join("acciones-pagos");
    fs::create_dir_all(&root).unwrap();
    job_with_baselines(&root, "run", "not_met");
    assert_offered(&root, "review");
}

#[test]
fn operation_progress_reads_latest_log() {
    let d = project();
    let root = d.path().join("acciones-pagos");
    fs::create_dir_all(&root).unwrap();
    let t = orquesta_core::paths::Project::new(&root).jobs().join("A");
    fs::write(
        t.join("03-proposer.jsonl"),
        "# orquesta-harness: opencode\n{\"type\":\"tool_use\",\"part\":{\"tool\":\"edit\",\"state\":{\"input\":{\"filePath\":\"combination.yaml\"}}}}\n",
    )
    .unwrap();
    let o = Operation {
        id: "op".into(),
        root,
        project: pid(d.path()),
        project_name: "Payments".into(),
        kind: OperationKind::Action(Description::from(&action_request("new"))),
        job: Some(id("A")),
        state: State::running(false, false, None),
        message: orquesta_core::Text::same("in progress"),
        error: None,
        detail: Default::default(),
        start: 0,
    };
    let p = running_progress(&o, orquesta_core::Locale::En).expect("there is a log");
    assert!(
        p.contains("03-proposer") && p.contains("1 tools") && p.contains("combination.yaml"),
        "{p}"
    );
    // The key does not carry the seconds: while the same tool runs it does not change, so the CLI prints
    // one line for it and not one per second.
    let key = super::operations::progress_key(&o).unwrap();
    assert_eq!(key, "03-proposer|1| · touched combination.yaml");
    // Why: 1 s mtime granularity.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert_eq!(super::operations::progress_key(&o).unwrap(), key);
    let mut finished = o;
    finished.state = State::done(0);
    assert!(running_progress(&finished, orquesta_core::Locale::En).is_none());
}

#[test]
fn fix_validates_message_and_review_focus() {
    let d = project();
    let s = Action::Fix(FixRequest {
        project: pid(d.path()),
        job: Some("A".into()),
        message: Some("   ".into()),
        decision: None,
        seen: false,
        max_cost: None,
        harness: None,
        model: None,
    });
    let e = launch(&server(), s).unwrap_err();
    assert!(
        e.to_string().contains("the fix message cannot be empty"),
        "{e}"
    );

    let s = Action::Review(ReviewRequest {
        project: pid(d.path()),
        job: Some("A".into()),
        harness: None,
        model: None,
        focus: Some("".into()),
        seen: false,
        max_cost: None,
    });
    let e = launch(&server(), s).unwrap_err();
    assert!(
        e.to_string().contains("the review focus cannot be empty"),
        "{e}"
    );
}

#[test]
fn preparation_operation_leases_whole_project() {
    let d = project();
    let srv = server();
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: acciones-pagos-lock, name: acciones-pagos API, root: acciones-pagos}\n",
    )
    .unwrap();
    let id = "preparation-lock-test".to_string();
    {
        let mut ops = srv.ops.take();
        ops.insert(
            id.clone(),
            Operation {
                id: id.clone(),
                root: d.path().join("acciones-pagos"),
                project: pid(d.path()),
                project_name: "Payments".into(),
                kind: OperationKind::Action(Description::from(&action_request("new"))),
                job: Some(JobId::new("A").unwrap()),
                state: State::running(false, false, None),
                message: orquesta_core::Text::same("in progress"),
                error: None,
                detail: Default::default(),
                start: 0,
            },
        );
    }
    let s = Action::RecreateService(RecreateService {
        project: pid(d.path()),
        job: None,
        service: Some("x".into()),
    });
    let r = launch(&srv, s);
    if let Ok(new) = &r {
        srv.ops.take().remove(new);
    }
    srv.ops.take().remove(&id);
    let e = r.unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("already has an action in progress"),
        "{e}"
    );
}

#[test]
fn panic_ends_operation_and_releases_project() {
    let d = tempfile::tempdir().unwrap();
    let srv = server();
    let id = "panic-test".to_string();
    srv.ops.take().insert(
        id.clone(),
        Operation {
            id: id.clone(),
            root: d.path().to_path_buf(),
            project: "pagos".into(),
            project_name: "Payments".into(),
            kind: OperationKind::Sync,
            job: None,
            state: State::running(false, false, None),
            message: orquesta_core::Text::same("in progress"),
            error: None,
            detail: Default::default(),
            start: 0,
        },
    );
    srv.ops.run_and_finish(
        &id,
        || -> Result<(orquesta_core::Text, Option<JobId>), job::Halt> {
            panic!("panics-on-purpose")
        },
    );
    let ops = srv.ops.take();
    let o = ops.get(&id).unwrap();
    assert!(!o.state.in_progress(), "{:?}", o.state);
    assert!(
        o.message
            .get(orquesta_core::Locale::En)
            .contains("panics-on-purpose"),
        "{}",
        o.message.get(orquesta_core::Locale::En)
    );
}

#[test]
fn progress_of_prepare_test_shows_phase() {
    let d = project();
    let o = Operation {
        id: "preparation-progress".into(),
        root: d.path().join("acciones-pagos"),
        project: pid(d.path()),
        project_name: "Payments".into(),
        kind: OperationKind::Action(Description::from(&action_request("prepare-test"))),
        job: None,
        state: State::running(false, false, None),
        message: orquesta_core::Text::same("building the image"),
        error: None,
        detail: Default::default(),
        start: 0,
    };
    assert_eq!(
        running_progress(&o, orquesta_core::Locale::En).as_deref(),
        Some("building the image")
    );
}

#[test]
fn prepare_action_does_not_touch_interruption_of_foreign_job() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("preparation");
    fs::create_dir_all(&root).unwrap();
    let job = orquesta_core::paths::Project::new(&root).job(&id("A"));
    fs::create_dir_all(job.dir()).unwrap();
    orquesta_store::test_support::write_old(
        &job,
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: ready\nauthor_session: s\n",
    );
    orquesta_store::test_support::edit(&job, |e| {
        e.interruptions.current = Some(orquesta_store::Interruption {
            by: "ana".into(),
            unix: 1,
            reason: "cut".into(),
        });
    });
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: preparacion, name: Preparation, root: preparacion}\n",
    )
    .unwrap();
    let s = Action::RecreateService(RecreateService {
        project: orquesta_env::project::ensure(&root).unwrap(),
        job: Some("A".into()),
        service: Some("x".into()),
    });
    launch(&server(), s).unwrap();
    assert_eq!(
        orquesta_store::read(&job)
            .unwrap()
            .interruptions
            .current
            .map(|i| i.reason)
            .as_deref(),
        Some("cut")
    );
}

#[test]
fn open_partial_does_not_hide_normal_pending() {
    let d = project();
    let root = d.path().join("acciones-pagos");
    fs::create_dir_all(&root).unwrap();
    job_with_baselines(&root, "run", "pass");
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(&root).jobs().join("A"),
        "combination.yaml",
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: dev, writes: [services/acciones-pagos/]}\n",
    );
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(&root)
            .job(&id("A"))
            .dir(),
        "decisions.yaml",
        "- id: Q-1\n  question: \"Snapshot?\"\n  level: partial\n  depends: the model\n  step: author\n  mark: open\n  unix: 1700000000\n",
    );
    assert_offered(&root, "review");
    assert_offered(&root, "decide");
}

#[test]
fn deciding_does_not_wait_for_job_to_stop() {
    // While the job runs it is not among the pending items; the request still reaches the case's own
    // rule (an empty decision) instead of being turned away for not waiting.
    let d = project();
    job_with_baselines(&d.path().join("acciones-pagos"), "run", "pass");
    let e = launch_json(
        &server(),
        &with_pid(d.path(), br#"{"project":"acciones-pagos","action":"decide","job":"A","question":"Q-1","output":"answer"}"#),
    )
    .unwrap_err();
    assert!(
        e.to_string().contains("Q-1") && e.to_string().contains("A"),
        "{e}"
    );
}

#[test]
fn decide_action_validates_output() {
    let d = project();
    let e = launch_json(
        &server(),
        &with_pid(d.path(), br#"{"project":"acciones-pagos","action":"decide","job":"A","question":"Q-1","output":"otra"}"#),
    )
    .unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("unknown output"),
        "{e}"
    );

    let e = launch_json(
        &server(),
        &with_pid(d.path(), br#"{"project":"acciones-pagos","action":"decide","job":"A","question":"Q-1","output":"answer"}"#),
    )
    .unwrap_err();
    // The rule belongs to the case: HTTP responds with the same error the engine gives when deciding.
    let case_error = orquesta_engine::decisions::error::Error::EmptyDecision {
        id: "A".into(),
        question: "Q-1".into(),
    };
    assert_eq!(e.to_string(), case_error.to_string());
}

/// A.5: `confirm_shared_tree` belongs to the launch, not to the action: it does not trip the action's
/// `deny_unknown_fields`, and the request still reaches the case's own rule. Only the writers ask.
#[test]
fn shared_tree_confirmation_is_a_launch_field() {
    let d = project();
    let e = launch_json(
        &server(),
        &with_pid(
            d.path(),
            br#"{"project":"acciones-pagos","action":"new","id":"t-v","task":"   ","confirm_shared_tree":true}"#,
        ),
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        orquesta_engine::cases::Error::EmptyTask.to_string()
    );
    assert!(request_of("run", pid(d.path())).writes_tree());
    assert!(!request_of("approve", pid(d.path())).writes_tree());
    assert!(
        !Action::NewJob(NewJobRequest {
            plan: true,
            ..Default::default()
        })
        .writes_tree()
    );
    let conflict = crate::error::Error::from(crate::error::actions::Error::SharedTree {
        jobs: "`c11`".into(),
    });
    assert_eq!(conflict.kind().http_status(), 409);
}

/// Parity with the CLI (`tests/request_rules.rs`): HTTP brings the case's rule forward and responds
/// with the same error.
#[test]
fn invalid_task_fails_with_case_error() {
    let d = project();
    let srv = server();
    let empty = launch_json(
        &srv,
        &with_pid(
            d.path(),
            br#"{"project":"acciones-pagos","action":"new","id":"t-v","task":"   "}"#,
        ),
    )
    .unwrap_err();
    assert_eq!(
        empty.to_string(),
        orquesta_engine::cases::Error::EmptyTask.to_string()
    );
    // The length of a task written in the request is bounded by the transport's body cap, not by
    // `launch` (12b-6: the CLI sends long tasks through the socket).
}

#[test]
fn new_with_plan_rejects_write_and_context() {
    let d = project();
    let srv = server();
    for body in [
        &with_pid(d.path(), br#"{"project":"acciones-pagos","action":"new","id":"t-plan","task":"x","plan":true,"writes":["docs/"]}"#),
        &with_pid(d.path(), br#"{"project":"acciones-pagos","action":"new","id":"t-plan","task":"x","plan":true,"context":["docs/"]}"#),
    ] {
        let e = launch_json(&srv, body).unwrap_err();
        assert_eq!(
            e.to_string(),
            "with plan, each step declares where it writes and what it reads: remove writes and context"
        );
    }
}

#[test]
fn resume_not_allowed_control_does_not_relaunch_operation() {
    let d = project();
    let root = d.path().join("acciones-pagos");
    fs::create_dir_all(&root).unwrap();
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(&root).jobs().join("A"),
        "job.yaml",
        "harness: claude\nmodel: m\ntask: webhooks\nstage: paused\nauthor_session: s\n",
    );
    let srv = server();
    let id = "op-audit".to_string();
    {
        let mut ops = srv.ops.take();
        ops.insert(
            id.clone(),
            Operation {
                id: id.clone(),
                root: root.clone(),
                project: pid(d.path()),
                project_name: "Payments".into(),
                kind: OperationKind::Action(Description::from(&action_request("review"))),
                job: Some(JobId::new("A").unwrap()),
                state: State::stopped(None, 0, false, false),
                message: orquesta_core::Text::same("stopped"),
                error: None,
                detail: Default::default(),
                start: 0,
            },
        );
    }
    let e = apply_control(&srv, &id, Control::Resume, None).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("cannot be resumed"),
        "{e}"
    );
    let ops = srv.ops.take();
    assert_eq!(ops.get(&id).map(|o| o.state.name()), Some("stopped"));
    assert_eq!(ops.len(), 1, "no other operation was launched");
}

#[test]
fn stopping_sync_operation_does_not_touch_disk_or_mark() {
    let d = project();
    let root = d.path().join("acciones-pagos");
    fs::create_dir_all(&root).unwrap();
    let srv = server();
    let id = "op-synchronous".to_string();
    {
        let mut ops = srv.ops.take();
        ops.insert(
            id.clone(),
            Operation {
                id: id.clone(),
                root: root.clone(),
                project: pid(d.path()),
                project_name: "Payments".into(),
                kind: OperationKind::Sync,
                job: Some(JobId::new("A").unwrap()),
                state: State::running(false, false, None),
                message: orquesta_core::Text::same("editing"),
                error: None,
                detail: Default::default(),
                start: 0,
            },
        );
    }
    let e = apply_control(&srv, &id, Control::Stop, None).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("cannot be stopped"),
        "{e}"
    );
    let ops = srv.ops.take();
    let o = ops.get(&id).unwrap();
    assert!(o.state.in_progress());
    assert!(!o.state.stop_requested());
    assert_eq!(ops.len(), 1, "no other operation was launched");
    drop(ops);
    assert!(
        !orquesta_core::paths::Project::new(&root)
            .jobs()
            .join("A/stop")
            .exists()
    );
    let job =
        orquesta_core::paths::Project::new(&root).job(&orquesta_core::JobId::new("A").unwrap());
    assert!(
        orquesta_store::read(&job)
            .unwrap()
            .interruptions
            .current
            .is_none()
    );
}

#[test]
fn operation_that_ends_well_keeps_control_request() {
    let d = project();
    let srv = server();
    let id = "op-done-with-request".to_string();
    {
        let mut ops = srv.ops.take();
        ops.insert(
            id.clone(),
            Operation {
                id: id.clone(),
                root: d.path().join("acciones-pagos"),
                project: pid(d.path()),
                project_name: "Payments".into(),
                kind: OperationKind::Action(Description::from(&action_request("run"))),
                job: Some(JobId::new("A").unwrap()),
                state: State::running(true, true, Some("by the person".into())),
                message: orquesta_core::Text::same("in progress"),
                error: None,
                detail: Default::default(),
                start: 0,
            },
        );
    }
    srv.ops
        .finish(&id, Ok((orquesta_core::Text::same("done"), None)));
    let ops = srv.ops.take();
    let o = ops.get(&id).unwrap();
    assert_eq!(o.state.name(), "done");
    assert!(o.state.pause_requested());
    assert!(o.state.stop_requested());
    assert_eq!(o.state.reason(), Some("by the person"));
    drop(ops);
    let v = serde_json::to_value(operations(&srv, orquesta_core::Locale::En)).unwrap();
    assert_eq!(v[0]["state"], "done");
    assert_eq!(v[0]["pause_requested"], true);
    assert_eq!(v[0]["stop_requested"], true);
    assert_eq!(v[0]["reason"], "by the person");
}

#[test]
fn late_control_is_noted_even_if_operation_already_finished() {
    let mut state = State::done(1);
    state.request_pause(Some("late pause".into()));
    assert!(state.pause_requested());
    assert_eq!(state.reason(), Some("late pause"));
    state.request_stop(Some("late stop".into()));
    assert!(state.stop_requested());
    assert_eq!(state.reason(), Some("late stop"));
}

#[test]
fn real_error_of_paused_operation_stays_in_reason() {
    let d = project();
    let srv = server();
    let id = "op-paused".to_string();
    {
        let mut ops = srv.ops.take();
        ops.insert(
            id.clone(),
            Operation {
                id: id.clone(),
                root: d.path().join("acciones-pagos"),
                project: pid(d.path()),
                project_name: "Payments".into(),
                kind: OperationKind::Action(Description::from(&action_request("run"))),
                job: Some(JobId::new("A").unwrap()),
                state: State::running(true, false, None),
                message: orquesta_core::Text::same("in progress"),
                error: None,
                detail: Default::default(),
                start: 0,
            },
        );
    }
    srv.ops.finish(
        &id,
        Err(orquesta_engine::job::Halt::Stopped(
            orquesta_engine::job::Stoppage::Environment(
                orquesta_engine::job::Environment::Baselines {
                    failure: orquesta_engine::job::BaselineFailure::Remembered {
                        reason: orquesta_core::Text::same("the agent was cut"),
                    },
                },
            ),
        )),
    );
    let ops = srv.ops.take();
    let o = ops.get(&id).unwrap();
    assert_eq!(o.state.name(), "paused");
    assert_eq!(o.state.reason(), Some("the agent was cut"));
    assert!(
        o.message
            .get(orquesta_core::Locale::En)
            .contains("the agent was cut"),
        "{}",
        o.message.get(orquesta_core::Locale::En)
    );
}

#[test]
fn real_error_of_stopped_operation_stays_in_reason() {
    let d = project();
    let srv = server();
    let id = "op-stopped".to_string();
    {
        let mut ops = srv.ops.take();
        ops.insert(
            id.clone(),
            Operation {
                id: id.clone(),
                root: d.path().join("acciones-pagos"),
                project: pid(d.path()),
                project_name: "Payments".into(),
                kind: OperationKind::Action(Description::from(&action_request("run"))),
                job: Some(JobId::new("A").unwrap()),
                state: State::running(false, true, None),
                message: orquesta_core::Text::same("in progress"),
                error: None,
                detail: Default::default(),
                start: 0,
            },
        );
    }
    srv.ops.finish(
        &id,
        Err(orquesta_engine::job::Halt::Stopped(
            orquesta_engine::job::Stoppage::Environment(
                orquesta_engine::job::Environment::Baselines {
                    failure: orquesta_engine::job::BaselineFailure::Remembered {
                        reason: orquesta_core::Text::same("stopped by the person"),
                    },
                },
            ),
        )),
    );
    let ops = srv.ops.take();
    let o = ops.get(&id).unwrap();
    assert_eq!(o.state.name(), "stopped");
    assert_eq!(o.state.reason(), Some("stopped by the person"));
    assert!(
        o.message
            .get(orquesta_core::Locale::En)
            .contains("stopped by the person"),
        "{}",
        o.message.get(orquesta_core::Locale::En)
    );
}

#[test]
fn recreate_service_requires_name() {
    let d = project();
    let e = launch_json(
        &server(),
        &with_pid(
            d.path(),
            br#"{"project":"acciones-pagos","action":"recreate-service"}"#,
        ),
    )
    .unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("missing service"),
        "{e}"
    );
}

#[test]
fn prepare_test_does_not_request_job() {
    let d = project();
    let s = Action::PrepareTest(PrepareTest {
        project: pid(d.path()),
        job: None,
    });
    drop(prepare(&s).unwrap());
}

#[test]
fn unknown_action_does_not_reach_launch() {
    let d = project();
    let e = launch_json(
        &server(),
        &with_pid(
            d.path(),
            br#"{"project":"acciones-pagos","action":"rm -rf"}"#,
        ),
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "unknown action `rm -rf`: the UI does not run arbitrary commands"
    );
}

#[test]
fn unknown_action_with_backticks_keeps_full_label() {
    let d = project();
    let e = launch_json(
        &server(),
        &with_pid(d.path(), br#"{"project":"acciones-pagos","action":"a`b"}"#),
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "unknown action `a`b`: the UI does not run arbitrary commands"
    );
}

#[test]
fn non_text_action_keeps_head_message() {
    let e = launch_json(&server(), br#"{"project":"acciones-pagos","action":123}"#).unwrap_err();
    assert_eq!(
        e.to_string(),
        "malformed request: invalid type: integer `123`, expected a string at line 1 column 40"
    );

    let e = launch_json(&server(), b"[]").unwrap_err();
    assert_eq!(
        e.to_string(),
        "malformed request: missing field `action` at line 1 column 2"
    );
}

#[test]
fn request_with_unknown_field_is_not_ignored() {
    let e = launch_json(
        &server(),
        br#"{"project":"acciones-pagos","action":"approve","job":"A","rm":true}"#,
    )
    .unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("malformed request"),
        "{e}"
    );
}

#[test]
fn approving_a_proposal_is_a_real_action_without_agent() {
    let d = project();
    let srv = server();
    let id = launch(&srv, request_of("approve", pid(d.path()))).unwrap();
    let mut state = String::new();
    for _ in 0..100 {
        let v = serde_json::to_value(operations(&srv, orquesta_core::Locale::En)).unwrap();
        if let Some(op) = v
            .as_array()
            .and_then(|a| a.iter().find(|o| o["id"] == id.as_str()))
        {
            state = op["state"].as_str().unwrap_or("").to_string();
            if state != "running" {
                assert_eq!(op["message"], "the combination is ready to run", "{op}");
                break;
            }
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(state, "done");
    let t =
        job::queries::load(&d.path().join("acciones-pagos"), &JobId::new("A").unwrap()).unwrap();
    assert_eq!(t.stage(), Stage::Ready);
}

/// E2: the project is named by its stable id; the manifest alias is not an id. The server has no
/// folder of its own (E3): the installation's registry resolves it.
#[test]
fn action_resolves_by_stable_id_not_alias() {
    let d = project();
    let srv = server();
    let e = launch(&srv, request_of("approve", "acciones-pagos".into())).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("does not exist"),
        "{e}"
    );
    let id = launch(&srv, request_of("approve", pid(d.path()))).unwrap();
    let o = srv.ops.take().get(&id).cloned().unwrap();
    assert_eq!(o.project, pid(d.path()));
    assert_eq!(
        o.project_name, "acciones-pagos",
        "no declared `name`, so the folder's name"
    );
}

#[test]
fn approving_a_plan_with_sensitive_models_requires_confirmation() {
    let d = project();
    // Its own id: the action tests share the global registry and must not overwrite each other.
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: acciones-pagos-confirm, name: acciones-pagos API, root: acciones-pagos}\n",
    )
    .unwrap();
    fs::create_dir_all(d.path().join("acciones-pagos/.orquesta")).unwrap();
    fs::write(
        d.path().join("acciones-pagos/.orquesta/policy.yaml"),
        "models:\n  allowed: [m, sonnet]\n  require_confirmation: [m]\n",
    )
    .unwrap();
    let mut s = Action::Approve(ApproveRequest {
        project: pid(d.path()),
        job: Some("A".into()),
        seen: false,
        confirm_models: false,
    });
    let e = launch(&server(), s.clone()).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("require confirmation"),
        "{e}"
    );
    if let Action::Approve(ApproveRequest { confirm_models, .. }) = &mut s {
        *confirm_models = true;
    }
    assert!(launch(&server(), s).is_ok());
}

#[test]
fn running_unapproved_fails_with_case_rule() {
    let d = project();
    let srv = server();
    // `A` is still proposed: the stage is validated by the case, as in the CLI (12b-6). That `run`
    // is not listed as pending is what the UI offers, not a rule of the request.
    let id = launch(&srv, request_of("run", pid(d.path()))).unwrap();
    let mut o = srv.ops.get(&id).unwrap();
    for _ in 0..200 {
        if !o.state.in_progress() {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(20));
        o = srv.ops.get(&id).unwrap();
    }
    assert_eq!(
        o.state.name(),
        "error",
        "{}",
        o.message.get(orquesta_core::Locale::En)
    );
    let t =
        job::queries::load(&d.path().join("acciones-pagos"), &JobId::new("A").unwrap()).unwrap();
    assert_eq!(t.stage(), Stage::Proposal, "the job was not touched");
}

#[test]
fn launch_new_resolves_part_of_by_project() {
    let d = project();
    let b = d.path().join("b");
    fs::create_dir_all(&b).unwrap();
    fs::create_dir_all(orquesta_core::paths::Project::new(&b).jobs().join("t1")).unwrap();
    orquesta_store::test_support::write_to(
        &orquesta_core::paths::Project::new(&b).jobs().join("t1"),
        "job.yaml",
        "harness: claude\nmodel: m\ntask: x\nstage: proposal\nauthor_session: s\n",
    );
    fs::write(
        d.path().join("workspace.yaml"),
        "name: ACME\nprojects:\n  - {id: acciones-pagos, name: Payments, root: acciones-pagos}\n  - {id: b, name: B, root: b}\n",
    )
    .unwrap();
    let root = d.path().join("acciones-pagos");
    let id_b = orquesta_env::project::ensure(&b).unwrap();
    let request = |p: &str| {
        vec![OriginRequest {
            project: p.into(),
            job: "t1".into(),
        }]
    };
    let o = resolve_origins(&root, &request(&id_b)).unwrap();
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].job, "t1");
    assert_eq!(o[0].root, fs::canonicalize(&b).unwrap().to_string_lossy());
    let e = resolve_origins(&root, &request("zzz")).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("does not exist"),
        "{e}"
    );
    // The manifest alias is not an id: it is not resolved through anyone's workspace.
    let e = resolve_origins(&root, &request("b")).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("does not exist"),
        "{e}"
    );

    // `launch` validates the origins before starting the thread.
    let s = Action::NewJob(NewJobRequest {
        project: pid(d.path()),
        id: Some("t2".into()),
        task: Some("continue".into()),
        module: None,
        plan: false,
        harness: Some("claude".into()),
        model: Some("m".into()),
        part_of: request("zzz"),
        writes: Vec::new(),
        context: Vec::new(),
        scope_inside: Vec::new(),
        scope_outside: Vec::new(),
        scope_context: Vec::new(),
        max_cost: None,
        require_verification: false,
        intent: None,
        options: Vec::new(),
    });
    let e = launch(&server(), s).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("does not exist"),
        "{e}"
    );
}

#[test]
fn launch_without_task_or_with_invalid_harness_does_not_reach_engine() {
    let d = project();
    let s = Action::NewJob(NewJobRequest {
        project: pid(d.path()),
        id: Some("task-x".into()),
        task: None,
        module: None,
        plan: false,
        harness: None,
        model: None,
        part_of: Vec::new(),
        writes: Vec::new(),
        context: Vec::new(),
        scope_inside: Vec::new(),
        scope_outside: Vec::new(),
        scope_context: Vec::new(),
        max_cost: None,
        require_verification: false,
        intent: None,
        options: Vec::new(),
    });
    let e = launch(&server(), s).unwrap_err();
    assert!(e.to_string().contains("missing task"), "{e}");

    let s = Action::NewJob(NewJobRequest {
        project: pid(d.path()),
        id: Some("task-x".into()),
        task: Some("do something".into()),
        module: None,
        plan: false,
        harness: Some("nope".into()),
        model: Some("m".into()),
        part_of: Vec::new(),
        writes: Vec::new(),
        context: Vec::new(),
        scope_inside: Vec::new(),
        scope_outside: Vec::new(),
        scope_context: Vec::new(),
        max_cost: None,
        require_verification: false,
        intent: None,
        options: Vec::new(),
    });
    let e = launch(&server(), s).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("unknown harness"),
        "{e}"
    );
}

#[test]
fn prepare_new_without_harness_or_model_does_not_reject() {
    // M7: the UI no longer rejects the action; `cases::Nuevo` resolves both from the global config
    // and, if they are not there either, fails as an operation error.
    let s = Action::NewJob(NewJobRequest {
        project: "acciones-pagos".into(),
        id: Some("task-x".into()),
        task: Some("do something".into()),
        module: None,
        plan: false,
        harness: None,
        model: None,
        part_of: Vec::new(),
        writes: Vec::new(),
        context: Vec::new(),
        scope_inside: Vec::new(),
        scope_outside: Vec::new(),
        scope_context: Vec::new(),
        max_cost: None,
        require_verification: false,
        intent: None,
        options: Vec::new(),
    });
    drop(prepare(&s).unwrap());
}

#[test]
fn missing_field_wins_over_invalid_origin() {
    let d = project();
    let s = Action::NewJob(NewJobRequest {
        project: pid(d.path()),
        id: Some("task-x".into()),
        task: None,
        module: None,
        plan: false,
        harness: None,
        model: None,
        part_of: vec![OriginRequest {
            project: "zzz".into(),
            job: "t1".into(),
        }],
        writes: Vec::new(),
        context: Vec::new(),
        scope_inside: Vec::new(),
        scope_outside: Vec::new(),
        scope_context: Vec::new(),
        max_cost: None,
        require_verification: false,
        intent: None,
        options: Vec::new(),
    });
    let e = launch(&server(), s).unwrap_err();
    assert!(e.to_string().contains("missing task"), "{e}");
}

/// 12b-3: whoever followed an operation without seeing it (the client CLI) receives the halt it ended
/// with and what the run left, to print the same and exit with the same code as in its own process.
#[test]
fn a_failed_operation_says_why_in_the_language_that_asks() {
    let d = project();
    let srv = server();
    let o = Operation {
        id: "op-failed".into(),
        root: d.path().join("acciones-pagos"),
        project: pid(d.path()),
        project_name: "Payments".into(),
        kind: OperationKind::Action(Description::from(&action_request("run"))),
        job: None,
        state: State::running(false, false, None),
        message: orquesta_core::Text::same("in progress"),
        error: None,
        detail: Default::default(),
        start: 0,
    };
    srv.ops.take().insert("op-failed".into(), o);
    srv.ops.finish(
        "op-failed",
        Err(job::Halt::failure(orquesta_engine::Error::from(
            orquesta_store::Error::JobNotFound {
                id: "x".into(),
                path: "/p/x".into(),
            },
        ))),
    );
    let said = |l| operation(&srv, "op-failed", l).unwrap().message;
    assert_eq!(
        said(orquesta_core::Locale::En),
        "job `x` does not exist (/p/x)"
    );
    assert_eq!(
        said(orquesta_core::Locale::En),
        "job `x` does not exist (/p/x)"
    );
}

#[test]
fn finished_operation_says_halt_and_what_run_left() {
    let d = project();
    let srv = server();
    let o = Operation {
        id: "op-brake".into(),
        root: d.path().join("acciones-pagos"),
        project: pid(d.path()),
        project_name: "Payments".into(),
        kind: OperationKind::Action(Description::from(&action_request("run"))),
        job: Some(id("A")),
        state: State::running(false, false, None),
        message: orquesta_core::Text::same("in progress"),
        error: None,
        detail: Default::default(),
        start: 0,
    };
    srv.ops.take().insert("op-brake".into(), o);
    let run = orquesta_domain::run::Run {
        notes: vec![orquesta_core::Text::same("kept step 1")],
        ..Default::default()
    };
    srv.ops.annotate("op-brake", |d| {
        d.run = Some(run.clone());
        d.baselines = Some(orquesta_domain::baselines::Outcome::Pass);
    });
    srv.ops.finish(
        "op-brake",
        Err(job::Halt::failure(orquesta_engine::Error::from(
            orquesta_core::Error::SourceIo {
                source: std::io::Error::other("x"),
            },
        ))),
    );
    let v = operation(&srv, "op-brake", orquesta_core::Locale::En).unwrap();
    assert_eq!(v.halt.as_deref(), Some("error"));
    assert_eq!(v.baselines, Some(orquesta_domain::baselines::Outcome::Pass));
    assert_eq!(v.run, Some(run));
}

#[test]
fn scope_action_is_the_scope_verb_and_keeps_its_paths() {
    let action: Action = serde_json::from_value(serde_json::json!({
        "action": "scope", "project": "acciones-pagos", "job": "j1",
        "inside": ["src"], "context": ["docs"]
    }))
    .expect("the scope action deserializes");
    assert_eq!(action.verb(), orquesta_domain::verb::Verb::Scope);
    let Action::Scope(r) = &action else {
        panic!("not the scope variant")
    };
    assert_eq!(r.inside, vec!["src".to_string()]);
    assert!(r.outside.is_empty());
    assert_eq!(r.context, vec!["docs".to_string()]);
    let Ok(_) = prepare(&action) else {
        panic!("a valid scope request is prepared")
    };
}

#[test]
fn adopt_scope_action_is_the_adopt_scope_verb_with_its_questions() {
    let action: Action = serde_json::from_value(serde_json::json!({
        "action": "adopt-scope", "project": "acciones-pagos", "job": "j1",
        "inside": ["src"], "questions": ["Q-3", "Q-4"]
    }))
    .expect("the adopt_scope action deserializes");
    assert_eq!(action.verb(), orquesta_domain::verb::Verb::AdoptScope);
    let Action::AdoptScope(r) = &action else {
        panic!("not the adopt_scope variant")
    };
    assert_eq!(r.questions, vec!["Q-3".to_string(), "Q-4".to_string()]);
    assert_eq!(r.inside, vec!["src".to_string()]);
    let Ok(_) = prepare(&action) else {
        panic!("a valid adopt_scope request is prepared")
    };
}

#[test]
fn scope_ack_action_is_the_scope_ack_verb_with_its_steps() {
    let action: Action = serde_json::from_value(serde_json::json!({
        "action": "scope-ack", "project": "acciones-pagos", "job": "j1",
        "steps": ["author", "review"]
    }))
    .expect("the scope_ack action deserializes");
    assert_eq!(action.verb(), orquesta_domain::verb::Verb::ScopeAck);
    let Action::ScopeAck(r) = &action else {
        panic!("not the scope_ack variant")
    };
    assert_eq!(r.steps, vec!["author".to_string(), "review".to_string()]);
    let Ok(_) = prepare(&action) else {
        panic!("a valid scope_ack request is prepared")
    };
}

#[test]
fn decide_out_of_scope_needs_no_text() {
    let action: Action = serde_json::from_value(serde_json::json!({
        "action": "decide", "project": "acciones-pagos", "job": "j1",
        "question": "Q-1", "output": "out_of_scope"
    }))
    .expect("the decide action deserializes");
    let Action::Decide(r) = &action else {
        panic!("not the decide variant")
    };
    assert_eq!(r.output.as_deref(), Some("out_of_scope"));
    let Ok(_) = prepare(&action) else {
        panic!("an out of scope decision is prepared without text")
    };
}

#[test]
fn new_job_refuses_a_scope_path_that_escapes_the_project() {
    let action = Action::NewJob(NewJobRequest {
        project: "acciones-pagos".into(),
        id: Some("t1".into()),
        task: Some("do something".into()),
        scope_inside: vec!["../outside".into()],
        ..Default::default()
    });
    let Err(_) = prepare(&action) else {
        panic!("a path outside the project must be refused before the job starts")
    };
}

/// The action the UI will use: an intent writes the plan, leaves it proposed and launches nothing;
/// options without an intent, or with a plan, do not get to the engine.
#[test]
fn an_intent_reaches_the_engine_as_a_plan_and_bad_combinations_do_not() {
    let d = project();
    let request = |id: &str, intent: Option<&str>, options: &[&str], plan: bool| {
        Action::NewJob(NewJobRequest {
            project: pid(d.path()),
            id: Some(id.into()),
            task: Some("the login drops sessions".into()),
            plan,
            harness: Some("claude".into()),
            model: Some("m".into()),
            intent: intent.map(String::from),
            options: options.iter().map(ToString::to_string).collect(),
            ..Default::default()
        })
    };
    let e = launch(&server(), request("o1", None, &["tdd"], false)).unwrap_err();
    assert!(e.to_string().contains("--intent"), "{e}");
    let e = launch(&server(), request("o2", Some("build"), &[], true)).unwrap_err();
    assert!(e.to_string().contains("intent"), "{e}");
    // An intent launches no author: it is not a writer of the tree, like a plan.
    assert!(!request("o3", Some("build"), &[], false).writes_tree());
    assert!(request("o4", None, &[], false).writes_tree());
    assert!(!d.path().join(".orquesta/jobs/o1").exists());
    assert!(!d.path().join(".orquesta/jobs/o2").exists());
}
