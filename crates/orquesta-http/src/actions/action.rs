use super::types::*;
use orquesta_domain::verb::Verb;
use serde::Deserialize;
use ts_rs::TS;

/// What every request names: the project (always its stable id: the server does not interpret it
/// according to where it is requested from) and, but for `new`, the job.
trait Target {
    fn project(&self) -> &str;
    fn job(&self) -> Option<&str>;
}

macro_rules! targets_a_job {
    ($($request:ty),* $(,)?) => {$(
        impl Target for $request {
            fn project(&self) -> &str {
                &self.project
            }
            fn job(&self) -> Option<&str> {
                self.job.as_deref()
            }
        }
    )*};
}

targets_a_job!(
    ApproveRequest,
    RejectRequest,
    RunRequest,
    ReviewRequest,
    FixRequest,
    FollowUpRequest,
    CatchUpRequest,
    AddStepRequest,
    ModuleRequest,
    ScopeRequest,
    AdoptScopeRequest,
    ScopeAckRequest,
    AcceptBaseRequest,
    RoundsRequest,
    LinkRequest,
    CheckRequest,
    DecideRequest,
    ResearchRequest,
    PauseRequest,
    CloseRequest,
    ReopenRequest,
    PreparePropose,
    PrepareTest,
    RecreateService,
);

impl Target for NewJobRequest {
    fn project(&self) -> &str {
        &self.project
    }
    fn job(&self) -> Option<&str> {
        None
    }
}

/// What the UI sends through `POST /api/actions`. The `action` field is the serde tag, with the same
/// values as always; each variant carries the request of that action, which has only the fields it uses.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(tag = "action")]
pub enum Action {
    #[serde(rename = "new")]
    NewJob(NewJobRequest),
    #[serde(rename = "approve")]
    Approve(ApproveRequest),
    #[serde(rename = "reject")]
    Reject(RejectRequest),
    #[serde(rename = "run")]
    RunJob(RunRequest),
    #[serde(rename = "resume")]
    Resume(RunRequest),
    #[serde(rename = "review")]
    Review(ReviewRequest),
    #[serde(rename = "fix")]
    Fix(FixRequest),
    #[serde(rename = "continue")]
    FollowUp(FollowUpRequest),
    #[serde(rename = "catch-up")]
    CatchUp(CatchUpRequest),
    #[serde(rename = "add-step")]
    AddStep(AddStepRequest),
    #[serde(rename = "module")]
    Module(ModuleRequest),
    #[serde(rename = "scope")]
    Scope(ScopeRequest),
    #[serde(rename = "adopt-scope")]
    AdoptScope(AdoptScopeRequest),
    #[serde(rename = "scope-ack")]
    ScopeAck(ScopeAckRequest),
    #[serde(rename = "accept-base")]
    AcceptBase(AcceptBaseRequest),
    #[serde(rename = "rounds")]
    Rounds(RoundsRequest),
    #[serde(rename = "link")]
    Link(LinkRequest),
    #[serde(rename = "check")]
    CheckBaselines(CheckRequest),
    #[serde(rename = "decide")]
    Decide(DecideRequest),
    #[serde(rename = "research")]
    ResearchQuestion(ResearchRequest),
    #[serde(rename = "pause")]
    Pause(PauseRequest),
    #[serde(rename = "close")]
    Close(CloseRequest),
    #[serde(rename = "reopen")]
    Reopen(ReopenRequest),
    #[serde(rename = "prepare-propose")]
    PreparePropose(PreparePropose),
    #[serde(rename = "prepare-test")]
    PrepareTest(PrepareTest),
    #[serde(rename = "recreate-service")]
    RecreateService(RecreateService),
}

impl Action {
    fn target(&self) -> &dyn Target {
        match self {
            Self::NewJob(r) => r,
            Self::Approve(r) => r,
            Self::Reject(r) => r,
            Self::RunJob(r) => r,
            Self::Resume(r) => r,
            Self::Review(r) => r,
            Self::Fix(r) => r,
            Self::FollowUp(r) => r,
            Self::CatchUp(r) => r,
            Self::AddStep(r) => r,
            Self::Module(r) => r,
            Self::Scope(r) => r,
            Self::AdoptScope(r) => r,
            Self::ScopeAck(r) => r,
            Self::AcceptBase(r) => r,
            Self::Rounds(r) => r,
            Self::Link(r) => r,
            Self::CheckBaselines(r) => r,
            Self::Decide(r) => r,
            Self::ResearchQuestion(r) => r,
            Self::Pause(r) => r,
            Self::Close(r) => r,
            Self::Reopen(r) => r,
            Self::PreparePropose(r) => r,
            Self::PrepareTest(r) => r,
            Self::RecreateService(r) => r,
        }
    }

