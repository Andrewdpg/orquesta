#![expect(clippy::disallowed_methods, reason = "tests build the disk by hand")]
#![expect(
    clippy::too_many_lines,
    reason = "the 80-line limit is for production; a scenario test reads top to bottom"
)]

use orquesta_domain::baselines::Last as LastBaselines;
use orquesta_domain::check::{Check, Wait as CheckWait};
use orquesta_domain::combination::{DeclaredShape, RawStep as CombinationStep, Session};
use orquesta_domain::decisions::{
    Change as DecisionChange, Decision, Level as QuestionLevel, Mark as DecisionMark,
};
use orquesta_domain::harness::Harness;
use orquesta_domain::job::{Approval, Rejection, Stage};
use orquesta_domain::models::{
    Audit as ModelAudit, AuditedStep as StepAudit, JsonPolicy as ModelPolicy,
};
use orquesta_domain::research::{Area as MapArea, AreaAgent, Decision as MapDecision, Map};
use orquesta_engine::baselines::{BaselineCheck, Baselines};
use orquesta_engine::changes::{
    File as FileChange, Foreign, Message as MessageChange, Repo as RepoChange,
};
use orquesta_engine::job::queries::HistoryOutcome;
use orquesta_engine::job::{
    Element as InProgressElement, InProgress, Lock, Operation as LockOperation,
};
use orquesta_engine::preparation::{Piece, Proposal, Save, State};
use orquesta_env::services::{File as FileService, Service};
use orquesta_http::actions::{
    AcceptBaseRequest, Action, AddStepRequest, AdoptScopeRequest, ApproveRequest, CatchUpRequest,
    CheckRequest, CloseRequest, DecideRequest, FixRequest, FollowUpRequest, LinkRequest,
    ModuleRequest, NewJobRequest, OriginRequest, PauseRequest, PreparePropose, PrepareTest,
    RecreateService, RejectRequest, ReopenRequest, ResearchRequest, ReviewRequest, RoundsRequest,
    RunRequest, ScopeAckRequest, ScopeRequest,
};
use orquesta_http::dto::{
    AskQuestion, ChangeModule, ConnectProvider, ConnectionView, ControlRequest, CreateChain,
    CreatePlan, CreateProject, CreateWorktree, DeleteTemplate, EditDependencies, EditMap,
    EditModels, EditPlan, InitWorkspaceBody, InitializedWorkspace, LinkAction, LoginCode,
    LoginMethod, ModelPolicyBody, OpenWorkspaceBody, ProjectContextBody, Provider, ProviderTest,
    RoleModelBody, SaveTemplate, TemplateKind,
};
use orquesta_http::ui_workspace::{NewOpenedWorkspace, OpenedWorkspace, WorkspaceWithOperations};
use orquesta_owner::operation::Control;
use orquesta_presentation::view::AddAction;
use orquesta_presentation::view::JobDetail;
use orquesta_presentation::view::activity::{Activity, Agent};
use orquesta_presentation::view::job::Row as Job;
use orquesta_presentation::view::pending::{Alternative, Pending};
use orquesta_presentation::view::response::GrowthRecord as Growth;
use orquesta_presentation::view::response::{
    ApprovalEntry, AreaFindings, Artifact, ArtifactContent, Asked, ChainCreated, ChainDegraded,
    CheckRow, CheckState, CombinationWithRequests, ControlCreated, DagNode, DagStateView,
    DecisionWithFrom, DockerBuild, DockerState, DockerStatus, Error as ErrorResp, FileDiff,
    FindingView, Graph, MapEdited, NodeState, Ok as OkResp, Operation, OperationCreated,
    OriginView, PendingGrowth, PlanCreated, ProjectContextSaved, ProjectCreated, ProjectFiles,
    Proposer, ProviderModels, RunDetail, RunProposer, ServerDir, ServerDirs, StepWithRequest,
    TemplateSaved, Trace, TraceEvent, WorktreeCreated,
};
use orquesta_presentation::view::workspace::{
    ActivityView, ChainJobView, ChainView, Gate, PendingView, Preparation, Project, ProjectSummary,
    Release, ReleaseSummary, RowView, WorkspaceSummary, Worktree,
};
use orquesta_presentation::view::{IntentOptionView, IntentStepView, IntentView, OriginRef};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;
use ts_rs::TS;

fn export_type<T: TS>(cfg: &ts_rs::Config, out: &mut Vec<String>) {
    let decl = T::decl(cfg);
    out.push(format!("export {decl}\n"));
}

