//! The command-line interface, declared with `clap` derive.
//!
//! `Cli` and `Command` live here. Each group of subcommands is in its own submodule and is
//! re-exported, so `crate::cli::X` still works for any type.

mod config;
mod decisions;
mod job;

pub use config::{
    Confirm, Extract, Init, InitWhat, PrepareAction, Providers, ProvidersAction, Roles,
    RolesAction, RolesImport, ServerArgs, Services, ServicesAction, Templates, TemplatesAction, Ui,
    Workspace, WorkspaceAction,
};
pub use decisions::{Decide, Decisions, Pending, ResearchQuestion};
pub use job::{
    AcceptBase, Activity, AddStep, AdoptScope, AgentChange, Approve, CatchUp, Chain, Changes,
    CheckBaselines, Close, CostCap, Edit, Fix, FollowUp, Link, Module, NewJob, Open, Pause,
    Propose, Reject, Reopen, Resume, Review, Rounds, RunJob, Scope, ScopeAck, Seen, Shape, State,
    Verdict,
};

use clap::{Parser, Subcommand};
use orquesta_core::{Discard, Discardable};

#[derive(Parser)]
#[command(
    name = "orquesta",
    about = "Runs AI coding agents on your project, with review and approval gates",
    version = concat!(env!("CARGO_PKG_VERSION"), " (", env!("ORQUESTA_GIT"), ")"),
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
    /// Runs the command in this process, without the server (also `ORQUESTA_LOCAL=1`).
    #[arg(long, global = true)]
    pub local: bool,
    /// Launches a writer even if other jobs left unapproved changes in this folder's tree.
    #[arg(long, global = true)]
    pub confirm_shared_tree: bool,
    /// Language of the messages: `en` or `es`. Without it: `language` in the config, then `LANG`,
    /// then English.
    #[arg(long, global = true, value_parser = parse_locale)]
    pub lang: Option<orquesta_core::Locale>,
}

fn parse_locale(tag: &str) -> Result<orquesta_core::Locale, String> {
    orquesta_core::Locale::parse(tag)
        .ok_or_else(|| format!("unsupported language `{tag}`: use `en` or `es`"))
}

#[derive(Subcommand)]
pub enum Command {
    /// Creates a job and launches its author.
    #[command(name = "new")]
    NewJob(Box<NewJob>),
    /// Reviews the author's output.
    Review(Review),
    /// Fixes the review findings.
    Fix(Fix),
    /// Continues with the step the job asks for.
    #[command(name = "continue")]
    FollowUp(FollowUp),
    /// Catches up with changes from its origins.
    CatchUp(CatchUp),
    /// Adds new steps to the combination.
    AddStep(AddStep),
    /// Sets or removes the module label.
    Module(Module),
    /// Sets what the job covers: paths in, out, and read-only context.
    Scope(Scope),
    /// Sets the scope and closes the listed questions as out of scope.
    AdoptScope(AdoptScope),
    /// Keeps the reports of the listed steps as they are under the current scope.
    ScopeAck(ScopeAck),
    /// Accepts the red of a baseline check for a job: it is not judged.
    AcceptBase(AcceptBase),
    /// Gives a job more reviews after it ran out of the ones it is allowed.
    Rounds(Rounds),
    /// Links a job to the other jobs it is part of.
    Link(Link),
    /// Decides an open question.
    Decide(Decide),
    /// Researches a question with an agent.
    #[command(name = "research")]
    ResearchQuestion(ResearchQuestion),
    /// Lists a job's decisions.
    Decisions(Decisions),
    /// Proposes the combination from a file.
    Propose(Propose),
    /// Edits a job's plan in your editor, or replaces it with a `@file`.
    Edit(Edit),
    /// Prepares the project environment.
    Prepare {
        #[command(subcommand)]
        action: PrepareAction,
    },
    /// Approves the combination or the output of a step.
    Approve(Approve),
    /// Rejects the output of a step.
    Reject(Reject),
    /// Runs the approved combination.
    #[command(name = "run")]
    RunJob(RunJob),
    /// Checks the job's baselines.
    #[command(name = "check")]
    CheckBaselines(CheckBaselines),
    /// Shows the changes pending commit.
    Changes(Changes),
    /// Requests a pause for a job.
    Pause(Pause),
    /// Resumes a paused job.
    Resume(Resume),
    /// Closes a job.
    Close(Close),
    /// Gives an approved or closed job back to correct it.
    Reopen(Reopen),
    /// Creates the jobs of a journey template, each with the plan of its intent and starting from the
    /// previous one. It launches nothing.
    Chain(Chain),
    /// Opens the author's session interactively, to talk to it before reviewing.
    Open(Open),
    /// Shows the state of the jobs.
    #[command(name = "status")]
    State(State),
    /// Shows what is waiting for a decision.
    Pending(Pending),
    /// Shows the steps that are running.
    Activity(Activity),
    /// Shows the workspace.
    Workspace(Workspace),
    /// Serves the workspace UI.
    Ui(Ui),
    /// The installation's server, without opening the browser. With `--background`, detached from the terminal.
    Server(ServerArgs),
    /// Lists or imports roles.
    Roles(Roles),
    /// Lists, extracts or confirms templates.
    Templates(Templates),
    /// Starts, stops or queries the services.
    Services(Services),
    /// Shows, connects, tests or disconnects the providers of each harness.
    Providers(Providers),
    /// Reads a judge's verdict.
    Verdict(Verdict),
    /// Checks the shape of a deliverable.
    Shape(Shape),
    /// Writes a harness's configuration.
    Init(Init),
    /// The project's identity (`.orquesta/project.yaml`).
    Project {
        #[command(subcommand)]
        action: ProjectAction,
    },
    /// The project's git worktrees, each a project of its own.
    Worktree {
        #[command(subcommand)]
        action: WorktreeAction,
    },
}

fn max_cost(value: &str) -> Result<f64, crate::error::Error> {
    value
        .parse::<f64>()
        .discard(Discard::NotTheShape)
        .filter(|n| orquesta_domain::job::valid_cost_cap(*n))
        .ok_or(crate::error::Error::MaxCost)
}

fn plan_file(value: &str) -> Result<String, crate::error::Error> {
    if value.starts_with('@') {
        Ok(value.to_string())
    } else {
        Err(crate::error::Error::PlanFile)
    }
}

#[derive(clap::Subcommand)]
pub enum WorktreeAction {
    /// Creates a git worktree on a branch next to the main repo, with its own project id, and adds
    /// it to the open workspaces that declare this project.
    Add {
        #[arg(help = "The branch; it is created if it does not exist")]
        branch: String,
        #[arg(
            long,
            help = "The commit a new branch starts from; without it, the main repo's HEAD"
        )]
        base: Option<String>,
    },
}

#[derive(clap::Subcommand)]
pub enum ProjectAction {
    /// This folder is a copy of another project: it gets its own id, with its own state, volume and
    /// services kept separate.
    Copy,
    /// Shows the project id.
    Id,
    /// The folders and files outside the project that every job of it may read (read-only). Without
    /// flags it lists them.
    Context {
        #[arg(long, help = "Adds a folder or file outside the project")]
        add: Vec<String>,
        #[arg(long, help = "Removes one from the list")]
        remove: Vec<String>,
    },
}
