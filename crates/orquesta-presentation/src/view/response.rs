//! The shapes that the HTTP API returns, one per response. The contract with `ui/src/api.ts` lives
//! here: the names and the `null`s are the same ones that `json!` used to build by hand.

use super::activity::Activity;
use super::job::Row;
use super::pending::Pending;
use orquesta_domain::baselines::Last;
use orquesta_domain::combination::RawStep;
use orquesta_domain::decisions::Decision;
use orquesta_domain::models::{Audit, JsonPolicy};
use orquesta_domain::research::Map;
use orquesta_engine::changes;
use orquesta_engine::job::queries::{History, HistoryOutcome};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

/// The error response of every boundary: `{"error": "...", "code": "...", "kind": "..."}`.
/// `code` and `kind` come from the error's class (`orquesta_macros::ErrorKind`); a rejection from
/// the router that does not come from a typed error does not carry them.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Error {
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
}

impl Error {
    pub fn new(error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            code: None,
            kind: None,
        }
    }

    pub fn with_kind(error: impl Into<String>, code: &str, kind: &str) -> Self {
        Self {
            error: error.into(),
            code: Some(code.into()),
            kind: Some(kind.into()),
        }
    }
}

/// The response to a write without data: `{"ok": true}`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Ok {
    pub ok: bool,
}

/// `POST /api/projects/<id>/jobs/<job>/map`: saved, or not saved because an approved map gives these
/// areas a model the policy asks the person to confirm.
#[derive(Debug, Clone, Serialize, TS)]
pub struct MapEdited {
    pub saved: bool,
    pub confirm: Vec<String>,
}

/// `POST /api/workspaces/<wid>/projects`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectCreated {
    pub ok: bool,
    pub id: String,
}

/// `POST /api/projects/<id>/chains`: where the jobs were made and their ids, in order.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ChainCreated {
    pub ok: bool,
    /// The stable id of the project that holds them (a new worktree's, if one was made).
    pub project: String,
    pub root: String,
    pub jobs: Vec<String>,
    /// The jobs whose intent needed tests this project cannot verify, and so started as another.
    pub degraded: Vec<ChainDegraded>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ChainDegraded {
    pub job: String,
    pub asked: String,
    pub used: String,
}

/// `POST /api/projects/<id>/context`: the list as it was stored (canonical paths).
#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectContextSaved {
    pub ok: bool,
    pub paths: Vec<String>,
}

/// `POST /api/projects/<id>/ask`: what the agent answered. Nothing of it is kept.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Asked {
    pub text: String,
    pub cost_usd: f64,
    pub seconds: u64,
    /// `harness · model`, or just the model for Claude.
    pub agent: String,
    /// The files the agent opened to answer.
    pub read: Vec<String>,
}

/// `POST /api/projects/<id>/templates`: the own template that was written, validated first.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TemplateSaved {
    pub name: String,
    /// Where it lives, relative to the project.
    pub path: String,
}

/// `POST /api/projects/<id>/worktrees`: the new worktree's project.
#[derive(Debug, Clone, Serialize, TS)]
pub struct WorktreeCreated {
    pub ok: bool,
    /// The stable id of the worktree's project.
    pub id: String,
    pub root: String,
    /// How many open workspaces it was registered in; with none, no workspace shows it.
    pub workspaces: usize,
}

/// `POST /api/projects/<id>/plans`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PlanCreated {
    pub ok: bool,
    pub job: String,
}

/// `POST /api/actions`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct OperationCreated {
    pub operation: String,
}

/// The success of `POST /api/operations/<id>/control`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ControlCreated {
    pub operation: String,
    pub state: String,
}

/// `GET /api/models`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ProviderModels {
    pub harness: String,
    pub models: Vec<String>,
    pub source: String,
    pub error: Option<String>,
}

/// `GET /api/dirs`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ServerDir {
    pub name: String,
    pub path: String,
    pub git: bool,
    pub orquesta: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ServerDirs {
    pub path: String,
    pub parent: Option<String>,
    pub dirs: Vec<ServerDir>,
}