    pub(super) fn project(&self) -> &str {
        self.target().project()
    }

    pub(super) fn job(&self) -> Option<&str> {
        self.target().job()
    }

    /// The catalog verb that corresponds to this wire action. It is exhaustive: a new variant of
    /// `Action` does not compile without deciding its verb.
    pub(super) fn verb(&self) -> Verb {
        match self {
            Self::NewJob(_) => Verb::New,
            Self::Approve(_) => Verb::Approve,
            Self::Reject(_) => Verb::Reject,
            Self::RunJob(_) => Verb::Run,
            Self::Resume(_) => Verb::Resume,
            Self::Review(_) => Verb::Review,
            Self::Fix(_) => Verb::Fix,
            Self::FollowUp(_) => Verb::Continue,
            Self::CatchUp(_) => Verb::CatchUp,
            Self::AddStep(_) => Verb::Add,
            Self::Module(_) => Verb::Module,
            Self::Scope(_) => Verb::Scope,
            Self::AdoptScope(_) => Verb::AdoptScope,
            Self::ScopeAck(_) => Verb::ScopeAck,
            Self::AcceptBase(_) => Verb::AcceptBase,
            Self::Rounds(_) => Verb::Rounds,
            Self::Link(_) => Verb::Link,
            Self::CheckBaselines(_) => Verb::Check,
            Self::Decide(r) => Verb::Decide {
                question: r.question.clone().unwrap_or_default(),
            },
            Self::ResearchQuestion(_) => Verb::Research,
            Self::Pause(_) => Verb::Pause,
            Self::Close(_) => Verb::Close,
            Self::Reopen(_) => Verb::Reopen,
            Self::PreparePropose(_) => Verb::PrepareProposal,
            Self::PrepareTest(_) => Verb::PrepareTest,
            Self::RecreateService(_) => Verb::RecreateService,
        }
    }

    pub(super) fn name(&self) -> &'static str {
        self.verb().action_name()
    }

    /// Preparation actions do not belong to a module: they occupy the whole project.
    pub(super) fn is_of_project(&self) -> bool {
        matches!(
            self,
            Self::PreparePropose(_) | Self::PrepareTest(_) | Self::RecreateService(_)
        )
    }

    pub(super) fn title(&self) -> orquesta_owner::operation::Title {
        use orquesta_core::Locale::{En, Es};
        let verb = self.verb();
        orquesta_owner::operation::Title {
            en: orquesta_presentation::cli_text::operation_title(&verb, En),
            es: orquesta_presentation::cli_text::operation_title(&verb, Es),
        }
    }

    /// The origins to resolve before launching, if the action accepts them.
    pub(super) fn origins(&self) -> Option<&[OriginRequest]> {
        match self {
            Self::NewJob(r) => Some(&r.part_of),
            Self::Link(r) => Some(&r.part_of),
            _ => None,
        }
    }

    /// Whether it launches an author that writes the project's tree: a direct `new` and the actions
    /// that run or resume a job's steps. A plan proposal (an agent's or an intent's), a review or an approval do not write it.
    pub(super) fn writes_tree(&self) -> bool {
        match self {
            Self::NewJob(r) => !r.plan && r.intent.is_none(),
            Self::RunJob(_)
            | Self::Resume(_)
            | Self::Fix(_)
            | Self::FollowUp(_)
            | Self::CatchUp(_) => true,
            _ => false,
        }
    }

    /// The model confirmation of a plan approval, when applicable.
    pub(super) fn model_confirmation(&self) -> Option<(&str, bool)> {
        match self {
            Self::Approve(ApproveRequest {
                job: Some(job),
                confirm_models,
                ..
            }) => Some((job, *confirm_models)),
            _ => None,
        }
    }

    /// The job the operation shows: in `new` it is the id to be created; preparation ones occupy the
    /// whole project.
    pub(super) fn operation_job(&self) -> Option<String> {
        if self.is_of_project() {
            return None;
        }
        match self {
            Self::NewJob(r) => r.id.clone(),
            _ => self.job().map(str::to_string),
        }
    }
}
