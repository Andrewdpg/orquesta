//! The single catalog of verbs. It is the definition shared by the job lifecycle
//! (`job::require`), the pending items the engine suggests, the HTTP wire and the CLI text.
//!
//! A verb knows nothing about transport: it does not write terminal syntax, nor does it know the UI's
//! DTO. The title for a person lives in `orquesta-presentation`; here stay the stable name, the cycle
//! name, the detail and the stages in which it is admitted.

use crate::job::Stage;

use serde::Serialize;

/// The verb that unblocks or advances a job, or the wire action the UI asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verb {
    Review,
    Fix,
    Continue,
    ApproveCombination,
    ApproveOutput {
        step: String,
    },
    ApproveJob,
    SavePreparation,
    Run,
    Check,
    Pause,
    Close,
    /// Gives an approved or closed job back to the person to correct it.
    Reopen,
    Resume,
    RejectCombination,
    RejectOutput {
        step: String,
    },
    Decide {
        question: String,
    },
    DecideAnswer {
        question: String,
    },
    DecideDelegate {
        question: String,
    },
    DecideResearch {
        question: String,
    },
    DecideBlock {
        question: String,
    },
    DecideAssumption {
        question: String,
    },
    CatchUp,
    Open,
    /// The wire actions that do not belong to the job's lifecycle.
    New,
    Approve,
    Reject,
    Add,
    Module,
    Scope,
    AdoptScope,
    ScopeAck,
    AcceptBase,
    Rounds,
    Link,
    Research,
    PrepareProposal,
    PrepareTest,
    RecreateService,
}

impl Verb {
    /// A preparation job has no plan or output to review or approve: it is either saved or discarded.
    /// This is the only list; the engine and the UI consult it here.
    pub fn valid_in_preparation(&self) -> bool {
        !matches!(
            self,
            Verb::Review
                | Verb::Fix
                | Verb::Continue
                | Verb::CatchUp
                | Verb::Approve
                | Verb::ApproveCombination
                | Verb::ApproveOutput { .. }
                | Verb::ApproveJob
        )
    }

    /// Lifecycle verbs are only admitted in certain stages. Those that are not part of the cycle
    /// (run, resume, decide, …) are not limited by `require`, which is the one that uses this.
    pub fn allowed_in(&self, e: Stage) -> bool {
        use Stage::*;
        match self {
            Verb::Review | Verb::Fix | Verb::Continue => e.running(),
            Verb::ApproveCombination
            | Verb::ApproveOutput { .. }
            | Verb::ApproveJob
            | Verb::Approve => matches!(e, Proposal | Run | Wait),
            Verb::Close => e == Approved,
            Verb::Reopen => matches!(e, Approved | Closed),
            // Run means following the steps of an approved plan: the only table for that rule. Before,
            // it said `true`, and the real rule was repeated by hand in the scheduler, the view and the CLI
            // (review 11, C6).
            Verb::Run => matches!(e, Ready | Halted | Paused),
            Verb::Open => matches!(e, Ready | Halted | Paused | Run | Wait | Approved),
            Verb::SavePreparation
            | Verb::Check
            | Verb::Pause
            | Verb::Resume
            | Verb::RejectCombination
            | Verb::RejectOutput { .. }
            | Verb::Decide { .. }
            | Verb::DecideAnswer { .. }
            | Verb::DecideDelegate { .. }
            | Verb::DecideResearch { .. }
            | Verb::DecideBlock { .. }
            | Verb::DecideAssumption { .. }
            | Verb::CatchUp
            | Verb::New
            | Verb::Reject
            | Verb::Add
            | Verb::Module
            | Verb::Scope
            | Verb::AdoptScope
            | Verb::ScopeAck
            | Verb::AcceptBase
            | Verb::Rounds
            | Verb::Link
            | Verb::Research
            | Verb::PrepareProposal
            | Verb::PrepareTest
            | Verb::RecreateService => true,
        }
    }

