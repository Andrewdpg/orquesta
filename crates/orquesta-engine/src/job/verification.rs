use super::agent::{AgentRequest, run};
use super::lock::take_in_progress;
use super::logs::{next, step_rejection};
use super::persistence::{modify, with_section};
use super::progress::{DagState, NodeState};
use super::prompts::PROMPT_BASELINES;
use super::read::is_writer;
use super::read::load;
use super::snapshots::snapshot;
use super::types::{Halt, Stoppage};
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_domain::job::Stage;

use crate::R;
use crate::baselines;
use orquesta_core::file::write_atomic;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::{CheckDetail, Last, Outcome};
use orquesta_domain::combination::Combination;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::check::Failure;
use orquesta_env::container::Mounts;
use orquesta_env::environment::Environment;
use orquesta_env::origin::Origin;
use std::collections::BTreeMap;
use std::path::Path;

/// A step that finished writing and waits for the baselines, with what is needed to retry them in
/// its own session.
pub(super) struct BaselineAgent {
    pub harness: Harness,
    pub model: String,
    pub session: String,
    pub mounts: Mounts,
}

/// Runs the baselines only once for all the steps that finished while no writers were in flight.
/// If they come out red, it retries alternating the sessions of those steps, in the order in which
/// they finished, with the declaration's total cap of attempts.
pub(super) fn verify_pending_baselines(
    root: &Path,
    id: &JobId,
    c: &mut Run,
    agents: &[BaselineAgent],
    before: Option<&BTreeMap<String, u64>>,
    environment: &Environment,
) -> crate::R<(Outcome, Option<Failure>)> {
    let b = baselines::read(root)?.filter(baselines::Baselines::verifies);
    let Some(b) = b else {
        forget_baselines(environment.owner(), root, id)?;
        if load(root, id)?.require_verification {
            return Ok((
                Outcome::CouldNot {
                    reason: cannot_verify(),
                    check: None,
                },
                None,
            ));
        }
        return Ok((Outcome::Pass, None));
    };
    let b = b.for_scope(&load(root, id)?.scope);
    if let Some(previous) = outcome_if_unchanged(root, id, before) {
        return Ok(previous);
    }
    let d = Project::new(root).job(id).dir();
    let start = already_red(root, id)?;
    let skip = skipped(root, id, start.as_deref());
    let measure =
        |label: String| baselines::check_except(root, &d, &label, &b, &environment.origin, &skip);
    let (mut outcome, mut failure) = measure(next(environment.owner(), root, id, "bases")?);
    let mut remaining = b.attempts;
    let mut turn = 0usize;
    while let Outcome::NotMet { reason, .. } = outcome.clone() {
        if remaining == 0 || agents.is_empty() {
            break;
        }
        remaining -= 1;
        let a = &agents[turn % agents.len()];
        turn += 1;
        let prompt = format!("{PROMPT_BASELINES}\n\nThe last failure was:\n{reason}");
        let name = next(environment.owner(), root, id, "bases")?;
        let request = AgentRequest {
            name: &name,
            harness: a.harness,
            model: &a.model,
            prompt: &prompt,
            resume: (!a.session.is_empty()).then_some(a.session.as_str()),
            mounts: &a.mounts,
        };
        match run(root, id, &request, environment) {
            Ok(reintento) => {
                absorb(c, reintento);
                (outcome, failure) = measure(next(environment.owner(), root, id, "bases")?);
            }
            // The cost cap is not a failure of the baselines: it stops and the last result stays.
            Err(Halt::Stopped(Stoppage::Gate(_))) => break,
            Err(f) => {
                modify(environment.owner(), root, id, |t| {
                    t.baselines = Some(last_run(&outcome, &start));
                    Ok(())
                })?;
                return Err(crate::job::error::Error::BaselineRetryNotLaunched {
                    id: id.to_string(),
                    reason: f.to_string(),
                }
                .into());
            }
        }
    }
    // The rejection is derived and the job confirms: they go in the same section, the derived one first.
    with_section(environment.owner(), root, id, |s| {
        if !c.rejections.is_empty() {
            let r = step_rejection(&Project::new(root).job(id), "bases");
            write_atomic(&r, &format!("paso `bases`: {}\n", c.rejections.join("\n")))?;
        }
        let mut t = s.load_job()?;
        t.baselines = Some(last_run(&outcome, &start));
        s.save_job(&t)?;
        Ok(())
    })?;
    Ok((outcome, failure))
}

/// Why a job that requires verification pauses when the project has nothing to verify it with.
fn cannot_verify() -> orquesta_core::Text {
    orquesta_core::Text::new(
        "this job requires verification and the project declares no checks to run (.orquesta/baselines.yaml)",
        "esta tarea exige verificación y el proyecto no declara comprobaciones para correr (.orquesta/baselines.yaml)",
    )
}

