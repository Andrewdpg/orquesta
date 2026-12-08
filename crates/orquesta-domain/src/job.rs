//! The central aggregate of a job: its stage, its approvals and rejections. It is pure data; the
//! cycle that moves it, stores it and runs it lives in `orquesta-engine`.

use crate::baselines::Last;
use crate::harness::Harness;
use crate::links::Origin;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Stage {
    Approved,
    Closed,
    /// Combination proposed, waiting for a person to approve it.
    Proposal,
    /// Combination approved and frozen, ready for `run`.
    Ready,
    /// A gate halted it: waiting for a person to look at the evidence.
    Halted,
    /// A person requested a pause: the work done so far is saved and resumes where it stopped.
    Paused,
    /// Ran all its steps: the job still needs approval.
    Run,
    /// Reached an approval step: waiting for a person to approve the output of an earlier step.
    Wait,
}

impl Stage {
    /// The plan is approved and the job has not finished: it can be reviewed, fixed or continued, and
    /// editing the plan requires approving it again.
    pub fn running(self) -> bool {
        matches!(
            self,
            Stage::Ready | Stage::Halted | Stage::Paused | Stage::Run
        )
    }

    /// The job finished (approved or closed): changing it reopens it.
    pub fn finished(self) -> bool {
        matches!(self, Stage::Approved | Stage::Closed)
    }

    /// The name used in texts; it matches what serde serializes.
    pub fn name(&self) -> &'static str {
        match self {
            Stage::Approved => "approved",
            Stage::Closed => "closed",
            Stage::Proposal => "proposal",
            Stage::Ready => "ready",
            Stage::Halted => "halted",
            Stage::Paused => "paused",
            Stage::Run => "run",
            Stage::Wait => "wait",
        }
    }
}

/// The stages a job reaches without being approved or closed: the ones set by the runner of a
/// run or by a reconciliation. `Approved` and `Closed` are not here: those are reached only through
/// [`Job::approve`] (which requires the approval) and [`Job::close`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStage {
    Proposal,
    Ready,
    Halted,
    Paused,
    Run,
    Wait,
}

impl From<RunStage> for Stage {
    fn from(e: RunStage) -> Self {
        match e {
            RunStage::Proposal => Stage::Proposal,
            RunStage::Ready => Stage::Ready,
            RunStage::Halted => Stage::Halted,
            RunStage::Paused => Stage::Paused,
            RunStage::Run => Stage::Run,
            RunStage::Wait => Stage::Wait,
        }
    }
}

impl TryFrom<Stage> for RunStage {
    type Error = Stage;

    /// An approved or closed job has no run stage: it returns the stage it has.
    fn try_from(e: Stage) -> Result<Self, Stage> {
        Ok(match e {
            Stage::Proposal => RunStage::Proposal,
            Stage::Ready => RunStage::Ready,
            Stage::Halted => RunStage::Halted,
            Stage::Paused => RunStage::Paused,
            Stage::Run => RunStage::Run,
            Stage::Wait => RunStage::Wait,
            Stage::Approved | Stage::Closed => return Err(e),
        })
    }
}

/// The parts of a job, without invariants: what the store saves and reads. A job is built
/// with [`Job::from_parts`], which validates them.
#[derive(Debug, Clone)]
pub struct JobParts {
    pub harness: Harness,
    pub model: String,
    pub task: String,
    pub max_cost: Option<f64>,
    pub self_grown: u32,
    pub stage: Stage,
    pub author_session: String,
    pub approval: Option<Approval>,
    pub previous_approvals: Vec<Approval>,
    pub module: Option<String>,
    pub scope: crate::scope::Scope,
    pub rejection: Option<Rejection>,
    pub archived: bool,
    pub baselines: Option<Last>,
    pub kind: JobKind,
    pub part_of: Vec<Origin>,
    /// The intent template the job started from; `None` for a job made by hand.
    pub intent: Option<String>,
    pub up_to_date_unix: u64,
    pub halt: Option<orquesta_core::Text>,
    pub require_verification: bool,
}

/// Parts that do not form a valid job.
#[derive(Debug, Clone, PartialEq)]
pub enum InvalidJob {
    /// `approved` or `closed` without the approval that justifies it.
    FinishedWithoutApproval {
        stage: Stage,
    },
    /// A halt reason in a stage that is not `halted`.
    HaltOutsideHalted {
        stage: Stage,
    },
    Cap(InvalidCap),
}

impl std::fmt::Display for InvalidJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FinishedWithoutApproval { stage } => {
                write!(f, "stage `{}` has no approval", stage.name())
            }
            Self::HaltOutsideHalted { stage } => {
                write!(f, "there is a halt reason at stage `{}`", stage.name())
            }
            Self::Cap(t) => write!(f, "the cost cap {} is not valid", t.value),
        }
    }
}