    /// The stable name for `--json`. It does not change even when the text a person sees does.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Fix => "fix",
            Self::Continue => "continue",
            Self::ApproveCombination => "approve_combination",
            Self::ApproveOutput { .. } => "approve_output",
            Self::ApproveJob => "approve_job",
            Self::SavePreparation => "save_preparation",
            Self::Run => "run",
            Self::Check => "check",
            Self::Pause => "pause",
            Self::Close => "close",
            Self::Reopen => "reopen",
            Self::Resume => "resume",
            Self::RejectCombination => "reject_combination",
            Self::RejectOutput { .. } => "reject_output",
            Self::Decide { .. } => "decide",
            Self::DecideAnswer { .. } => "decide_answer",
            Self::DecideDelegate { .. } => "decide_delegate",
            Self::DecideResearch { .. } => "decide_research",
            Self::DecideBlock { .. } => "decide_block",
            Self::DecideAssumption { .. } => "decide_assumption",
            Self::CatchUp => "catch_up",
            Self::Open => "open",
            Self::New => "new",
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Add => "add_step",
            Self::Module => "module",
            Self::Scope => "scope",
            Self::AdoptScope => "adopt_scope",
            Self::ScopeAck => "scope_ack",
            Self::AcceptBase => "accept_base",
            Self::Rounds => "rounds",
            Self::Link => "link",
            Self::Research => "research",
            Self::PrepareProposal => "prepare_propose",
            Self::PrepareTest => "prepare_test",
            Self::RecreateService => "recreate_service",
        }
    }

    /// The name with which `require` describes the stage refusal; it keeps the old texts.
    pub fn cycle_name(&self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Fix => "fix",
            Self::Continue => "continue",
            Self::ApproveCombination
            | Self::ApproveOutput { .. }
            | Self::ApproveJob
            | Self::Approve => "approve",
            Self::Close => "close",
            Self::Reopen => "reopen",
            Self::Open => "open",
            Self::SavePreparation => self.name(),
            Self::Run => self.name(),
            Self::Check => self.name(),
            Self::Pause => self.name(),
            Self::Resume => self.name(),
            Self::RejectCombination => self.name(),
            Self::RejectOutput { .. } => self.name(),
            Self::Decide { .. } => self.name(),
            Self::DecideAnswer { .. } => self.name(),
            Self::DecideDelegate { .. } => self.name(),
            Self::DecideResearch { .. } => self.name(),
            Self::DecideBlock { .. } => self.name(),
            Self::DecideAssumption { .. } => self.name(),
            Self::CatchUp => self.name(),
            Self::New => self.name(),
            Self::Reject => self.name(),
            Self::Add => self.name(),
            Self::Module => self.name(),
            Self::Scope => self.name(),
            Self::AdoptScope => self.name(),
            Self::ScopeAck => self.name(),
            Self::AcceptBase => self.name(),
            Self::Rounds => self.name(),
            Self::Link => self.name(),
            Self::Research => self.name(),
            Self::PrepareProposal => self.name(),
            Self::PrepareTest => self.name(),
            Self::RecreateService => self.name(),
        }
    }

    /// The name with which the wire and the CLI name the action. It almost always matches
    /// [`Verb::name`]; `al-dia` is the historical exception in the HTTP contract.
    pub fn action_name(&self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Fix => "fix",
            Self::Continue => "continue",
            Self::ApproveCombination | Self::ApproveOutput { .. } | Self::ApproveJob => "approve",
            Self::SavePreparation => "save_preparation",
            Self::Run => "run",
            Self::Check => "check",
            Self::Pause => "pause",
            Self::Close => "close",
            Self::Reopen => "reopen",
            Self::Resume => "resume",
            Self::RejectCombination | Self::RejectOutput { .. } => "reject",
            Self::Decide { .. } => "decide",
            Self::DecideAnswer { .. } => "decide_answer",
            Self::DecideDelegate { .. } => "decide_delegate",
            Self::DecideResearch { .. } => "decide_research",
            Self::DecideBlock { .. } => "decide_block",
            Self::DecideAssumption { .. } => "decide_assumption",
            Self::CatchUp => "catch-up",
            Self::Open => "open",
            Self::New => "new",
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Add => "add-step",
            Self::Module => "module",
            Self::Scope => "scope",
            Self::AdoptScope => "adopt-scope",
            Self::ScopeAck => "scope-ack",
            Self::AcceptBase => "accept-base",
            Self::Rounds => "rounds",
            Self::Link => "link",
            Self::Research => "research",
            Self::PrepareProposal => "prepare-propose",
            Self::PrepareTest => "prepare-test",
            Self::RecreateService => "recreate-service",
        }
    }

    /// The action's own data, so that whoever consumes it does not have to parse the reason.
    pub fn detail(&self) -> Option<ActionDetail> {
        let de =
            |step: Option<&String>, question: Option<&String>, output: Option<&'static str>| {
                Some(ActionDetail {
                    step: step.cloned(),
                    question: question.cloned(),
                    output,
                })
            };
        match self {
            Self::ApproveOutput { step } | Self::RejectOutput { step } => {
                de(Some(step), None, None)
            }
            Self::Decide { question } => de(None, Some(question), None),
            Self::DecideAnswer { question } => de(None, Some(question), Some("answer")),
            Self::DecideDelegate { question } => de(None, Some(question), Some("delegate")),
            Self::DecideResearch { question } => de(None, Some(question), Some("research")),
            Self::DecideBlock { question } => de(None, Some(question), Some("block")),
            Self::DecideAssumption { question } => de(None, Some(question), Some("assumption")),
            Self::Review
            | Self::Fix
            | Self::Continue
            | Self::ApproveCombination
            | Self::ApproveJob
            | Self::SavePreparation
            | Self::Run
            | Self::Check
            | Self::Pause
            | Self::Close
            | Self::Reopen
            | Self::Resume
            | Self::RejectCombination
            | Self::CatchUp
            | Self::Open
            | Self::New
            | Self::Approve
            | Self::Reject
            | Self::Add
            | Self::Module
            | Self::Scope
            | Self::AdoptScope
            | Self::ScopeAck
            | Self::AcceptBase
            | Self::Rounds
            | Self::Link
            | Self::Research
            | Self::PrepareProposal
            | Self::PrepareTest
            | Self::RecreateService => None,
        }
    }
}

