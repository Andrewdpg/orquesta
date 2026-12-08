//! Commands that work on a job: creating it, reviewing it, fixing it, running it and closing it.

use super::{max_cost, plan_file};
use clap::Args;

/// The cost cap that every command that launches an agent accepts.
#[derive(Args)]
pub struct CostCap {
    #[arg(
        long,
        value_parser = max_cost,
        allow_hyphen_values = true,
        overrides_with = "max_cost",
        help = "Cost cap in USD for the whole job (cumulative across launches, not per launch); it must be positive"
    )]
    pub max_cost: Option<f64>,
}

#[derive(Args)]
pub struct Seen {
    #[arg(
        long,
        overrides_with = "seen",
        help = "Marks the rejected permissions as seen"
    )]
    pub seen: bool,
}

/// Switches the job's agent for this and later steps.
#[derive(Args)]
pub struct AgentChange {
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "harness",
        help = "Changes the job's harness (claude, opencode or agy) for this and later steps"
    )]
    pub harness: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "model",
        help = "Changes the job's model for this and later steps; with a new harness and no model, the configured default"
    )]
    pub model: Option<String>,
}

#[derive(Args)]
pub struct NewJob {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        allow_hyphen_values = true,
        required_unless_present = "plan",
        help = "The task; with `--plan`, the one the agent uses to propose. Accepts `@file`"
    )]
    pub task: Option<String>,
    #[arg(
        long,
        conflicts_with = "task",
        conflicts_with_all = ["writes", "context"],
        allow_hyphen_values = true,
        overrides_with = "plan",
        help = "Leaves a proposal instead of running; accepts `@file`"
    )]
    pub plan: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["plan", "writes", "context"],
        allow_hyphen_values = true,
        overrides_with = "intent",
        help = "Leaves a proposal written from an intent template (`build`, `design`, `fix`, `investigate` or your own in .orquesta/intents/); launches nothing"
    )]
    pub intent: Option<String>,
    #[arg(
        long = "option",
        requires = "intent",
        value_delimiter = ',',
        help = "An option of the intent, such as `tdd` for `build`; repeat the flag or separate with commas"
    )]
    pub options: Vec<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "module",
        help = "Free label to group jobs"
    )]
    pub module: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "harness",
        help = "Harness that runs the step: claude, opencode or agy"
    )]
    pub harness: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "model",
        help = "The agent's model; without it, the one in the global config"
    )]
    pub model: Option<String>,
    #[arg(
        long,
        value_delimiter = ',',
        overrides_with = "writes",
        help = "Directories where the author can write, separated by commas"
    )]
    pub writes: Option<Vec<String>>,
    #[arg(
        long,
        value_delimiter = ',',
        overrides_with = "context",
        help = "Read-only files or directories, separated by commas"
    )]
    pub context: Option<Vec<String>>,
    #[arg(
        long = "scope-in",
        allow_hyphen_values = true,
        help = "Paths the job may change; repeat the flag for each one"
    )]
    pub scope_in: Vec<String>,
    #[arg(
        long = "scope-out",
        allow_hyphen_values = true,
        help = "Paths the job must not change; repeat the flag for each one"
    )]
    pub scope_out: Vec<String>,
    #[arg(
        long = "scope-context",
        allow_hyphen_values = true,
        help = "Paths the job may read but not change; repeat the flag for each one"
    )]
    pub scope_context: Vec<String>,
    #[arg(
        long,
        help = "Pause the job, with the reason, if the project has no checks to verify it with"
    )]
    pub require_verification: bool,
    #[arg(
        long,
        value_delimiter = ',',
        overrides_with = "part_of",
        help = "Jobs it is part of, separated by commas: `id` or `id@project`"
    )]
    pub part_of: Option<Vec<String>>,
    #[command(flatten)]
    pub cost: CostCap,
    #[arg(
        long,
        overrides_with = "worktree",
        help = "Creates a git worktree on this branch next to the main repo and creates the job there; the module defaults to the branch"
    )]
    pub worktree: Option<String>,
    #[arg(
        long,
        requires = "worktree",
        overrides_with = "base",
        help = "The commit a new branch starts from; without it, the main repo's HEAD"
    )]
    pub base: Option<String>,
}

