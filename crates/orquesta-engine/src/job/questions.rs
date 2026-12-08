use super::agent::AgentRequest;
use super::cycle::reopen_with;
use super::lock::take_in_progress;
use super::logs::next;
use super::step::{ShapeRules, run_with_shape};
use super::steps::plan_reads;
use crate::decisions as decisions_engine;
use crate::job::Halt;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_core::time::now_unix;
use orquesta_domain::decisions;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use serde::Deserialize;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
mod investigate;
use investigate::{researchable_question, researched_answer, researcher_prompt};
use orquesta_core::{Discard, Discardable};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentDecision {
    id: String,
    decision: String,
    #[serde(default)]
    why: Option<String>,
}

pub(super) fn question_number(id: &str) -> Option<u32> {
    id.strip_prefix("Q-")?
        .parse()
        .discard(Discard::NotTheShape)
        .filter(|n| *n > 0)
}

fn read_agent_decisions(id: &str, step: &str, dir: &Path) -> crate::R<Vec<AgentDecision>> {
    let p = dir.join(orquesta_core::paths::DECISION);
    let text = match agent::read_text(dir, orquesta_core::paths::DECISION, agent::CAP).if_exists() {
        Ok(None) => {
            return Err(crate::decisions::error::Error::AgentDecisionMissing {
                id: id.to_string(),
                step: step.to_string(),
                path: p.clone(),
            }
            .into());
        }
        Ok(Some(text)) => text,
        Err(e) => {
            return Err(crate::decisions::error::Error::AgentDecisionsIo {
                id: id.to_string(),
                step: step.to_string(),
                source: Box::new(e.into()),
            }
            .into());
        }
    };
    let run_one = serde_saphyr::from_str::<AgentDecision>(&text);
    let mut answers = match run_one {
        Ok(d) => vec![d],
        Err(e) => match serde_saphyr::from_str::<Vec<AgentDecision>>(&text)
            .discard(Discard::NotTheShape)
        {
            Some(v) => v,
            None => {
                return Err(crate::decisions::error::Error::AgentDecisionMalformed {
                    id: id.to_string(),
                    step: step.to_string(),
                    path: p.clone(),
                    source: Box::new(e),
                }
                .into());
            }
        },
    };
    for d in &mut answers {
        let n = question_number(&d.id).ok_or_else(|| {
            crate::decisions::error::Error::AgentDecisionInvalidId {
                id: id.to_string(),
                step: step.to_string(),
                path: p.clone(),
                value: d.id.clone(),
            }
        })?;
        d.id = format!("Q-{n}");
        d.decision = d.decision.trim().to_string();
        if d.decision.is_empty() {
            return Err(crate::decisions::error::Error::AgentDecisionEmpty {
                id: id.to_string(),
                step: step.to_string(),
                path: p.clone(),
                pid: d.id.clone(),
            }
            .into());
        }
        d.why = d
            .why
            .take()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty());
    }
    Ok(answers)
}

/// An agent's answer to a question, with the marks it can still be applied to.
struct AgentAnswer<'a> {
    step: &'a str,
    mark: decisions::Mark,
    allowed: &'a [decisions::Mark],
    pid: &'a str,
    decision: String,
    why: Option<String>,
}

/// Applies an agent's answer to `ds`, without taking the lock again. It only does so if the mark is
/// still one of the `allowed`: the check and the write go in the same critical section, so a
/// person's answer in the middle is not overwritten.
fn apply_decision_in(
    ds: &mut [decisions::Decision],
    id: &str,
    r: AgentAnswer<'_>,
) -> crate::R<bool> {
    let i = ds.iter().position(|d| d.id == r.pid).ok_or_else(|| {
        crate::decisions::error::Error::QuestionNotFoundInStep {
            id: id.to_string(),
            step: r.step.to_string(),
            pid: r.pid.to_string(),
        }
    })?;
    let old = ds[i].clone();
    if !r.allowed.contains(&old.mark) {
        return Ok(false);
    }
    let new = Some(r.decision);
    if old.mark == r.mark && old.decision == new && old.why == r.why {
        return Ok(true);
    }
    let unix = now_unix();
    let by = orquesta_env::origin::user();
    let x = &mut ds[i];
    if x.history.is_empty() && (old.mark != decisions::Mark::Open || old.decision.is_some()) {
        x.history.push(decisions::Change {
            mark: old.mark,
            decision: old.decision.clone(),
            by: old.by.clone(),
            unix: old.unix,
            level: None,
        });
    }
    x.history.push(decisions::Change {
        mark: r.mark,
        decision: new.clone(),
        by: by.clone(),
        unix,
        level: None,
    });
    x.mark = r.mark;
    x.decision = new;
    x.why = r.why;
    x.by = by;
    x.unix = unix;
    Ok(true)
}

