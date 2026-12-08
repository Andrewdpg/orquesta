use super::super::lock::take_in_progress;
use super::super::logs::require_no_rejections;
use super::super::persistence::require_job;
use super::super::questions::{instructions_by_decision, question_number};
use super::super::read::{load, require};
use super::super::steps::{add, author_reads, author_writes, job_step, unique_name};
use super::super::types::Halt;
use super::common::read_plan;
use super::common::require_no_open_short_question;
use super::common::{FIX_TASK, publish_and_run};
use crate::baselines;
use crate::decisions as decisions_engine;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{DeclaredShape, Session};
use orquesta_domain::run::Run;
use orquesta_domain::verb::Verb;
use orquesta_env::environment::Environment;
use std::path::Path;

pub fn fix(
    root: &Path,
    id: &JobId,
    message: Option<&str>,
    decision: Option<&str>,
    seen: bool,
    env: &Environment,
) -> Result<Run, Halt> {
    require_job(root, id)?;
    let _lock = take_in_progress(env.owner(), root, id, Operation::Fix, &env.origin)?;
    let t = load(root, id)?;
    require_no_open_short_question(root, id)?;
    require(Verb::Fix, &t, id)?;
    // The answer to a question is new information; anything else spends a round.
    if decision.is_none() {
        super::super::rounds::require_not_blocked(root, id)?;
        super::super::rounds::require_rounds(root, id)?;
    }
    require_no_rejections(root, id, seen)?;
    baselines::read(root)?;
    let c = read_plan(root, id)?;
    if !c.steps().iter().any(|p| p.shape == DeclaredShape::Review) {
        return Err(crate::job::error::Error::WithoutReview { id: id.to_string() }.into());
    }
    let mut task = FIX_TASK.to_string();
    if let Some(m) = message {
        task.push_str(&format!(
            "\n\nThe person's decisions:\n{m}\n\nThese are the person's decisions and they take precedence over what the review leaves open: apply them even if a finding proposes something else."
        ));
    }
    let mut fix_of = None;
    let session = match decision {
        Some(p) => {
            let n = question_number(p).ok_or_else(|| {
                crate::decisions::error::Error::QuestionNotId {
                    id: id.to_string(),
                    value: p.to_string(),
                }
            })?;
            let pid = format!("Q-{n}");
            let ds = decisions_engine::load(root, id)?;
            let d = ds.iter().find(|d| d.id == pid).ok_or_else(|| {
                crate::decisions::error::Error::QuestionNotFoundRegistry {
                    id: id.to_string(),
                    pid: pid.clone(),
                }
            })?;
            task.push_str(&instructions_by_decision(id, d));
            fix_of = Some(pid);
            Session::New
        }
        None => Session::Author,
    };
    // The fix's message replaces the author's: if it does not leave a new one, the deterministic
    // one counts and not the one that described what came before.
    if let Some(a) = c
        .steps()
        .iter()
        .find(|p| p.is_author() && p.shape != DeclaredShape::Review)
    {
        orquesta_core::file::delete_if_exists(
            // ignored: cleanup of a previous mark; it is rewritten anyway
            Project::new(root)
                .job(id)
                .commit()
                .join(format!("{}.yaml", a.name)),
        )
        .ignore(Discard::Cleanup);
    }
    let name = unique_name(&c, "fix");
    // The fix may follow the author's session: from the policy it takes only the model, and only if
    // it is from the same harness.
    let policy = orquesta_env::models::read(root);
    let model = policy
        .for_role("fix")
        .filter(|r| r.harness.is_none_or(|a| a == t.harness))
        .map_or(t.model.as_str(), |r| r.model.as_str());
    let mut step = job_step(super::super::steps::JobStepDeclaration {
        name,
        session,
        task,
        writes: author_writes(&c),
        reads: author_reads(&c),
        harness: t.harness,
        model,
        shape: DeclaredShape::Answer,
    });
    step.decision = fix_of.clone();
    let c = add(c, step)?;
    let run = publish_and_run(root, id, &c, true, _lock, env)?;
    if let Some(pid) = fix_of {
        decisions_engine::mark_fixed(env.owner(), root, id, &pid)?;
    }
    Ok(run)
}