/// The action's own data; `None` is the `null` it always was. The order of the fields keeps the JSON
/// that the engine used to build by hand: first `step`, then `question` and `output`.
#[derive(Debug, Clone, Serialize)]
pub struct ActionDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<&'static str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_cycle_verb_is_admitted_only_in_its_stages() {
        use Stage::*;
        let all = [
            Approved,
            Closed,
            Proposal,
            Ready,
            Halted,
            Paused,
            Run,
            Stage::Wait,
        ];
        let allows = |p: Verb| {
            all.iter()
                .copied()
                .filter(|e| p.allowed_in(*e))
                .collect::<Vec<_>>()
        };
        assert_eq!(allows(Verb::Review), vec![Ready, Halted, Paused, Run]);
        assert_eq!(allows(Verb::Fix), vec![Ready, Halted, Paused, Run]);
        assert_eq!(allows(Verb::Continue), vec![Ready, Halted, Paused, Run]);
        assert_eq!(
            allows(Verb::ApproveCombination),
            vec![Proposal, Run, Stage::Wait]
        );
        assert_eq!(
            allows(Verb::ApproveOutput {
                step: "author".into()
            }),
            vec![Proposal, Run, Stage::Wait]
        );
        assert_eq!(allows(Verb::ApproveJob), vec![Proposal, Run, Stage::Wait]);
        assert_eq!(allows(Verb::Close), vec![Approved]);
        // Opening a combination would skip the mounts of each step.
        assert_eq!(
            allows(Verb::Open),
            vec![Approved, Ready, Halted, Paused, Run, Stage::Wait]
        );
    }
}
