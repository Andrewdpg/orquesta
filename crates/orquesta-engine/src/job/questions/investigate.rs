use super::{question_number, read_agent_decisions};
use crate::job::Halt;
use orquesta_domain::decisions;
use std::path::Path;

/// The question to be investigated: `p` has to be the id of an existing question and, if it already
/// has a mark, one that admits research.
pub(super) fn researchable_question<'a>(
    id: &str,
    p: &str,
    ds: &'a [decisions::Decision],
) -> Result<(String, &'a decisions::Decision), Halt> {
    let n = question_number(p).ok_or_else(|| crate::decisions::error::Error::QuestionNotId {
        id: id.to_string(),
        value: p.to_string(),
    })?;
    let pid = format!("Q-{n}");
    let d = ds.iter().find(|d| d.id == pid).ok_or_else(|| {
        crate::decisions::error::Error::QuestionNotFoundSimple {
            id: id.to_string(),
            pid: pid.clone(),
        }
    })?;
    if !matches!(
        d.mark,
        decisions::Mark::Open | decisions::Mark::Delegated | decisions::Mark::Researched
    ) {
        return Err(crate::decisions::error::Error::ResearchMismatch {
            id: id.to_string(),
            pid,
            mark: d.mark.name().to_string(),
        }
        .into());
    }
    Ok((pid, d))
}

/// The researcher's prompt: the question, what it depends on, its options and the shape of the
/// `decision.yaml` that orquesta checks.
pub(super) fn researcher_prompt(
    id: &str,
    pid: &str,
    d: &decisions::Decision,
    questions_dir: &str,
    scope: &orquesta_domain::scope::Scope,
) -> String {
    let mut prompt = format!(
        "Research question `{pid}` of job `{id}` so that the person can decide.\n\nQuestion: {}\nWhat depends on it: {}",
        d.question, d.depends
    );
    if !d.options.is_empty() {
        prompt.push_str(&format!("\nOptions: {}", d.options.join(", ")));
    }
    prompt.push_str(&super::super::prompts::scope_instructions(scope));
    prompt.push_str(&format!(
        "\n\nThe project is mounted read-only: you can write only to `{questions_dir}`. Look for the evidence in the project's code and documents; do not implement changes.\n\nWhen you finish, write `{questions_dir}/decision.yaml` with this shape, which orquesta checks:\n\nid: {pid}\ndecision: the answer or the option that applies\nwhy: the evidence, with file and line or document\n\nAnswer only with verifiable evidence."
    ));
    prompt
}

/// What the researcher left in its `decision.yaml` for the question `pid`: the decision and the
/// evidence. Without one or the other, the step is not valid.
pub(super) fn researched_answer(id: &str, dir: &Path, pid: &str) -> crate::R<(String, String)> {
    let answers = read_agent_decisions(id, "research", dir)?;
    let r = answers.into_iter().find(|r| r.id == pid).ok_or_else(|| {
        crate::decisions::error::Error::ResearchWithoutAnswer {
            id: id.to_string(),
            path: dir.join(orquesta_core::paths::DECISION),
            pid: pid.to_string(),
        }
    })?;
    let why = r
        .why
        .ok_or_else(|| crate::decisions::error::Error::ResearchWithoutEvidence {
            id: id.to_string(),
            path: dir.join(orquesta_core::paths::DECISION),
            pid: pid.to_string(),
        })?;
    Ok((r.decision, why))
}