/// `GET /api/projects/<id>/files`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectFiles {
    pub files: Vec<String>,
    pub truncated: bool,
}

/// An artifact of the job.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Artifact {
    pub path: String,
    pub bytes: u64,
    pub kind: String,
    pub large: bool,
}

/// What one researched area found: its findings, each with the source it cites.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AreaFindings {
    pub area: String,
    pub findings: Vec<FindingView>,
}

/// One finding of `findings.md`. `kind` is `link`, `path`, `stakeholder` or `representative`; `source`
/// is the URL, the project path or the person's name. The quote is absent for a person.
#[derive(Debug, Clone, Serialize, TS)]
pub struct FindingView {
    pub number: usize,
    pub title: String,
    pub kind: String,
    pub source: String,
    pub quote: Option<String>,
}

/// The content of an artifact of the job.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ArtifactContent {
    pub path: String,
    pub text: String,
    pub bytes: u64,
}

/// The diff of one file over the job, or over one of its steps. `available` is false when the job has
/// no record for it (it ran before the record existed, or the record could not be read): the page
/// says so instead of showing an empty diff.
#[derive(Debug, Clone, Serialize, TS)]
pub struct FileDiff {
    pub repo: String,
    pub file: String,
    pub step: Option<String>,
    pub available: bool,
    pub diff: String,
    pub truncated: bool,
}

/// Whether Docker is ready for the agents, for the first-run screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DockerState {
    NotInstalled,
    NotRunning,
    ImageMissing,
    Building,
    Ready,
}

/// How the base image build is going (or went, the last time). `finished` is `None` while it runs or
/// before any build, `Some(false)` when it failed (the reason is the end of `tail`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct DockerBuild {
    pub running: bool,
    pub step: Option<u32>,
    pub steps: Option<u32>,
    pub tail: Vec<String>,
    pub finished: Option<bool>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DockerStatus {
    pub state: DockerState,
    pub build: DockerBuild,
}

/// The trace of a subagent.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Trace {
    pub name: String,
    pub events: Vec<TraceEvent>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TraceEvent {
    Text {
        text: String,
    },
    Tool {
        tool: String,
        summary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<bool>,
    },
}

/// The plan's graph as the review view reads it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Graph {
    pub mode: &'static str,
    pub dependencies: BTreeMap<String, Vec<String>>,
    pub waves: Vec<Vec<String>>,
    pub max_width: usize,
    pub errors: Vec<String>,
}

/// A step of the combination, with who requested it in a growth.
#[derive(Debug, Clone, Serialize, TS)]
pub struct StepWithRequest {
    #[serde(flatten)]
    #[ts(flatten)]
    pub step: RawStep,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub requested_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CombinationWithRequests {
    pub steps: Vec<StepWithRequest>,
}

/// A growth that is waiting for a person.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PendingGrowth {
    pub asked: String,
    pub why: String,
    pub steps: Vec<String>,
}

/// The provenance of the proposed plan.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Proposer {
    pub task: String,
    pub file: String,
    pub current: String,
    pub previous: Option<String>,
    pub harness: Option<String>,
    pub model: Option<String>,
    pub source: String,
    pub runs: Vec<RunProposer>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RunProposer {
    pub name: String,
    pub session: Option<String>,
    pub when: Option<u64>,
    pub cost_usd: f64,
    pub seconds: u64,
    pub closed: bool,
    pub state: String,
    pub interrupted_reason: Option<String>,
    pub prompt: Option<String>,
}

/// A run of a step.
#[derive(Debug, Clone, Serialize, TS)]
pub struct RunDetail {
    pub name: String,
    /// What the run is, as data: the UI does not read it from the name.
    pub role: super::run_class::RunRole,
    /// A retry to fix the shape of what the agent left.
    pub shape: bool,
    /// The area of a research or the approach of a divergence.
    pub subject: Option<String>,
    /// The declared plan step the run belongs to.
    pub step: Option<String>,
    pub state: String,
    pub interrupted_reason: Option<String>,
    pub closed: bool,
    pub events: usize,
    pub tools: usize,
    pub errors: usize,
    pub last: String,
    pub cost_usd: f64,
    pub session: Option<String>,
    pub seconds: u64,
    pub rejections: usize,
    pub final_text: String,
    pub prompt: Option<String>,
    pub files: Vec<String>,
    pub commands: Vec<String>,
    pub when: Option<u64>,
    pub log: String,
}

