//! Questions and decisions of a job: the shape of `questions.yaml` and the pure rules about them.
//! Reading, writing, taking the lock, checking origins or git is in `engine::decisions`.

use crate::Error;
use crate::error::R;
use orquesta_core::{Discard, Discardable};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "QuestionLevel"))]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Short,
    Partial,
    /// An open question that halts nothing: it is noted and the job goes on.
    Free,
}

impl Level {
    pub fn name(&self) -> &'static str {
        match self {
            Level::Short => "short",
            Level::Partial => "partial",
            Level::Free => "free",
        }
    }

    pub fn from_text(t: &str) -> Result<Level, Error> {
        match t {
            "short" => Ok(Level::Short),
            "partial" => Ok(Level::Partial),
            "free" => Ok(Level::Free),
            _ => Err(Error::InvalidLevel {
                level: t.to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "DecisionMark"))]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Open,
    Answered,
    Assumption,
    Delegated,
    Researched,
    /// The question lies outside the job's scope: it closes without an answer and halts nothing.
    OutOfScope,
}

impl Mark {
    pub fn name(&self) -> &'static str {
        match self {
            Mark::Open => "open",
            Mark::Answered => "answered",
            Mark::Assumption => "assumption",
            Mark::Delegated => "delegated",
            Mark::Researched => "researched",
            Mark::OutOfScope => "out_of_scope",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    Answer(String),
    Delegate,
    Research,
    Block { level: Option<Level> },
    Assumption(String),
    OutOfScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Nothing,
    Continue,
    Fix,
    Research,
    Delegate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// With `inherits` it can be omitted: the question lives in the job that opened it.
    #[serde(default)]
    pub question: String,
    pub level: Level,
    #[serde(default)]
    pub options: Vec<String>,
    pub depends: String,
    /// `<trabajo>/Q-n` of a question from an origin: it does not open a new one, it only declares the
    /// `level` and the `depends` of this job for that shared question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherits: Option<String>,
    /// Where the answer can be found out. Such a question does not wake the person: orquesta adds a
    /// step that researches it, and only if that does not resolve it does it go back to the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_discovered: Option<String>,
    /// Which part of the job a free question answers. It does not go together with `is_discovered`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<String>,
}

/// What a job declares about a question it inherited from an origin: the question and its answer
/// still belong to the owner; here only its own level remains.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inherited {
    /// `<trabajo>/Q-n`, with the job that owns the question.
    pub id: String,
    /// Project of the owning job.
    pub root: String,
    pub level: Level,
    pub step: String,
    pub depends: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assumption: Option<String>,
    /// When this job chose its assumption: the owner does not find out, so novelty is measured
    /// against this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assumption_unix: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "DecisionChange"))]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub mark: Mark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub unix: u64,
    /// The level the question took in this change, if it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub id: String,
    pub question: String,
    pub level: Level,
    #[serde(default)]
    pub options: Vec<String>,
    pub depends: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_discovered: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<String>,
    pub step: String,
    pub mark: Mark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub unix: u64,
    /// When the decision changed and applying it in the code was left pending. It is cleared when a
    /// fix for that decision finishes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_pending_unix: Option<u64>,
    /// When it was resolved and it was left pending that the author carry on with the decision. It is
    /// cleared when a `follow_up` finishes well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_pending_unix: Option<u64>,
    #[serde(default)]
    pub history: Vec<Change>,
}

impl Decision {
    /// False if there is no change to the decision waiting to be applied in the code.
    pub fn to_apply(&self) -> bool {
        self.continue_pending_unix.is_some() || self.fix_pending_unix.is_some()
    }
}

pub fn id_number(id: &str) -> Option<u32> {
    id.strip_prefix("Q-")?
        .parse()
        .discard(Discard::NotTheShape)
        .filter(|n| *n > 0)
}

