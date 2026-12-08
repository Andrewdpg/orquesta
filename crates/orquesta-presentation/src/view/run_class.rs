//! What each run of a job is, as data: its role, whether it is a shape retry, what it is about (the
//! area of a research, the approach of a divergence) and the plan step it belongs to. The UI shows
//! it as it comes; it does not read it from the run's name.
//!
//! The plan says it when the run is of a declared step (the step's kind); the names that the engine
//! itself gives to the runs it launches (`follow-up`, `review`, `fix`, `proposer`, the judge) say it
//! otherwise.

use orquesta_domain::combination::{Combination, StepKind};
use orquesta_domain::log_name::LogName;
use serde::Serialize;
use ts_rs::TS;

/// The part a run plays in the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RunRole {
    Author,
    FollowUp,
    Review,
    Fix,
    Research,
    Divergence,
    Map,
    Structure,
    Writing,
    Judge,
    Instrument,
    Proposer,
    Other,
}

/// The classification of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunClass {
    pub role: RunRole,
    /// A retry to fix the shape of what the agent left.
    pub shape: bool,
    /// The area of a research or the approach of a divergence.
    pub subject: Option<String>,
    /// The declared plan step the run belongs to.
    pub step: Option<String>,
}

fn role_of_kind(kind: &StepKind) -> Option<RunRole> {
    match kind {
        StepKind::Researches { .. } => Some(RunRole::Research),
        StepKind::Divergence { .. } => Some(RunRole::Divergence),
        StepKind::Instrument { .. } => Some(RunRole::Instrument),
        StepKind::ProposesStructure { .. } => Some(RunRole::Structure),
        StepKind::Deliverable { .. } => Some(RunRole::Writing),
        StepKind::ProposesMap { .. } => Some(RunRole::Map),
        StepKind::Agent(_) | StepKind::Measured { .. } | StepKind::Approval { .. } => None,
    }
}

/// `word`, or the same with a number or a subject around it (`review-2`, `follow-up-author`,
/// `design-review`): not any name that merely contains the letters (`fixtures`, `preview-deploy`).
fn is_word(base: &str, word: &str) -> bool {
    base == word || base.starts_with(&format!("{word}-")) || base.ends_with(&format!("-{word}"))
}

/// The runs the engine launches itself, which have a name of its own, and the children of a
/// fan-out (`research-<area>`, `divergence-<approach>`), which it names after the step.
fn role_of_engine_name(base: &str) -> Option<RunRole> {
    match base {
        "author" => Some(RunRole::Author),
        "proposer" => Some(RunRole::Proposer),
        b if is_word(b, "judge") => Some(RunRole::Judge),
        b if is_word(b, "follow-up") => Some(RunRole::FollowUp),
        b if is_word(b, "review") => Some(RunRole::Review),
        b if is_word(b, "fix") => Some(RunRole::Fix),
        b if b.starts_with("research-") => Some(RunRole::Research),
        b if b.starts_with("divergence") => Some(RunRole::Divergence),
        b if b.starts_with("propose-map") => Some(RunRole::Map),
        b if b == "structure" || b.starts_with("structure-") => Some(RunRole::Structure),
        b if b.starts_with("write-") || b.starts_with("deliverable") => Some(RunRole::Writing),
        _ => None,
    }
}

pub fn classify(name: &str, plan: Option<&Combination>) -> RunClass {
    let parsed = LogName::parse(name);
    let LogName { base, shape, .. } = parsed;
    // The declared step a run belongs to: the one with its name, or the longest one whose name begins
    // it (`research` for `research-users`).
    let step = plan.and_then(|c| {
        let (i, _) = parsed.owner(c.steps().iter().map(|p| p.name.as_str()))?;
        c.steps().get(i)
    });
    let by_kind = step.and_then(|p| role_of_kind(&p.kind));
    let engine = role_of_engine_name(base);
    // A judge is the engine's even inside a divergence step.
    let role = match engine {
        Some(RunRole::Judge) => RunRole::Judge,
        _ => by_kind.or(engine).unwrap_or(RunRole::Other),
    };
    let subject = matches!(role, RunRole::Research | RunRole::Divergence)
        .then(|| {
            // After the declared step's name; without a plan, after the role's word.
            let prefix = step.map_or_else(
                || {
                    if role == RunRole::Research {
                        "research-".to_string()
                    } else {
                        "divergence-".to_string()
                    }
                },
                |p| format!("{}-", p.name),
            );
            base.strip_prefix(&prefix)
        })
        .flatten()
        .map(|s| s.strip_prefix("map-").unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    RunClass {
        role,
        shape,
        subject,
        step: step.map(|p| p.name.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_own_names_say_their_role() {
        let c = classify("03-follow-up", None);
        assert_eq!((c.role, c.shape), (RunRole::FollowUp, false));
        let c = classify("04-review-shape", None);
        assert_eq!((c.role, c.shape), (RunRole::Review, true));
        assert_eq!(classify("05-fix", None).role, RunRole::Fix);
        assert_eq!(classify("01-proposer", None).role, RunRole::Proposer);
        assert_eq!(classify("02-divergence-x-judge", None).role, RunRole::Judge);
        assert_eq!(classify("07-whatever", None).role, RunRole::Other);
    }

    #[test]
    fn a_name_that_only_contains_a_role_word_is_not_that_role() {
        assert_eq!(classify("01-fixtures", None).role, RunRole::Other);
        assert_eq!(classify("02-preview-deploy", None).role, RunRole::Other);
        assert_eq!(classify("03-design-review", None).role, RunRole::Review);
        assert_eq!(classify("04-follow-up-2", None).role, RunRole::FollowUp);
        assert_eq!(
            classify("05-follow-up-author", None).role,
            RunRole::FollowUp
        );
    }

    #[test]
    fn the_children_of_a_fan_out_keep_their_subject_without_a_plan() {
        let c = classify("56-research-users-shape", None);
        assert_eq!(
            (c.role, c.shape, c.subject.as_deref()),
            (RunRole::Research, true, Some("users"))
        );
        let c = classify("03-divergence-map-actors", None);
        assert_eq!(
            (c.role, c.subject.as_deref()),
            (RunRole::Divergence, Some("actors"))
        );
    }
}