fn apply_agent_decision(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    r: AgentAnswer<'_>,
) -> crate::R<()> {
    crate::job::persistence::modify_decisions(owner, root, id, |ds| {
        apply_decision_in(ds, id, r)?;
        Ok(())
    })?;
    Ok(())
}

pub(super) fn answer_delegated(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    step: &str,
    dir: &Path,
) -> crate::R<()> {
    // Reading the pending items, validating the answers and applying them goes in one section: if
    // the person answers in the middle, their mark stops being `Delegated` and the agent does not
    // overwrite it.
    crate::job::persistence::with_section(owner, root, id, |s| {
        let mut ds = s.load_decisions()?;
        let pending: Vec<String> = ds
            .iter()
            .filter(|d| d.mark == decisions::Mark::Delegated && d.decision.is_none())
            .map(|d| d.id.clone())
            .collect();
        if pending.is_empty() {
            return Ok(());
        }
        let answers = read_agent_decisions(id, step, dir)?;
        let mut seen = Vec::new();
        for r in &answers {
            if !pending.contains(&r.id) {
                return Err(crate::decisions::error::Error::ForeignDelegated {
                    id: id.to_string(),
                    step: step.to_string(),
                    pid: r.id.clone(),
                }
                .into());
            }
            if seen.contains(&r.id) {
                return Err(crate::decisions::error::Error::RepeatedDelegated {
                    id: id.to_string(),
                    step: step.to_string(),
                    pid: r.id.clone(),
                }
                .into());
            }
            seen.push(r.id.clone());
        }
        let lack: Vec<&str> = pending
            .iter()
            .filter(|p| !seen.contains(p))
            .map(String::as_str)
            .collect();
        if !lack.is_empty() {
            return Err(crate::decisions::error::Error::DelegatedMissing {
                id: id.to_string(),
                step: step.to_string(),
                lack: lack.join(", "),
            }
            .into());
        }
        for r in answers {
            apply_decision_in(
                &mut ds,
                id,
                AgentAnswer {
                    step,
                    mark: decisions::Mark::Delegated,
                    allowed: &[decisions::Mark::Delegated],
                    pid: &r.id,
                    decision: r.decision,
                    why: r.why,
                },
            )?;
        }
        s.save_decisions(&ds)?;
        Ok(())
    })?;
    Ok(())
}

pub(super) fn instructions_by_decision(id: &str, d: &decisions::Decision) -> String {
    let previous = d
        .history
        .iter()
        .rev()
        .find(|c| c.decision.as_deref() != d.decision.as_deref())
        .and_then(|c| c.decision.as_deref())
        .unwrap_or("no previous decision");
    let new = d.decision.as_deref().unwrap_or("no new decision");
    format!(
        "\n\nFix because of decision {}: before «{previous}», now «{new}». Update or remove each `ASSUMPTION({id}/{})` mark that no longer applies.",
        d.id, d.id
    )
}

/// A question about what the scope leaves out is closed as out of scope instead of researched.
/// Returns the job's decisions as they are after that.
fn close_if_outside_scope(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    p: &str,
    scope: &orquesta_domain::scope::Scope,
) -> crate::R<Vec<decisions::Decision>> {
    let ds = decisions_engine::load(root, id)?;
    let pid = question_number(p).map(|n| format!("Q-{n}"));
    let outside = ds.iter().any(|d| {
        d.mark == decisions::Mark::Open
            && Some(&d.id) == pid.as_ref()
            && scope.mentions_outside(&[&d.question, &d.depends]).is_some()
    });
    let Some(pid) = pid.filter(|_| outside) else {
        return Ok(ds);
    };
    decisions_engine::decide(owner, root, id, &pid, decisions::Output::OutOfScope)?;
    decisions_engine::load(root, id)
}

