use super::operation::Operation;
use orquesta_core::JobId;
use orquesta_domain::check::Check;
use orquesta_domain::harness::Harness;
use orquesta_domain::job::Job;
use orquesta_domain::structure::{Diagrams, Structure};
use orquesta_env::check::Failure;
use orquesta_env::container::Mounts;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

mod messages;

pub struct Row {
    pub id: JobId,
    pub job: Job,
    pub runs: usize,
    pub cost_usd: f64,
    pub seconds: u64,
    pub no_cost_data: usize,
    /// From the last run: this is what halts the next step.
    pub rejections: usize,
    /// Name of the last run (`NN-paso`).
    pub last_run: Option<String>,
    /// The step the approved plan is at: the gate it is waiting on, or the first one missing. It is
    /// derived from the progress (0 without a readable approved plan).
    pub cursor: usize,
    /// How many steps the approved plan has (0 without a readable approved plan).
    pub steps_total: usize,
    /// The fan-out progress at the cursor, if there is one. It is derived from the logs: there is no
    /// progress file that could fall out of sync.
    pub in_progress: Option<InProgress>,
    /// The task's live lock, if an agent is running it from the CLI or the UI.
    pub lock: Option<Lock>,
    /// Reason for the last interruption requested from the UI, if still in effect. The next `run`
    /// clears it; it is not an engine stage.
    pub interrupted: Option<String>,
    /// The direct origins approved again since the job took them (`links::changed_origins`): its
    /// base is out of date. Empty for a closed job or one without origins.
    pub out_of_date: Vec<String>,
    /// Unix seconds of the newest file the job's folder holds (`job.yaml`, logs, artifacts): when
    /// it last changed. 0 if the folder cannot be read.
    pub changed_unix: u64,
}

/// The lock of a job that has an agent in progress. It lives in the engine so the CLI and the UI
/// share the same guarantee, without either one having to know about the other.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Lock {
    pub pid: u32,
    pub origin: String,
    pub step: Operation,
    pub from: u64,
}

/// Progress of a fan-out step (divergence or research) that may be running.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct InProgress {
    pub step: String,
    /// How many items the step declares: approaches, or areas to research from the approved map.
    pub total: usize,
    /// How many of those items already have their `hecho-` mark.
    pub ready_nodes: usize,
    /// Seconds since the last write to any of its logs; `None` if none has started yet
    /// (not the same as "active 0s ago").
    pub no_activity: Option<u64>,
    /// One element for each one that has a log; declared ones that have not started yet do not appear.
    pub elements: Vec<Element>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "InProgressElement"))]
pub struct Element {
    pub name: String,
    pub events: usize,
    pub tools: usize,
    pub errors: usize,
    pub last: String,
    pub seconds: u64,
    pub ready: bool,
    /// Files the agent wrote or edited, relative to the root when possible.
    pub files: Vec<String>,
    /// Shell commands, each on one line.
    pub commands: Vec<String>,
}

/// Why the approved combination no longer works.
#[derive(Debug)]
pub enum CombinationChanged {
    Changed { id: String },
    Absent { id: String },
    Unreadable { id: String },
}

/// Why a pause or a stop was requested.
#[derive(Debug)]
pub enum PauseCause {
    Judge {
        id: String,
        step: String,
        stopped: bool,
    },
    FanOut {
        id: String,
        step: String,
        done_count: usize,
        total: usize,
        stopped: bool,
    },
    NodesInFlight {
        id: String,
        stopped: bool,
    },
}

/// Which question cut the step, or which decisions are holding it back.
#[derive(Debug)]
pub enum QuestionCause {
    Cut {
        id: String,
        step: String,
        names: String,
        text: String,
    },
    Waiting {
        ids: String,
        retained: Vec<String>,
    },
}

/// The step that was about to launch, as the person names it (not the log's name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    Review,
    Fix,
    FollowUp,
    Proposal,
    Author,
    Step(String),
}

/// Why a job ran out of review rounds, decided by the engine from the last review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoundsCause {
    /// Every finding of the last review is about files an approved origin wrote: this job's author
    /// cannot apply them; the origin has to be reopened.
    Blocked { origin: String, files: Vec<String> },
    /// The author can apply the findings; the limit is just reached.
    Plain,
}