/// Exports all the types of the TypeScript contract into the specified directory.
fn export_all_to(target: &Path) {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let mut out = Vec::new();

    out.push(
        "// Type contract generated automatically from Rust.\n\
         // DO NOT EDIT BY HAND. To regenerate: UPDATE_TS_CONTRACT=1 cargo test -p orquesta-http --test ts_contract\n\n\
         export type JsonValue = string | number | boolean | null | Array<JsonValue> | { [key: string]: JsonValue };\n"
            .to_string(),
    );

    // Workspace and response types:
    export_type::<WorkspaceWithOperations>(&cfg, &mut out);
    export_type::<OpenedWorkspace>(&cfg, &mut out);
    export_type::<NewOpenedWorkspace>(&cfg, &mut out);
    export_type::<WorkspaceSummary>(&cfg, &mut out);
    export_type::<Project>(&cfg, &mut out);
    export_type::<ProjectSummary>(&cfg, &mut out);
    export_type::<Release>(&cfg, &mut out);
    export_type::<ChainView>(&cfg, &mut out);
    export_type::<ChainJobView>(&cfg, &mut out);
    export_type::<ChainDegraded>(&cfg, &mut out);
    export_type::<IntentView>(&cfg, &mut out);
    export_type::<OriginRef>(&cfg, &mut out);
    export_type::<IntentOptionView>(&cfg, &mut out);
    export_type::<IntentStepView>(&cfg, &mut out);
    export_type::<ReleaseSummary>(&cfg, &mut out);
    export_type::<Gate>(&cfg, &mut out);
    export_type::<Preparation>(&cfg, &mut out);
    export_type::<Worktree>(&cfg, &mut out);
    export_type::<RowView>(&cfg, &mut out);
    export_type::<PendingView>(&cfg, &mut out);
    export_type::<ActivityView>(&cfg, &mut out);

    // Job and detail:
    export_type::<Job>(&cfg, &mut out);
    export_type::<JobDetail>(&cfg, &mut out);
    export_type::<orquesta_presentation::view::run_class::RunRole>(&cfg, &mut out);
    export_type::<RunDetail>(&cfg, &mut out);
    export_type::<ApprovalEntry>(&cfg, &mut out);
    export_type::<CheckRow>(&cfg, &mut out);
    export_type::<CheckState>(&cfg, &mut out);
    export_type::<Proposer>(&cfg, &mut out);
    export_type::<RunProposer>(&cfg, &mut out);
    export_type::<DagStateView>(&cfg, &mut out);
    export_type::<DagNode>(&cfg, &mut out);
    export_type::<NodeState>(&cfg, &mut out);
    export_type::<Graph>(&cfg, &mut out);
    export_type::<CombinationWithRequests>(&cfg, &mut out);
    export_type::<StepWithRequest>(&cfg, &mut out);
    export_type::<CombinationStep>(&cfg, &mut out);
    export_type::<Harness>(&cfg, &mut out);
    export_type::<Session>(&cfg, &mut out);
    export_type::<DeclaredShape>(&cfg, &mut out);
    export_type::<Check>(&cfg, &mut out);
    export_type::<CheckWait>(&cfg, &mut out);

    // Domain and decisions:
    export_type::<Stage>(&cfg, &mut out);
    export_type::<Rejection>(&cfg, &mut out);
    export_type::<Approval>(&cfg, &mut out);
    export_type::<Lock>(&cfg, &mut out);
    export_type::<InProgress>(&cfg, &mut out);
    export_type::<LockOperation>(&cfg, &mut out);
    export_type::<InProgressElement>(&cfg, &mut out);
    export_type::<LastBaselines>(&cfg, &mut out);
    export_type::<Decision>(&cfg, &mut out);
    export_type::<DecisionWithFrom>(&cfg, &mut out);
    export_type::<DecisionChange>(&cfg, &mut out);
    export_type::<QuestionLevel>(&cfg, &mut out);
    export_type::<DecisionMark>(&cfg, &mut out);
    export_type::<ModelPolicy>(&cfg, &mut out);
    export_type::<ModelAudit>(&cfg, &mut out);
    export_type::<StepAudit>(&cfg, &mut out);
    export_type::<orquesta_domain::models::StepReason>(&cfg, &mut out);
    export_type::<orquesta_domain::models::Notice>(&cfg, &mut out);
    export_type::<AddAction>(&cfg, &mut out);
    export_type::<Map>(&cfg, &mut out);
    export_type::<MapArea>(&cfg, &mut out);
    export_type::<AreaAgent>(&cfg, &mut out);
    export_type::<MapDecision>(&cfg, &mut out);
    export_type::<RepoChange>(&cfg, &mut out);
    export_type::<FileChange>(&cfg, &mut out);
    export_type::<MessageChange>(&cfg, &mut out);
    export_type::<Foreign>(&cfg, &mut out);
    export_type::<Growth>(&cfg, &mut out);
    export_type::<HistoryOutcome>(&cfg, &mut out);
    export_type::<PendingGrowth>(&cfg, &mut out);
    export_type::<OriginView>(&cfg, &mut out);

    // Pending items and activities:
    export_type::<Pending>(&cfg, &mut out);
    export_type::<Alternative>(&cfg, &mut out);
    export_type::<Activity>(&cfg, &mut out);
    export_type::<Agent>(&cfg, &mut out);

    // Request and HTTP action DTOs:
    export_type::<Action>(&cfg, &mut out);
    export_type::<OriginRequest>(&cfg, &mut out);
    export_type::<NewJobRequest>(&cfg, &mut out);
    export_type::<ApproveRequest>(&cfg, &mut out);
    export_type::<RejectRequest>(&cfg, &mut out);
    export_type::<RunRequest>(&cfg, &mut out);
    export_type::<ReviewRequest>(&cfg, &mut out);
    export_type::<FixRequest>(&cfg, &mut out);
    export_type::<FollowUpRequest>(&cfg, &mut out);
    export_type::<CatchUpRequest>(&cfg, &mut out);
    export_type::<AddStepRequest>(&cfg, &mut out);
    export_type::<ModuleRequest>(&cfg, &mut out);
    export_type::<ScopeRequest>(&cfg, &mut out);
    export_type::<AdoptScopeRequest>(&cfg, &mut out);
    export_type::<ScopeAckRequest>(&cfg, &mut out);
    export_type::<AcceptBaseRequest>(&cfg, &mut out);
    export_type::<RoundsRequest>(&cfg, &mut out);
    export_type::<orquesta_domain::rounds::RoundRelease>(&cfg, &mut out);
    export_type::<orquesta_domain::rounds::Observation>(&cfg, &mut out);
    export_type::<orquesta_domain::scope::Scope>(&cfg, &mut out);
    export_type::<LinkRequest>(&cfg, &mut out);
    export_type::<CheckRequest>(&cfg, &mut out);
    export_type::<DecideRequest>(&cfg, &mut out);
    export_type::<ResearchRequest>(&cfg, &mut out);
    export_type::<PauseRequest>(&cfg, &mut out);
    export_type::<CloseRequest>(&cfg, &mut out);
    export_type::<ReopenRequest>(&cfg, &mut out);
    export_type::<PreparePropose>(&cfg, &mut out);
    export_type::<PrepareTest>(&cfg, &mut out);
    export_type::<RecreateService>(&cfg, &mut out);
    export_type::<Control>(&cfg, &mut out);
    export_type::<ControlRequest>(&cfg, &mut out);
    export_type::<Operation>(&cfg, &mut out);
    // What a finished operation carries (12b-3): the CLI reports with this just as in its own process.
    export_type::<orquesta_domain::run::Run>(&cfg, &mut out);
    export_type::<orquesta_domain::run::StepRun>(&cfg, &mut out);
    export_type::<orquesta_domain::baselines::Outcome>(&cfg, &mut out);
    export_type::<orquesta_domain::baselines::CheckDetail>(&cfg, &mut out);
    export_type::<orquesta_domain::baselines::Accepted>(&cfg, &mut out);
    export_type::<orquesta_domain::baselines::CheckExit>(&cfg, &mut out);
    export_type::<orquesta_domain::baselines::Notice>(&cfg, &mut out);
    export_type::<orquesta_domain::decisions::Effect>(&cfg, &mut out);
    export_type::<EditModels>(&cfg, &mut out);
    export_type::<EditDependencies>(&cfg, &mut out);
    export_type::<EditMap>(&cfg, &mut out);
    export_type::<MapEdited>(&cfg, &mut out);
    export_type::<orquesta_engine::job::MapEditing>(&cfg, &mut out);
    export_type::<OpenWorkspaceBody>(&cfg, &mut out);
    export_type::<InitWorkspaceBody>(&cfg, &mut out);
    export_type::<InitializedWorkspace>(&cfg, &mut out);
    export_type::<CreateProject>(&cfg, &mut out);
    export_type::<CreateWorktree>(&cfg, &mut out);
    export_type::<ProjectContextBody>(&cfg, &mut out);
    export_type::<ModelPolicyBody>(&cfg, &mut out);
    export_type::<RoleModelBody>(&cfg, &mut out);
    export_type::<CreateChain>(&cfg, &mut out);
    export_type::<ChainCreated>(&cfg, &mut out);
    export_type::<SaveTemplate>(&cfg, &mut out);
    export_type::<AskQuestion>(&cfg, &mut out);
    export_type::<Asked>(&cfg, &mut out);
    export_type::<DeleteTemplate>(&cfg, &mut out);
    export_type::<TemplateKind>(&cfg, &mut out);
    export_type::<TemplateSaved>(&cfg, &mut out);
    export_type::<ProjectContextSaved>(&cfg, &mut out);
    export_type::<CreatePlan>(&cfg, &mut out);
    export_type::<Provider>(&cfg, &mut out);
    export_type::<LoginMethod>(&cfg, &mut out);
    export_type::<ConnectionView>(&cfg, &mut out);
    export_type::<ConnectProvider>(&cfg, &mut out);
    export_type::<LoginCode>(&cfg, &mut out);
    export_type::<ProviderTest>(&cfg, &mut out);
    export_type::<EditPlan>(&cfg, &mut out);
    export_type::<ChangeModule>(&cfg, &mut out);
    export_type::<LinkAction>(&cfg, &mut out);
    export_type::<orquesta_env::links::Outside>(&cfg, &mut out);

    // Preparation and baselines:
    export_type::<BaselineCheck>(&cfg, &mut out);
    export_type::<Baselines>(&cfg, &mut out);
    export_type::<FileService>(&cfg, &mut out);
    export_type::<Service>(&cfg, &mut out);
    export_type::<Piece<()>>(&cfg, &mut out);
    export_type::<Proposal>(&cfg, &mut out);
    export_type::<State>(&cfg, &mut out);
    export_type::<Save>(&cfg, &mut out);

    // Auxiliary HTTP responses:
    export_type::<ErrorResp>(&cfg, &mut out);
    export_type::<OkResp>(&cfg, &mut out);
    export_type::<ProjectCreated>(&cfg, &mut out);
    export_type::<WorktreeCreated>(&cfg, &mut out);
    export_type::<PlanCreated>(&cfg, &mut out);
    export_type::<OperationCreated>(&cfg, &mut out);
    export_type::<ControlCreated>(&cfg, &mut out);
    export_type::<ProviderModels>(&cfg, &mut out);
    export_type::<ServerDir>(&cfg, &mut out);
    export_type::<ServerDirs>(&cfg, &mut out);
    export_type::<ProjectFiles>(&cfg, &mut out);
    export_type::<Artifact>(&cfg, &mut out);
    export_type::<ArtifactContent>(&cfg, &mut out);
    export_type::<AreaFindings>(&cfg, &mut out);
    export_type::<FindingView>(&cfg, &mut out);
    export_type::<FileDiff>(&cfg, &mut out);
    export_type::<DockerState>(&cfg, &mut out);
    export_type::<DockerBuild>(&cfg, &mut out);
    export_type::<DockerStatus>(&cfg, &mut out);
    export_type::<Trace>(&cfg, &mut out);
    export_type::<TraceEvent>(&cfg, &mut out);

    let content = out.join("\n");
    fs::write(target.join("index.ts"), content).unwrap();
}

