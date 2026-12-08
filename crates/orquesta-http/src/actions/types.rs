use serde::Deserialize;
use ts_rs::TS;

/// A job from another project that the new one starts from.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct OriginRequest {
    /// The stable id of the project (`.orquesta/project.yaml`), not the alias from the manifest.
    pub project: String,
    pub job: String,
}

/// Starts a job: its id, its task and, if it asks for a plan, the shape.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct NewJobRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub task: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub module: Option<String>,
    #[serde(default)]
    pub plan: bool,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    pub part_of: Vec<OriginRequest>,
    #[serde(default)]
    pub writes: Vec<String>,
    #[serde(default)]
    pub context: Vec<String>,
    #[serde(default)]
    pub scope_inside: Vec<String>,
    #[serde(default)]
    pub scope_outside: Vec<String>,
    #[serde(default)]
    pub scope_context: Vec<String>,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
    /// The job pauses, with the reason, if the project has no baselines to verify it with.
    #[serde(default)]
    pub require_verification: bool,
    #[serde(default)]
    #[ts(optional)]
    pub intent: Option<String>, // its template writes the plan: left proposed, nothing launched
    #[serde(default)]
    pub options: Vec<String>, // the intent's options that are on (`tdd`)
}

/// Approves the plan or the work of a job.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ApproveRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    pub confirm_models: bool,
}

/// Rejects a job's proposal with a reason.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct RejectRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// Runs a job; `resume` takes the same fields and the same case.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct RunRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub parallel: Option<usize>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    #[ts(optional)]
    pub reason: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Asks for a review of the author's work.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ReviewRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub focus: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Asks the author to fix what the review or a decision found.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct FixRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub message: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub decision: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Asks the author to go on with a message.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct FollowUpRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub message: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Brings a job up to date with its project.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CatchUpRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Proposes new steps for a job.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AddStepRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub task: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Moves a job to a module, or out of any.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ModuleRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub module: Option<String>,
}

/// Sets what the job covers: paths in, out, and read-only context.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ScopeRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    pub inside: Vec<String>,
    #[serde(default)]
    pub outside: Vec<String>,
    #[serde(default)]
    pub context: Vec<String>,
}

/// Keeps the listed steps of a job as they are under the job's current scope.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ScopeAckRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    /// Names of the steps whose report is kept as it is; the ones not affected are ignored.
    #[serde(default)]
    pub steps: Vec<String>,
}

pub use super::job_requests::{AcceptBaseRequest, RoundsRequest};

/// Sets what a job covers and closes the listed questions as out of scope.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AdoptScopeRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    pub inside: Vec<String>,
    #[serde(default)]
    pub outside: Vec<String>,
    #[serde(default)]
    pub context: Vec<String>,
    /// `Q-n` ids of the job's questions to close as out of scope.
    #[serde(default)]
    pub questions: Vec<String>,
}

/// Says which jobs another one is part of.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct LinkRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    pub part_of: Vec<OriginRequest>,
    /// "Keep as is": the origins already linked take their current approval as seen, without running
    /// anything, so the job stops showing its base as out of date.
    #[serde(default)]
    pub keep_base: bool,
}

/// Checks the project's baselines for a job.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CheckRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    pub seen: bool,
}

/// Answers a question of the job's map.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct DecideRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub question: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub output: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub text: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub level: Option<String>,
}

/// Sends an agent to research a question.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ResearchRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub question: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub max_cost: Option<f64>,
}

/// Asks a job to pause.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PauseRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub reason: Option<String>,
    #[serde(default)]
    pub seen: bool,
}

/// Reopens an approved or closed job: the previous approval stays in its history.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ReopenRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// Closes a job.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CloseRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    pub seen: bool,
}

/// Asks an agent to propose the project's preparation.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PreparePropose {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub harness: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
}

/// Tests the project's preparation.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PrepareTest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
}

/// Recreates one of the project's services.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct RecreateService {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub service: Option<String>,
}