/// A cost cap that does not meet [`valid_cost_cap`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InvalidCap {
    pub value: f64,
}

/// A verb the job's stage does not allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerbNotAllowed {
    pub stage: Stage,
}

/// The kind of a job. It is saved as `preparation: true` so the file does not change, but in
/// the code these are two explicit kinds, not a boolean that each query interprets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum JobKind {
    #[default]
    Common,
    /// An agent proposed the project preparation. Its path is to save or discard, not to review.
    Preparation,
}

impl JobKind {
    pub fn is_preparation(self) -> bool {
        matches!(self, JobKind::Preparation)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Rejection {
    pub reason: String,
    pub unix: u64,
    /// Stage in which it was rejected: `proposal` or `wait`.
    pub stage: Stage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
}

/// A job. It has no disk format of its own: the store saves and reads it
/// (`orquesta_engine::store`), which builds it with [`Job::from_parts`] and validates its invariants.
#[derive(Debug, Clone)]
pub struct Job {
    pub harness: Harness,
    pub model: String,
    pub task: String,
    /// Cost cap of the job in USD. It is checked before launching each agent; without it there is no limit.
    /// Private: only [`Job::set_cap`] changes it, and it requires the cap rule.
    max_cost: Option<f64>,
    /// Read steps added by growth on its own. Without `max_cost`, the fourth already asks for approval.
    pub self_grown: u32,
    /// Private: read with [`Job::stage`]; it changes only through the named transitions.
    stage: Stage,
    pub author_session: String,
    /// Private: set by [`Job::approve`] and archived by [`Job::archive_approval`]. An
    /// `Approved` stage is never left without it.
    approval: Option<Approval>,
    /// The approvals left behind when the job is reopened by a decision.
    previous_approvals: Vec<Approval>,
    /// Free label to group and filter jobs. `None` is the group of those without a module.
    pub module: Option<String>,
    /// What the job works on, must not touch and may only read. Part of the contract: the plan is
    /// validated against it and every step's prompt carries it.
    pub scope: crate::scope::Scope,
    /// Last human rejection of the proposal or of an output. It is cleared on edit or approval.
    rejection: Option<Rejection>,
    /// Hidden from lists and pending items without deleting its history. It can still be read directly.
    pub archived: bool,
    /// The latest result of the project baselines. Without baselines, or before running them, it is absent.
    pub baselines: Option<Last>,
    /// The kind of the job.
    pub kind: JobKind,
    /// The jobs, perhaps from other projects, that this one derives from.
    pub part_of: Vec<Origin>,
    /// The intent template the job started from (the one it used if it started as its fallback);
    /// `None` for a job made by hand.
    pub intent: Option<String>,
    /// When it was last brought up to date; starts at the creation unix time.
    pub up_to_date_unix: u64,
    /// The person asked for the job to be verified: it pauses, with the reason, if the project has
    /// no baselines to verify it with, instead of moving on to review unverified.
    pub require_verification: bool,
    /// Private: the reason for `Halted`. Only [`Job::halt`] sets it, and any other
    /// transition clears it: the reason and the stage change together (review 11, C2.7).
    halt: Option<orquesta_core::Text>,
}

/// The cost cap of a job: USD, finite and greater than zero. It is the only rule: the CLI uses it to
/// name its option, and the engine requires it wherever the request comes from.
pub fn valid_cost_cap(usd: f64) -> bool {
    usd.is_finite() && usd > 0.0
}

impl Job {
    /// A new job, without approvals, rejections or origins. The other fields are adjusted afterwards.
    pub fn new(
        harness: Harness,
        model: String,
        task: String,
        author_session: String,
        stage: RunStage,
    ) -> Self {
        Self {
            harness,
            model,
            task,
            max_cost: None,
            self_grown: 0,
            stage: stage.into(),
            author_session,
            approval: None,
            previous_approvals: Vec::new(),
            module: None,
            scope: crate::scope::Scope::default(),
            rejection: None,
            archived: false,
            baselines: None,
            kind: JobKind::Common,
            part_of: Vec::new(),
            intent: None,
            up_to_date_unix: 0,
            require_verification: false,
            halt: None,
        }
    }

    /// Builds a job from its parts and enforces its invariants: a finished stage carries its
    /// approval, the halt reason only exists in `halted`, and the cap meets the rule.
    pub fn from_parts(p: JobParts) -> Result<Self, InvalidJob> {
        if p.stage.finished() && p.approval.is_none() {
            return Err(InvalidJob::FinishedWithoutApproval { stage: p.stage });
        }
        if p.halt.is_some() && p.stage != Stage::Halted {
            return Err(InvalidJob::HaltOutsideHalted { stage: p.stage });
        }
        if let Some(v) = p.max_cost.filter(|v| !valid_cost_cap(*v)) {
            return Err(InvalidJob::Cap(InvalidCap { value: v }));
        }
        Ok(Self {
            harness: p.harness,
            model: p.model,
            task: p.task,
            max_cost: p.max_cost,
            self_grown: p.self_grown,
            stage: p.stage,
            author_session: p.author_session,
            approval: p.approval,
            previous_approvals: p.previous_approvals,
            module: p.module,
            scope: p.scope,
            rejection: p.rejection,
            archived: p.archived,
            baselines: p.baselines,
            kind: p.kind,
            part_of: p.part_of,
            intent: p.intent,
            up_to_date_unix: p.up_to_date_unix,
            require_verification: p.require_verification,
            halt: p.halt,
        })
    }

    /// The parts of the job, for saving it.
    pub fn parts(&self) -> JobParts {
        JobParts {
            harness: self.harness,
            model: self.model.clone(),
            task: self.task.clone(),
            max_cost: self.max_cost,
            self_grown: self.self_grown,
            stage: self.stage,
            author_session: self.author_session.clone(),
            approval: self.approval.clone(),
            previous_approvals: self.previous_approvals.clone(),
            module: self.module.clone(),
            scope: self.scope.clone(),
            rejection: self.rejection.clone(),
            archived: self.archived,
            baselines: self.baselines.clone(),
            kind: self.kind,
            part_of: self.part_of.clone(),
            intent: self.intent.clone(),
            up_to_date_unix: self.up_to_date_unix,
            require_verification: self.require_verification,
            halt: self.halt.clone(),
        }
    }

    /// Moves to another stage that is not `Halted`: the reason for an earlier halt no longer applies.
    fn go_to(&mut self, stage: Stage) {
        self.stage = stage;
        self.halt = None;
    }

    /// Why it is halted, if it is halted and the reason is known.
    pub fn halt_reason(&self) -> Option<&orquesta_core::Text> {
        self.halt.as_ref()
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Whether the verb can be applied in the job's current stage. It is the only rule for which verb
    /// is allowed in which stage (`Verb::allowed_in`), asked of the job and not of a loose stage.
    pub fn allows(&self, v: &crate::verb::Verb) -> Result<(), VerbNotAllowed> {
        if v.allowed_in(self.stage) {
            Ok(())
        } else {
            Err(VerbNotAllowed { stage: self.stage })
        }
    }

    /// Returns to a run stage (the one set by the runner or by a reconciliation). It does not reach
    /// `Approved` or `Closed`: those have their own transition.
    pub fn go_back_to(&mut self, stage: RunStage) {
        self.go_to(stage.into());
    }

    /// Transitions the job to the proposal stage.
    pub fn propose(&mut self) {
        self.go_to(Stage::Proposal);
    }

    /// Transitions the job to the ready-to-run stage (approved combination or approved output).
    pub fn ready(&mut self) {
        self.go_to(Stage::Ready);
    }

    /// Transitions the job to the halted stage.
    pub fn halt(&mut self, reason: orquesta_core::Text) {
        self.stage = Stage::Halted;
        self.halt = Some(reason);
    }

    /// Transitions the job to the paused stage.
    pub fn pause(&mut self) {
        self.go_to(Stage::Paused);
    }

    /// Transitions the job to the stage waiting for a human approval of a step.
    pub fn wait(&mut self) {
        self.go_to(Stage::Wait);
    }

    /// Transitions the job to the run stage (for example, run completed).
    pub fn run(&mut self) {
        self.go_to(Stage::Run);
    }

    /// Closes the job.
    pub fn close(&mut self) {
        self.go_to(Stage::Closed);
    }

    /// Records the job's approval and moves to the approved stage.
    pub fn approve(&mut self, approval: Approval) {
        self.approval = Some(approval);
        self.go_to(Stage::Approved);
    }

    /// Reopens an archived, closed or approved job.
    pub fn reopen(&mut self) {
        self.archive_approval();
        self.go_to(Stage::Run);
    }

    /// The current approval moves to the previous ones and the job is no longer archived: what was
    /// approved is no longer what is there. The caller decides the stage.
    pub fn archive_approval(&mut self) {
        if let Some(a) = self.approval.take() {
            self.previous_approvals.push(a);
        }
        self.archived = false;
    }

    pub fn approval(&self) -> Option<&Approval> {
        self.approval.as_ref()
    }

    pub fn previous_approvals(&self) -> &[Approval] {
        &self.previous_approvals
    }

    pub fn rejection(&self) -> Option<&Rejection> {
        self.rejection.as_ref()
    }

    /// A person rejected the proposal or an output: it stays until it is edited or approved.
    pub fn reject(&mut self, r: Rejection) {
        self.rejection = Some(r);
    }

    pub fn remove_rejection(&mut self) {
        self.rejection = None;
    }

    pub fn max_cost(&self) -> Option<f64> {
        self.max_cost
    }

    /// Sets or removes the cost cap. A cap outside the rule ([`valid_cost_cap`]) is not accepted.
    pub fn set_cap(&mut self, usd: Option<f64>) -> Result<(), InvalidCap> {
        match usd {
            Some(v) if !valid_cost_cap(v) => Err(InvalidCap { value: v }),
            _ => {
                self.max_cost = usd;
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Approval {
    pub by: String,
    pub unix: u64,
    /// The reason for the red baselines that the person accepted with `--seen`; without red, it is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "{ en: string, es: string }", optional))]
    pub failing_baselines: Option<orquesta_core::Text>,
    /// The open questions or unconfirmed assumptions that the person accepted with `--seen`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unconfirmed: Vec<String>,
}

/// The `provenance` in `state.json`: who proposed the plan and with what request. Orquesta writes it, but it is within
/// the agent's reach: a field with an unexpected type is read as absent without invalidating the others.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Provenance {
    #[serde(default, deserialize_with = "lenient_text")]
    pub harness: Option<String>,
    #[serde(default, deserialize_with = "lenient_text")]
    pub model: Option<String>,
    #[serde(default, deserialize_with = "lenient_text")]
    pub request: Option<String>,
}

fn lenient_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v: serde_json::Value = serde::Deserialize::deserialize(d)?;
    Ok(v.as_str().map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;
    use orquesta_core::{Discard, Discardable};

    const ALL: [Stage; 8] = [
        Stage::Approved,
        Stage::Closed,
        Stage::Proposal,
        Stage::Ready,
        Stage::Halted,
        Stage::Paused,
        Stage::Run,
        Stage::Wait,
    ];

    #[test]
    fn stage_name_matches_serde() {
        for e in ALL {
            assert_eq!(
                serde_json::to_string(&e).unwrap(),
                format!("\"{}\"", e.name())
            );
        }
    }

    fn job(stage: RunStage) -> Job {
        Job::new(Harness::Claude, "m".into(), "t".into(), "s".into(), stage)
    }

    #[test]
    fn job_admits_what_verb_catalog_says() {
        let t = job(RunStage::Proposal);
        assert!(
            t.allows(&crate::verb::Verb::ApproveCombination)
                .discard(Discard::NotTheShape)
                .is_some()
        );
        assert_eq!(
            t.allows(&crate::verb::Verb::Close),
            Err(VerbNotAllowed {
                stage: Stage::Proposal
            })
        );
    }

    #[test]
    fn approved_and_closed_are_not_run_stages() {
        for e in ALL {
            let r = RunStage::try_from(e);
            assert_eq!(
                r.discard(Discard::NotTheShape).is_none(),
                matches!(e, Stage::Approved | Stage::Closed),
                "{e:?}"
            );
            if let Ok(c) = r {
                assert_eq!(Stage::from(c), e);
            }
        }
    }

    fn one() -> Job {
        Job::new(
            crate::harness::Harness::Claude,
            "m".into(),
            "t".into(),
            String::new(),
            RunStage::Ready,
        )
    }

    /// Review 11, C2.7: the halt reason lived in `state.json`, apart from the stage, and a
    /// write that failed left the reason of an earlier halt. Now it travels with the transition.
    #[test]
    fn halt_reason_changes_with_stage() {
        let mut t = one();
        let reason = orquesta_core::Text::new("the baselines fail", "las bases no pasan");
        t.halt(reason.clone());
        assert_eq!(t.halt_reason(), Some(&reason));
        t.go_back_to(RunStage::Ready);
        assert_eq!(t.halt_reason(), None, "salir de frenada borra el motivo");
        t.halt(orquesta_core::Text::same("otro"));
        t.propose();
        assert_eq!(t.halt_reason(), None);
    }

    /// Review 11, C6: `Correr` was allowed in any stage and the rule lived in the scheduler.
    #[test]
    fn run_is_not_admitted_in_proposal() {
        let mut t = one();
        t.propose();
        assert!(matches!(
            t.allows(&crate::verb::Verb::Run),
            Err(VerbNotAllowed {
                stage: Stage::Proposal
            })
        ));
        t.ready();
        assert!(matches!(t.allows(&crate::verb::Verb::Run), Ok(())));
    }

    /// Review 11, C4.1: the cap was a public field that anyone could change without the rule.
    #[test]
    fn cap_only_applies_if_it_complies_with_rule() {
        let mut t = one();
        assert_eq!(t.set_cap(Some(0.0)), Err(InvalidCap { value: 0.0 }));
        assert_eq!(
            t.set_cap(Some(f64::NAN)).map_err(|e| e.value.is_nan()),
            Err(true)
        );
        assert_eq!(t.max_cost(), None);
        assert_eq!(t.set_cap(Some(2.5)), Ok(()));
        assert_eq!(t.max_cost(), Some(2.5));
    }
}