#[derive(Args)]
pub struct Review {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "harness",
        help = "Harness that runs the step: claude, opencode or agy"
    )]
    pub harness: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "model",
        help = "The agent's model; without it, the one in the global config"
    )]
    pub model: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "focus",
        help = "What to look at; accepts `@file`"
    )]
    pub focus: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
    #[command(flatten)]
    pub seen: Seen,
}

#[derive(Args)]
pub struct Fix {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[command(flatten)]
    pub agent: AgentChange,
    #[arg(
        allow_hyphen_values = true,
        help = "Message for the author; by default, the findings"
    )]
    pub message: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "decision",
        help = "Decision (Q-n) that justifies the fix"
    )]
    pub decision: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
    #[command(flatten)]
    pub seen: Seen,
}

#[derive(Args)]
pub struct FollowUp {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[command(flatten)]
    pub agent: AgentChange,
    #[arg(
        allow_hyphen_values = true,
        help = "Message for the agent; by default, what the job asks for"
    )]
    pub message: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
    #[command(flatten)]
    pub seen: Seen,
}

#[derive(Args)]
pub struct CatchUp {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[command(flatten)]
    pub agent: AgentChange,
    #[command(flatten)]
    pub cost: CostCap,
    #[command(flatten)]
    pub seen: Seen,
}

#[derive(Args)]
pub struct AddStep {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(allow_hyphen_values = true, help = "The request; accepts `@file`")]
    pub request: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "harness",
        help = "Harness that runs the step: claude, opencode or agy"
    )]
    pub harness: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "model",
        help = "The agent's model; without it, the one in the global config"
    )]
    pub model: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
}

#[derive(Args)]
pub struct Module {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        allow_hyphen_values = true,
        help = "Module label; without it, the label is removed"
    )]
    pub label: Option<String>,
}

#[derive(Args)]
pub struct AdoptScope {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long = "in",
        allow_hyphen_values = true,
        help = "Paths the job may change; repeat the flag for each one"
    )]
    pub inside: Vec<String>,
    #[arg(
        long = "out",
        allow_hyphen_values = true,
        help = "Paths the job must not change; repeat the flag for each one"
    )]
    pub outside: Vec<String>,
    #[arg(
        long = "context",
        allow_hyphen_values = true,
        help = "Paths the job may read but not change; repeat the flag for each one"
    )]
    pub context: Vec<String>,
    #[arg(
        long = "question",
        allow_hyphen_values = true,
        help = "Open question (Q-n) that is out of scope; repeat the flag for each one"
    )]
    pub questions: Vec<String>,
}

#[derive(Args)]
pub struct AcceptBase {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Name of the baseline check, as in baselines.yaml"
    )]
    pub check: String,
    #[arg(long, default_value = "", help = "Why the red is accepted")]
    pub note: String,
    #[arg(long, help = "Take the acceptance back: the check is judged again")]
    pub revoke: bool,
}

#[derive(Args)]
pub struct Rounds {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        value_parser = clap::value_parser!(u32).range(1..),
        help = "How many more reviews to allow"
    )]
    pub more: u32,
    #[arg(long, default_value = "", help = "Why more reviews are allowed")]
    pub note: String,
}

#[derive(Args)]
pub struct ScopeAck {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long = "step",
        required = true,
        allow_hyphen_values = true,
        help = "Step whose report is kept as it is; repeat the flag for each one"
    )]
    pub steps: Vec<String>,
}

#[derive(Args)]
pub struct Scope {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long = "in",
        allow_hyphen_values = true,
        help = "Paths the job may change; repeat the flag for each one"
    )]
    pub inside: Vec<String>,
    #[arg(
        long = "out",
        allow_hyphen_values = true,
        help = "Paths the job must not change; repeat the flag for each one"
    )]
    pub outside: Vec<String>,
    #[arg(
        long = "context",
        allow_hyphen_values = true,
        help = "Paths the job may read but not change; repeat the flag for each one"
    )]
    pub context: Vec<String>,
}