/// A decision with the job that owns an inherited question.
#[derive(Debug, Clone, Serialize, TS)]
pub struct DecisionWithFrom {
    #[serde(flatten)]
    #[ts(flatten)]
    pub decision: Decision,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub de: Option<String>,
}

/// The per-node state of the DAG as it is saved in `state.json`. The fields are in
/// alphabetical order, as the `Value` that was read from disk used to emit them.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct DagStateView {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_baselines: Vec<String>,
    #[serde(default)]
    pub nodes: BTreeMap<String, DagNode>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub retained: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct DagNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default)]
    pub state: NodeState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum NodeState {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
}

/// An operation on the rail, as the UI shows it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Operation {
    pub action: String,
    pub stop_requested: bool,
    pub state: String,
    pub end: Option<u64>,
    pub id: String,
    pub start: u64,
    pub message: String,
    pub reason: Option<String>,
    pub pause_requested: bool,
    pub progress: Option<String>,
    /// What changes when the agent does something (a new tool, another file), and not with the clock:
    /// whoever prints progress as lines prints one only when this changes.
    pub progress_key: Option<String>,
    pub project: String,
    pub project_name: String,
    pub can_stop: bool,
    pub can_pause: bool,
    pub can_resume: bool,
    pub title: String,
    pub job: Option<String>,
    /// The class of the halt that ended it (`gate`, `question`, `error`…): the CLI exit code
    /// comes from it.
    pub halt: Option<String>,
    /// The class of the error that ended it (`Kind::name`): the CLI exits with its code when the
    /// halt is a failure and not a stop.
    pub kind: Option<String>,
    /// What the case left besides the message: the run (steps, cost, baselines, notes), the
    /// baselines of a check, and the effect of a decision. With this the CLI reports just as it
    /// does in its own process.
    pub run: Option<orquesta_domain::run::Run>,
    pub baselines: Option<orquesta_domain::baselines::Outcome>,
    pub effect: Option<orquesta_domain::decisions::Effect>,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum AddAction {
    Review,
    Fix,
    FollowUp,
    Edit,
    Agent,
}

/// How one of the project's declared checks stands after the last run of the baselines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Pass,
    Red,
    /// The run stopped at an earlier red check (or never happened), so this one has no result.
    NotRun,
}

/// One declared check and its state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct CheckRow {
    pub name: String,
    pub state: CheckState,
}

/// One decision about a plan or a step's output, from the project's approvals registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ApprovalEntry {
    /// `combination` for the plan, or the name of what was approved (`output-<step>`).
    pub what: String,
    /// `as_is`, `edited` or `rejected`.
    pub outcome: String,
    pub by: String,
    pub reason: Option<String>,
    pub unix: u64,
}