/// A research step resolves a question with evidence, without resuming the author or writing to the
/// project. Orquesta validates its `decision.yaml` and leaves the `investigada` mark.
pub fn research_question(
    root: &Path,
    id: &JobId,
    p: &str,
    harness: Harness,
    model: &str,
    environment: &Environment,
) -> Result<Run, Halt> {
    if let Some((t, _)) = p.trim().split_once('/') {
        return Err(crate::decisions::error::Error::InheritanceNotResearched {
            id: id.to_string(),
            hid: p.trim().to_string(),
            owner: t.to_string(),
        }
        .into());
    }
    let _lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::Research,
        &environment.origin,
    )?;
    let scope = super::read::load(root, id)?.scope;
    let ds = close_if_outside_scope(environment.owner(), root, id, p, &scope)?;
    let (pid, d) = researchable_question(id, p, &ds)?;
    reopen_with(
        environment.owner(),
        root,
        id,
        "research of a question",
        &_lock,
    )?;
    let dir = Project::new(root).job(id).questions("research");
    let dir_preg = Project::new(root).relative(&dir).display().to_string();
    let prompt = researcher_prompt(id, &pid, d, &dir_preg, &scope);
    let mounts = Mounts {
        reads: plan_reads(root, id)?.iter().map(PathBuf::from).collect(),
        questions: Some(dir.clone()),
        ..Mounts::with(Writes::Only(Vec::new()))
    };
    let validate = |_: &Run| researched_answer(id, &dir, &pid);
    let fix = |e: &str| {
        format!(
            "Your `{}` does not have the requested evidence: {e}.\n\nFix only that file: write `id: {pid}`, `decision` and `why` with file and line or document.",
            dir.join(orquesta_core::paths::DECISION).display()
        )
    };
    let name = next(environment.owner(), root, id, "research")?;
    let agent_request = AgentRequest {
        name: &name,
        harness,
        model,
        prompt: &prompt,
        resume: None,
        mounts: &mounts,
    };
    let (c, (decision, why)) = run_with_shape(
        root,
        id,
        &agent_request,
        environment,
        ShapeRules {
            validate: Box::new(validate),
            ask_fix: Box::new(fix),
            retry_name: None,
        },
    )?;
    apply_agent_decision(
        environment.owner(),
        root,
        id,
        AgentAnswer {
            step: "research",
            mark: decisions::Mark::Researched,
            allowed: &[
                decisions::Mark::Open,
                decisions::Mark::Delegated,
                decisions::Mark::Researched,
            ],
            pid: &pid,
            decision,
            why: Some(why),
        },
    )?;
    Ok(c)
}

/// What the step that finds out a question left behind. With an answer and evidence it is left
/// researched; without that it goes back to the person, with what was found, and it is not tried
/// again.
pub(super) fn apply_discovery(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    pid: &str,
) -> crate::R<()> {
    #[derive(Deserialize)]
    struct Found {
        #[serde(default)]
        decision: Option<String>,
        #[serde(default)]
        why: Option<String>,
        #[serde(default)]
        answers: Option<String>,
    }
    let rel = std::path::Path::new(&super::steps::discovery_dir(id, pid))
        .join(orquesta_core::paths::DECISION);
    let p = root.join(&rel);
    // Not being readable is not "no answer found": it decides whether the question goes back to the
    // person, so the error propagates. A shape that is not understood does count as no answer.
    let found: Option<Found> = agent::read_text(root, &rel, agent::CAP)
        .if_exists()?
        .and_then(|t| serde_saphyr::from_str(&t).discard(Discard::NotTheShape));
    let clean = |x: Option<String>| x.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    let (decision, why, answers) = match found {
        Some(h) => (clean(h.decision), clean(h.why), clean(h.answers)),
        None => (None, None, None),
    };
    let reason = why
        .clone()
        .unwrap_or_else(|| format!("the research left no answer in `{}`", p.display()));
    // Checking that it is still open and applying it go in one section: if the person answered it
    // while it was being researched, their answer is no longer open and what they decided prevails.
    crate::job::persistence::with_section(owner, root, id, |s| {
        let mut ds = s.load_decisions()?;
        let Some(i) = ds
            .iter()
            .position(|d| d.id == pid && d.mark == decisions::Mark::Open)
        else {
            return Ok(());
        };
        if let (Some(decision), Some(why)) = (decision.clone(), why.clone()) {
            apply_decision_in(
                &mut ds,
                id,
                AgentAnswer {
                    step: &decisions::discovering_step(pid),
                    mark: decisions::Mark::Researched,
                    allowed: &[decisions::Mark::Open],
                    pid,
                    decision,
                    why: Some(why),
                },
            )?;
        } else {
            let d = &mut ds[i];
            d.is_discovered = None;
            d.answers = answers.or(d.answers.take());
            d.why = Some(reason);
        }
        s.save_decisions(&ds)?;
        Ok(())
    })?;
    Ok(())
}

/// Removes `is_discovered` from a question that is still open, with the reason: it is no longer
/// tried to be found out, and the person sees it.
pub(super) fn return_to_person(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    pid: &str,
    answers: Option<String>,
    why: String,
) -> crate::R<()> {
    crate::job::persistence::with_section(owner, root, id, |s| {
        let mut ds = s.load_decisions()?;
        let Some(d) = ds
            .iter_mut()
            .find(|d| d.id == pid && d.mark == decisions::Mark::Open)
        else {
            return Ok(());
        };
        d.is_discovered = None;
        d.answers = answers.or(d.answers.take());
        d.why = Some(why);
        s.save_decisions(&ds)?;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests;