#[derive(Args)]
pub struct Link {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        required = true,
        value_delimiter = ',',
        overrides_with = "part_of",
        help = "Jobs it is part of, separated by commas: `id` or `id@project`"
    )]
    pub part_of: Vec<String>,
    #[arg(
        long,
        help = "Keep as is: the already linked origins take their current approval as seen, without running anything"
    )]
    pub keep_base: bool,
}

#[derive(Args)]
pub struct Edit {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        value_parser = plan_file,
        allow_hyphen_values = true,
        help = "`@file` with the plan; without it, $EDITOR opens"
    )]
    pub file: Option<String>,
}

#[derive(Args)]
pub struct Propose {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        value_parser = plan_file,
        allow_hyphen_values = true,
        help = "`@file` with the combination"
    )]
    pub file: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "module",
        help = "Free label to group jobs"
    )]
    pub module: Option<String>,
}

#[derive(Args)]
pub struct Approve {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[command(flatten)]
    pub seen: Seen,
    #[arg(
        long,
        help = "Confirms the plan's models that the policy asks to confirm"
    )]
    pub confirm_models: bool,
}

#[derive(Args)]
pub struct Reject {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(allow_hyphen_values = true, help = "Reason for the rejection")]
    pub reason: String,
}

#[derive(Args)]
pub struct RunJob {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "parallel",
        help = "How many agents run at once"
    )]
    pub parallel: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
}

#[derive(Args)]
pub struct CheckBaselines {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
}

#[derive(Args)]
pub struct Changes {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
}

#[derive(Args)]
pub struct Pause {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "reason",
        help = "Reason for the pause"
    )]
    pub reason: Option<String>,
}

#[derive(Args)]
pub struct Resume {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "parallel",
        help = "How many agents run at once"
    )]
    pub parallel: Option<String>,
    #[command(flatten)]
    pub cost: CostCap,
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
}

#[derive(Args)]
pub struct Close {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
}

#[derive(Args)]
pub struct Chain {
    #[arg(help = "Template in .orquesta/chains/ (its file name without .yaml)")]
    pub template: String,
    #[arg(
        allow_hyphen_values = true,
        help = "What the journey is for: it goes where the template says `{task}`. Accepts `@file`"
    )]
    pub task: String,
    #[arg(
        long,
        help = "Prefix of the jobs' ids, <name>-<job>; without it, one is made from the task"
    )]
    pub name: Option<String>,
    #[arg(long, help = "A label to group the jobs by; it links nothing")]
    pub module: Option<String>,
    #[arg(
        long,
        conflicts_with = "worktree",
        help = "A job of this project the journey continues: its first job starts from it"
    )]
    pub after: Option<String>,
    #[arg(
        long,
        help = "Create a git worktree named after the journey and the jobs in it"
    )]
    pub worktree: bool,
    #[arg(long, help = "Agent harness for the jobs; default from the config")]
    pub harness: Option<String>,
    #[arg(long, help = "Model for the jobs; default from the config")]
    pub model: Option<String>,
}

#[derive(Args)]
pub struct Reopen {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
    #[arg(long, default_value = "", help = "Why it is reopened")]
    pub reason: String,
}

#[derive(Args)]
pub struct Open {
    #[arg(allow_hyphen_values = true, help = "Job identifier")]
    pub job: String,
}

#[derive(Args)]
pub struct State {
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "workspace",
        help = "Directory with a workspace.yaml: shows the jobs of every project it declares, from any folder"
    )]
    pub workspace: Option<String>,
}

#[derive(Args)]
pub struct Activity {
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
}

#[derive(Args)]
pub struct Verdict {
    #[arg(allow_hyphen_values = true, help = "File with the verdict")]
    pub path: String,
}

#[derive(Args)]
pub struct Shape {
    #[arg(allow_hyphen_values = true, help = "Template that defines the shape")]
    pub template: String,
    #[arg(allow_hyphen_values = true, help = "Deliverable to check")]
    pub deliverable: String,
}
