//! The shapes consumed by the CLI and the UI. The names do not carry the `Json` suffix: they are views.

pub mod activity;
pub mod artifact;
pub mod detail;
pub mod intents;
pub mod job;
pub mod pending;
pub mod response;
pub mod run_class;
pub mod trace;
pub mod workspace;

pub use activity::{Activity, Agent};
pub use intents::{IntentOptionView, IntentStepView, IntentView};
pub use job::{OriginRef, Row};
pub use pending::{Alternative, Pending};
pub use response::{
    AddAction, ApprovalEntry, AreaFindings, Artifact, ArtifactContent, Asked, ChainCreated,
    ChainDegraded, CheckRow, CheckState, CombinationWithRequests, ControlCreated, DagNode,
    DagStateView, DecisionWithFrom, DockerBuild, DockerState, DockerStatus, Error, FileDiff,
    FindingView, Graph, JobDetail, MapEdited, NodeState, Ok, Operation, OperationCreated,
    OriginView, PendingGrowth, PlanCreated, ProjectContextSaved, ProjectCreated, ProjectFiles,
    Proposer, ProviderModels, RunDetail, RunProposer, ServerDir, ServerDirs, StepWithRequest,
    TemplateSaved, Trace, TraceEvent, WorktreeCreated,
};
pub use workspace::{
    ChainJobView, ChainView, Gate, Preparation, Project, ProjectSummary, Release, ReleaseSummary,
    Workspace, WorkspaceSummary,
};

#[cfg(test)]
mod tests;