/// A gate that halted the run, with the data that explains why.
#[derive(Debug)]
pub enum Gate {
    QuestionsWithoutSession {
        name: String,
        id: String,
        error: Box<crate::Error>,
    },
    QuestionsStillBad {
        name: String,
        id: String,
        error: Box<crate::Error>,
    },
    ProducesMissing {
        step: String,
        id: String,
        path: String,
    },
    Baselines {
        failure: BaselineFailure,
    },
    PermissionsRejected {
        name: String,
        id: String,
        count: usize,
        detail: Vec<String>,
    },
    DivergenceVariants {
        step: String,
        id: String,
        variants: Vec<String>,
        path: PathBuf,
    },
    Parallel {
        halts: Vec<Stoppage>,
    },
    ApprovedMapBad {
        path: PathBuf,
        error: Box<orquesta_domain::Error>,
    },
    // `errors` is evidence, not prose: the same English lines the agent gets in its retry prompt.
    OldResearch {
        name: String,
        id: String,
        errors: Vec<String>,
    },
    ResearchWithoutArea {
        name: String,
        id: String,
        areas: Vec<String>,
        root: String,
    },
    /// The job finished the reviews it is allowed: a person decides what comes next.
    Rounds {
        id: String,
        done: u32,
        allowed: u32,
        cause: RoundsCause,
    },
    /// Every open finding is about files an approved origin wrote: reopen it, then catch up.
    FindingsOfOrigin {
        id: String,
        origin: String,
        files: Vec<String>,
    },
    /// The author changed nothing in its last two steps: a review would repeat the same findings.
    Unchanged {
        id: String,
        steps: Vec<String>,
    },
    /// `needs.yaml` does not have the shape: the agent can fix it by running the step again.
    NeedsInvalid {
        id: String,
        step: String,
        problems: Vec<String>,
    },
    /// The step asked for something the environment lacks; the proposal waits for a person.
    NeedsEnvironment {
        id: String,
        step: String,
        proposal: String,
        names: Vec<String>,
    },
    /// Too many questions wait for a person: no step that can raise more starts until some are decided.
    OpenQuestions {
        id: String,
        open: usize,
        limit: usize,
        step: Which,
    },
    CostCap {
        id: String,
        spent: f64,
        cap: f64,
        step: Which,
        no_data: usize,
    },
    NoteWithoutSession {
        name: String,
        id: String,
        path: String,
    },
    NoteMissing {
        name: String,
        id: String,
        path: String,
    },
    MutationUnchanged {
        name: String,
        deleted_files: Vec<String>,
    },
    // `errors` is evidence, not prose: the same English lines the agent gets in its retry prompt.
    DeliverableNotMet {
        path: PathBuf,
        errors: Vec<String>,
    },
    ShapeWithoutSession {
        name: String,
        id: String,
        error: Box<crate::Error>,
    },
    ShapeStillBad {
        name: String,
        id: String,
        error: Box<crate::Error>,
    },
}

/// The baselines failure: the typed one when they were just measured, or the persisted reason when
/// the last result is reused without running them again.
#[derive(Debug)]
pub enum BaselineFailure {
    Measured(Box<Failure>),
    Remembered { reason: orquesta_core::Text },
}

/// An environment that is missing and halts the run without being a failure of the author's code.
#[derive(Debug)]
pub enum Environment {
    Baselines { failure: BaselineFailure },
}

/// Why a run stopped without failing. Whoever calls orquesta (a person or an agent)
/// decides differently in each case: a gate asks to look at the evidence; a pause, to resume.
#[derive(Debug)]
pub enum Stoppage {
    /// A check did not give the expected result, with the check's typed failure.
    Check(Box<Failure>),
    /// A check did not give the expected result, or the output did not have the requested shape.
    Gate(Gate),
    /// The approved combination was edited: it must be approved again.
    CombinationChanged(Box<CombinationChanged>),
    /// Reached an approval step: a person has to approve the output before continuing.
    Wait {
        id: String,
        step: String,
        approves: String,
        output: PathBuf,
    },
    /// A person requested a pause: nothing new is launched and what was done is kept.
    Pause(Box<PauseCause>),
    /// The step was cut because the agent asked a question that changes the underlying model.
    Question(Box<QuestionCause>),
    /// The agent stopped writing to its log during the cap: the step and its container were stopped.
    NoActivity {
        id: String,
        step: String,
        minutes: u64,
    },
    /// The agent used more tools than the step's cap: the step and its container were stopped.
    /// It is the subscriptions' brake, which does not report cost in USD.
    ToolCap {
        id: String,
        step: String,
        cap: usize,
    },
    /// The declared environment is missing: it is not a failure of the author's code.
    Environment(Environment),
    /// The job's cost cap was reached before launching the step, or could not be applied before
    /// running. It keeps the typed error so its classification is preserved.
    CostCap(Box<crate::Error>),
}

/// The end of a run: it stopped without failing, or it failed.
#[derive(Debug, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.halt")]
pub enum Halt {
    #[es("{0}")]
    #[kind(Invalid)]
    Stopped(Stoppage),
    #[es("{0}")]
    #[kind(wrap)]
    Failure(Box<crate::Error>),
}

impl std::fmt::Display for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Halt::Stopped(d) => d.fmt(f),
            Halt::Failure(e) => e.fmt(f),
        }
    }
}