pub fn mark_ids(line: &str, prefix: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut ids = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("ASSUMPTION(") {
        let from = &rest[i + "ASSUMPTION(".len()..];
        let Some(j) = from.find(')') else {
            break;
        };
        let inside = &from[..j];
        if let Some((t, id)) = inside.split_once('/')
            && let Some(before) = prefix(t)
            && let Some(n) = id_number(id)
        {
            let id = format!("{before}Q-{n}");
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        rest = &from[j + 1..];
    }
    ids
}

/// Validates a `questions.yaml` already read: ids `Q-n`, fields of an inherited one, and `is_discovered`
/// and `answers` mutually exclusive. `origin` is the path that appears in the messages.
pub fn questions_from_text(text: &str, origin: &Path) -> R<Vec<Question>> {
    let mut ps: Vec<Question> =
        serde_saphyr::from_str(text).map_err(|source| Error::MalformedQuestions {
            origin: origin.to_path_buf(),
            source: Box::new(source),
        })?;
    let mut errors = Vec::new();
    let mut ids = Vec::new();
    for (i, q) in ps.iter_mut().enumerate() {
        let n = i + 1;
        if q.question.trim().is_empty() && q.inherits.is_none() {
            errors.push(Error::EmptyQuestion { number: n });
        }
        if q.inherits.is_some()
            && (q.id.is_some()
                || !q.options.is_empty()
                || q.is_discovered.is_some()
                || q.answers.is_some())
        {
            errors.push(Error::InheritedQuestionWithFields { number: n });
        }
        if q.depends.trim().is_empty() {
            errors.push(Error::QuestionWithoutDepends { number: n });
        }
        if q.is_discovered.is_some() && q.answers.is_some() {
            errors.push(Error::QuestionTwoShapes { number: n });
        }
        if let Some(id) = q.id.as_deref() {
            match id_number(id) {
                Some(num) if ids.contains(&num) => {
                    errors.push(Error::RepeatedId { id: id.to_string() });
                }
                Some(num) => {
                    ids.push(num);
                    q.id = Some(format!("Q-{num}"));
                }
                None => errors.push(Error::InvalidId { id: id.to_string() }),
            }
        }
    }
    if errors.is_empty() {
        Ok(ps)
    } else {
        Err(Error::InvalidQuestions {
            origin: origin.to_path_buf(),
            cause: Box::new(Error::Several { problems: errors }),
        })
    }
}

pub fn effect_of(old: &Decision, output: &Output) -> Effect {
    match output {
        Output::Delegate => Effect::Delegate,
        Output::Research => Effect::Research,
        Output::Block { .. } | Output::OutOfScope => Effect::Nothing,
        Output::Assumption(text) => match old.decision.as_deref() {
            None => Effect::Continue,
            Some(previous) if previous == text && old.mark == Mark::Assumption => Effect::Nothing,
            Some(_) => Effect::Fix,
        },
        Output::Answer(text) => match old.decision.as_deref() {
            None => Effect::Continue,
            Some(previous) if previous == text => {
                if old.mark == Mark::Assumption {
                    Effect::Continue
                } else {
                    Effect::Nothing
                }
            }
            Some(_) => Effect::Fix,
        },
    }
}

/// The name of the step that researches a discoverable question.
pub fn discovering_step(question: &str) -> String {
    // Step names go in lowercase: `Q-3` is researched in `discover-q-3`.
    format!("discover-{}", question.to_lowercase())
}

/// A discoverable question is being discovered while it is open and the approved plan has the step
/// that researches it: when that step finishes, it leaves the question researched or removes
/// `is_discovered` so the person sees it. Without an approved plan nothing is being discovered.
pub fn in_discovery(d: &Decision, approved: Option<&crate::combination::Combination>) -> bool {
    let name = discovering_step(&d.id);
    d.mark == Mark::Open
        && d.is_discovered.is_some()
        && approved.is_some_and(|c| c.steps().iter().any(|p| p.name == name))
}

/// Blocks the one that is still open, is `short` or `partial`, and nobody is discovering it. A `free`
/// one never halts anything.
pub fn blocks(d: &Decision, approved: Option<&crate::combination::Combination>) -> bool {
    d.mark == Mark::Open
        && matches!(d.level, Level::Short | Level::Partial)
        && !in_discovery(d, approved)
}

pub fn open_short<'a>(
    d: &'a [Decision],
    approved: Option<&crate::combination::Combination>,
) -> Vec<&'a Decision> {
    d.iter()
        .filter(|x| x.level == Level::Short && blocks(x, approved))
        .collect()
}

pub fn unconfirmed(d: &[Decision]) -> Vec<&Decision> {
    d.iter()
        .filter(|x| {
            matches!(x.mark, Mark::Open | Mark::Assumption)
                || (x.mark == Mark::Delegated && x.decision.is_none())
        })
        .collect()
}

/// What halts approving the result: the ones that block, the assumptions and the delegated ones without
/// a decision. Open `free` ones and those being discovered do not halt (they still stay in `unconfirmed`).
pub fn block_approval<'a>(
    d: &'a [Decision],
    approved: Option<&crate::combination::Combination>,
) -> Vec<&'a Decision> {
    d.iter()
        .filter(|x| {
            if x.mark == Mark::Open {
                blocks(x, approved)
            } else {
                unconfirmed(std::slice::from_ref(*x)).len() == 1
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(mark: Mark, level: Level) -> Decision {
        Decision {
            id: "Q-1".into(),
            question: "What?".into(),
            level,
            options: vec![],
            depends: "the spec".into(),
            is_discovered: None,
            answers: None,
            step: "author".into(),
            mark,
            decision: None,
            why: None,
            by: None,
            unix: 1,
            fix_pending_unix: None,
            continue_pending_unix: None,
            history: vec![],
        }
    }

    #[test]
    fn out_of_scope_has_no_effect_and_is_named() {
        let open = decision(Mark::Open, Level::Short);
        assert_eq!(effect_of(&open, &Output::OutOfScope), Effect::Nothing);
        assert_eq!(Mark::OutOfScope.name(), "out_of_scope");
    }

    #[test]
    fn out_of_scope_never_blocks_even_a_short_question() {
        let closed = decision(Mark::OutOfScope, Level::Short);
        assert!(!blocks(&closed, None));
        assert!(open_short(std::slice::from_ref(&closed), None).is_empty());
        assert!(block_approval(std::slice::from_ref(&closed), None).is_empty());
        assert!(unconfirmed(std::slice::from_ref(&closed)).is_empty());
        let open = decision(Mark::Open, Level::Short);
        assert!(blocks(&open, None));
    }
}