/// Without changes there is nothing new to measure: the previous result counts, if there was one.
/// `None` when there were changes, or when the state could not be read, and then it has to be measured.
fn outcome_if_unchanged(
    root: &Path,
    id: &JobId,
    before: Option<&BTreeMap<String, u64>>,
) -> Option<(Outcome, Option<Failure>)> {
    let before = before?;
    let now = snapshot(root, &[]).discard(Discard::SafeSide)?;
    if &now != before {
        return None;
    }
    let previous = load(root, id)
        .discard(Discard::SafeSide)?
        .baselines
        .as_ref()
        .map(|u| u.outcome.clone())
        .unwrap_or(Outcome::Pass);
    Some((previous, None))
}

/// The result of the baselines with the time at which it was measured. What was red at the start
/// travels with every later result: it is how the job knows which red is not its own.
fn last_run(outcome: &Outcome, already_red: &Option<Vec<CheckDetail>>) -> Last {
    Last {
        outcome: outcome.clone(),
        unix: orquesta_core::now_unix(),
        already_red: already_red.clone(),
    }
}

/// The checks not run to judge the job: red at its start, or accepted red by the person.
fn skipped(root: &Path, id: &JobId, start: Option<&[CheckDetail]>) -> Vec<String> {
    let accepted = crate::store::accepted_bases_of(&Project::new(root).job(id).dir());
    start
        .iter()
        .flat_map(|c| c.iter().map(|c| c.name.clone()))
        .chain(accepted.into_iter().map(|a| a.check))
        .collect()
}

/// The checks that were red when the job started; `None` if the start was not measured.
fn already_red(root: &Path, id: &JobId) -> crate::R<Option<Vec<CheckDetail>>> {
    Ok(load(root, id)?.baselines.and_then(|l| l.already_red))
}

/// Measures the baselines once on the untouched tree, before the first step that writes the
/// project: what is red there is the project's problem, so it does not halt the job and no agent is
/// sent to fix it. Not measured again once recorded, nor once a writer has started (the tree is no
/// longer the starting one), nor when no step writes the project (nothing would be judged).
pub(super) fn measure_start(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    c: &Combination,
    state: &DagState,
    origin: &Origin,
) -> crate::R<()> {
    let Some(b) = baselines::read(root)?.filter(baselines::Baselines::verifies) else {
        return Ok(());
    };
    let b = b.for_scope(&load(root, id)?.scope);
    if already_red(root, id)?.is_some() {
        return Ok(());
    }
    let writers = c
        .steps()
        .iter()
        .filter(|p| is_writer(p))
        .collect::<Vec<_>>();
    let untouched = writers.iter().all(|p| {
        state
            .nodes
            .get(&p.name)
            .is_none_or(|n| n.state == NodeState::Pending)
    });
    if writers.is_empty() || !untouched {
        return Ok(());
    }
    let d = Project::new(root).job(id).dir();
    let Some(red) = baselines::red_checks(root, &d, &next(owner, root, id, "start")?, &b, origin)
    else {
        return Ok(());
    };
    modify(owner, root, id, |t| {
        t.baselines = Some(last_run(&Outcome::Pass, &Some(red)));
        Ok(())
    })
}

/// Adds what the author's retry contributes to the command's result: what was rejected is not lost
/// and the time and the closing count all the attempts. The final text is that of the last attempt.
fn absorb(c: &mut Run, mut other: Run) {
    c.closed |= other.closed;
    if !other.final_text.is_empty() {
        c.final_text = std::mem::take(&mut other.final_text);
    }
    c.absorb(other);
}

/// A project that no longer declares baselines cannot keep the red of a previous declaration.
pub(super) fn forget_baselines(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    // Without a change, the section does not write.
    modify(owner, root, id, |t| {
        t.baselines = None;
        Ok(())
    })
}

/// Runs the project's baselines without launching any agent and records the result. It serves to
/// check by hand and, later, to unblock a combination halted by the baselines.
pub fn check(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    origin: &Origin,
) -> crate::R<Outcome> {
    let t = load(root, id)?;
    if t.kind.is_preparation() {
        return Err(crate::job::error::Error::IsPreparation { id: id.to_string() }.into());
    }
    let _lock = take_in_progress(owner, root, id, Operation::Verify, origin)?;
    let b = match baselines::read(root)? {
        Some(b) if b.verifies() => b,
        _ => {
            forget_baselines(owner, root, id)?;
            return Err(crate::baselines::error::Error::ProjectWithoutBaselines.into());
        }
    }
    .for_scope(&t.scope);
    let d = Project::new(root).job(id).dir();
    let start = t.baselines.as_ref().and_then(|l| l.already_red.clone());
    let skip = skipped(root, id, start.as_deref());
    let (outcome, _) = baselines::check_except(
        root,
        &d,
        &next(owner, root, id, "bases")?,
        &b,
        origin,
        &skip,
    );
    let _ = super::read::load(root, id)?;
    super::persistence::with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        // The red of the baselines lives in the DAG state, not in the stage: if they now pass, it is
        // cleared and the job goes back to ready or to run depending on what is missing. A halt for
        // permissions or a gate has no pending baselines and is not touched.
        if t.stage() == Stage::Halted
            && let Some(stage) =
                super::progress::reconcile_baselines(s, root, id, !outcome.failing())?
        {
            t.go_back_to(stage);
        }
        t.baselines = Some(last_run(&outcome, &start));
        s.save_job(&t)?;
        Ok(())
    })?;
    Ok(outcome)
}