fn list_files_recursive(base: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !base.exists() {
        return out;
    }
    let mut stack = vec![base.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let rel = path.strip_prefix(base).unwrap().to_path_buf();
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn verify_ts_contract_updated() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let committed_destination = repo_root.join("ui/src/api/generated");

    if std::env::var("UPDATE_TS_CONTRACT").is_ok() {
        fs::create_dir_all(&committed_destination).unwrap();
        export_all_to(&committed_destination);
        println!(
            "Tipos de TypeScript actualizados exitosamente en {}",
            committed_destination.display()
        );
        return;
    }

    let temp = tempdir().unwrap();
    export_all_to(temp.path());

    let generated = list_files_recursive(temp.path());
    let commiteados = list_files_recursive(&committed_destination);

    let mut differences = Vec::new();

    if generated != commiteados {
        differences.push(format!(
            "The list of generated files differs from the committed ones:\nGenerated: {:?}\nCommitted: {:?}",
            generated, commiteados
        ));
    }

    for rel in &generated {
        let generated_path = temp.path().join(rel);
        let committed_path = committed_destination.join(rel);
        if !committed_path.exists() {
            differences.push(format!("The committed file is missing: {:?}", rel));
            continue;
        }
        let generated_content = fs::read_to_string(&generated_path).unwrap();
        let committed_content = fs::read_to_string(&committed_path).unwrap();
        if generated_content != committed_content {
            differences.push(format!(
                "The content differs in {:?}:\n--- Generated ---\n{}\n--- Committed ---\n{}",
                rel, generated_content, committed_content
            ));
        }
    }

    assert!(
        differences.is_empty(),
        "\n====================================================================\n\
         The TypeScript types in `ui/src/api/generated/` are out of date!\n\
         To regenerate them, run:\n\n\
             UPDATE_TS_CONTRACT=1 cargo test -p orquesta-http --test ts_contract\n\n\
         Differences found:\n{}\n\
         ====================================================================\n",
        differences.join("\n\n")
    );
}