impl From<crate::Error> for Halt {
    fn from(e: crate::Error) -> Self {
        Halt::failure(e)
    }
}

impl Halt {
    /// The halt's class, which is stable: the CLI's exit code and the view of a finished
    /// operation use it.
    pub fn reason(&self) -> &'static str {
        match self {
            Halt::Stopped(Stoppage::Gate(_)) | Halt::Stopped(Stoppage::Check(_)) => "gate",
            Halt::Stopped(Stoppage::CombinationChanged(_)) => "combination_changed",
            Halt::Stopped(Stoppage::Wait { .. }) => "wait",
            Halt::Stopped(Stoppage::Pause(_)) => "pause",
            Halt::Stopped(Stoppage::NoActivity { .. }) => "no_activity",
            Halt::Stopped(Stoppage::ToolCap { .. }) => "tool_cap",
            Halt::Stopped(Stoppage::Question(_)) => "question",
            Halt::Stopped(Stoppage::Environment(_)) => "environment",
            Halt::Stopped(Stoppage::CostCap(_)) => "cost_cap",
            Halt::Failure(_) => "error",
        }
    }

    pub fn is_failure(&self) -> bool {
        matches!(self, Halt::Failure(_))
    }

    pub fn failure(e: impl Into<crate::Error>) -> Self {
        Halt::Failure(Box::new(e.into()))
    }

    pub fn combination_changed(cause: CombinationChanged) -> Self {
        Halt::Stopped(Stoppage::CombinationChanged(Box::new(cause)))
    }

    pub fn pause_file(cause: PauseCause) -> Self {
        Halt::Stopped(Stoppage::Pause(Box::new(cause)))
    }

    pub fn question(cause: QuestionCause) -> Self {
        Halt::Stopped(Stoppage::Question(Box::new(cause)))
    }

    pub fn cost_cap(e: crate::Error) -> Self {
        Halt::Stopped(Stoppage::CostCap(Box::new(e)))
    }
}

/// What shape the step's output has, checked by orquesta and not requested by prompt.
pub(super) enum Shape {
    Free,
    /// The review written in `file` (path relative to the root).
    ReviewOutcome {
        file: String,
    },
    /// The agent's final answer, one line for each of the `findings`.
    Answer {
        findings: usize,
    },
    /// The instrument's manifest written in `file`.
    Manifest {
        file: String,
    },
    /// The deliverable's structure written in `file`, read with the operator's formats and
    /// those of the template it says to start from.
    Structure {
        file: String,
        operator: Diagrams,
    },
    /// The map of what to research, written in `file`.
    Map {
        file: String,
    },
}

/// The deliverable a step writes, which orquesta checks when it finishes against the approved structure.
pub(super) struct Deliverable {
    /// Relative to the root.
    pub path: PathBuf,
    pub structure: Structure,
    pub diagrams: Diagrams,
}

/// A step of a job with its guarantees: what it may write, what is checked before and after,
/// and what shape its output has. Review and fix are two steps built from these same pieces.
pub(super) struct AgentStep<'a> {
    /// Log suffix: `NN-<nombre>`.
    pub name: String,
    pub harness: Harness,
    pub model: &'a str,
    pub prompt: String,
    /// The session to resume; without it, a new session. It is stored as a String so it can prepare
    /// steps while the DAG scheduler updates the author's session.
    pub resume: Option<String>,
    pub mounts: Mounts,
    pub before: Vec<Check>,
    pub after: Vec<Check>,
    pub shape: Shape,
    /// Mutation command with `{archivos}`: it runs over what this step changed.
    pub mutation: Option<String>,
    /// Paths that are not mutated even if they change (the instrument's).
    pub no_mutate: Vec<String>,
    /// Logical step under which what changed is saved, if this step saves changes.
    pub changes: Option<String>,
    pub deliverable: Option<Deliverable>,
    /// Where it must leave its handoff note, relative to the root; orquesta checks that it exists.
    pub note: Option<String>,
    /// The author's session receives the current decisions in the prompt; whoever runs it takes
    /// them as up to date in the inherited ones.
    pub receives_decisions: bool,
    /// The revision of the job's scope this step's prompt carried: recorded when it runs, so a later
    /// change shows which finished steps it affects.
    pub scope_revision: u32,
}

impl From<crate::store::Error> for Halt {
    fn from(e: crate::store::Error) -> Self {
        Halt::failure(e)
    }
}

impl From<orquesta_core::Error> for Halt {
    fn from(e: orquesta_core::Error) -> Self {
        Halt::failure(e)
    }
}

impl From<orquesta_domain::Error> for Halt {
    fn from(e: orquesta_domain::Error) -> Self {
        Halt::failure(e)
    }
}

impl From<orquesta_env::Error> for Halt {
    fn from(e: orquesta_env::Error) -> Self {
        Halt::failure(e)
    }
}