/// `GET /api/projects/<id>/jobs/<trabajo>`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct JobDetail {
    pub row: Row,
    pub baselines: Option<Last>,
    /// Red checks the person accepted for this job: not judged.
    pub accepted_bases: Vec<orquesta_domain::baselines::Accepted>,
    /// Findings left open when the job was approved.
    pub observations: Vec<orquesta_domain::rounds::Observation>,
    pub combination: Option<CombinationWithRequests>,
    pub combination_file: Option<String>,
    pub combination_error: Option<String>,
    pub policy: JsonPolicy,
    pub audit: Option<Audit>,
    pub graph: Option<Graph>,
    pub dag_state: Option<DagStateView>,
    pub proposer: Proposer,
    // AddAction does not exist in the domain (verb.rs does not model purely UI actions such as
    // 'edit' and 'agent')
    #[ts(type = "Array<AddAction>")]
    pub add_actions: Vec<&'static str>,
    pub map: Option<Map>,
    pub map_path: Option<String>,
    pub map_error: Option<String>,
    /// Whether the map can be changed now: before its approval, after it with nothing running, or not.
    pub map_edit: orquesta_engine::job::MapEditing,
    /// Before approving: the areas whose agent the policy asks the person to confirm.
    pub map_confirm: Vec<String>,
    /// A fingerprint of the map that can be edited now; the edit sends it back (`expected`).
    pub map_digest: Option<String>,
    pub runs: Vec<RunDetail>,
    pub runs_total: usize,
    pub sessions_total: usize,
    pub artifacts: Vec<Artifact>,
    pub area: Option<String>,
    pub artifacts_area: Vec<Artifact>,
    /// The file with the answer of a job that answers a question, once its step wrote it.
    pub answer_path: Option<String>,
    /// How many agents a fan-out (the research of the areas) runs at once: `--parallel`, `ORQUESTA_PARALLEL`,
    /// the global config or the default. `None` if it cannot be read.
    pub parallel: Option<usize>,
    /// What each researched area found, read on every request like `artifacts_area`.
    pub findings: Vec<AreaFindings>,
    pub pending: Vec<Pending>,
    pub decisions: Vec<DecisionWithFrom>,
    pub in_discovery: Vec<String>,
    pub changes: Vec<changes::Repo>,
    pub foreign: Vec<changes::Foreign>,
    /// The jobs it starts from (`part_of`) and what its steps receive of each.
    pub origins: Vec<OriginView>,
    pub marks: Option<BTreeMap<String, Vec<(String, usize)>>>,
    pub marks_error: Option<String>,
    pub decisions_error: Option<String>,
    pub activity: Option<Activity>,
    pub growths: Vec<GrowthRecord>,
    pub pending_growth: Vec<PendingGrowth>,
    /// What the job covers: paths in, out, and read-only context.
    pub scope: orquesta_domain::scope::Scope,
    /// The done agent steps older than the current scope; empty when none, or when they cannot be read.
    pub scope_affected: Vec<String>,
    /// The project's declared checks, in order, each with its state after the last run; empty if it declares none.
    pub checks: Vec<CheckRow>,
    /// What was approved or rejected for this job, oldest first.
    pub approvals: Vec<ApprovalEntry>,
}

/// A job this one starts from, as the job page shows it: the context its steps receive read-only,
/// and whether its base is out of date.
#[derive(Debug, Clone, Serialize, TS)]
pub struct OriginView {
    pub job: String,
    /// The stable id of the origin's project: the UI sends it back to keep the base.
    pub project: String,
    pub root: String,
    /// The origin's approval time the job took.
    pub seen: Option<u64>,
    /// Approved again, with a different deliverable, since the job took it.
    pub changed: bool,
    /// False if the origin can no longer be read: the steps carry on without it.
    pub accessible: bool,
    /// The origin is halted: the job cannot be approved until it is resolved (the engine refuses it).
    pub halted: bool,
    /// What the steps receive mounted read-only (absolute paths).
    pub files: Vec<String>,
    pub deleted_files: Vec<String>,
    /// The steps whose handoff notes go into the prompt.
    pub notes: Vec<String>,
}

/// A request to grow the plan, as the history shows it. The reason it was discarded for is saved in
/// both languages: here it comes out in the one that was asked for.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(rename = "GrowthRecord")]
pub struct GrowthRecord {
    pub asked: String,
    pub why: String,
    pub steps: Vec<String>,
    pub outcome: HistoryOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub unix: u64,
}

impl GrowthRecord {
    pub fn new(h: &History, locale: orquesta_core::Locale) -> Self {
        Self {
            asked: h.asked.clone(),
            why: h.why.clone(),
            steps: h.steps.clone(),
            outcome: h.outcome,
            reason: h.reason.as_ref().map(|r| r.get(locale).to_string()),
            unix: h.unix,
        }
    }
}
