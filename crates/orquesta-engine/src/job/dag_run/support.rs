//! Support pieces of the scheduler: persisting the state and the job, reading the last log of a
//! step, validating the instrument that already ran, and assembling the agents that retry baselines.

use super::super::assemble::assemble_step;
use super::super::persistence::{Section, transaction};
use super::super::progress::DagState;
use super::super::progress::step_fingerprint;
use super::super::read::approved_plan;
use super::super::types::Halt;
use super::super::verification::BaselineAgent;
use super::planner::{self, InstrumentDecision, InstrumentMark};
use crate::R;
use crate::decisions as decisions_engine;
use orquesta_core::JobId;
use orquesta_core::paths::OpenJob;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{self, Combination};
use orquesta_domain::decisions;
use orquesta_domain::job::Job;
use orquesta_domain::roles;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// Saves the per-node state in a transaction.
pub(super) fn persist(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    state: &DagState,
) -> Result<(), Halt> {
    transaction(owner, root, id, |s| {
        s.save_dag(state);
        Ok(())
    })
}

/// Saves the per-node state and applies `f` to the job re-read, in a transaction: what another
/// operation changed in the job is kept.
pub(super) fn persist_with(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    state: &DagState,
    f: impl FnOnce(&mut Job),
) -> Result<(), Halt> {
    transaction(owner, root, id, |s| persist_in(s, state, f))
}

/// Like [`persist_with`], inside a section already taken.
pub(super) fn persist_in(
    s: &Section,
    state: &DagState,
    f: impl FnOnce(&mut Job),
) -> Result<(), Halt> {
    s.save_dag(state);
    let mut t = s.load_job().map_err(Halt::failure)?;
    f(&mut t);
    s.save_job(&t).map_err(Halt::failure)?;
    Ok(())
}

pub(super) fn unchanged_of(t: &OpenJob, run: &str) -> bool {
    orquesta_core::file::read_text(t.change(run))
        .for_view()
        .and_then(|t| serde_json::from_str::<Value>(&t).discard(Discard::SafeSide))
        .and_then(|v| v.get("files").and_then(Value::as_array).map(Vec::is_empty))
        .unwrap_or(false)
}

/// The agents that retry the baselines of a batch, in the order their steps finished.
pub(super) fn baseline_agents(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    c: &Combination,
    catalog: &[roles::Role],
    state: &DagState,
) -> R<Vec<BaselineAgent>> {
    let t = super::super::read::load(root, id)?;
    let mut out = Vec::with_capacity(state.pending_baselines.len());
    for name in &state.pending_baselines {
        let i = c
            .steps()
            .iter()
            .position(|p| &p.name == name)
            .ok_or_else(
                || crate::job::dag_run::error::Error::DagBaselineWithoutStep {
                    id: id.to_string(),
                    name: name.clone(),
                },
            )?;
        let step = assemble_step(
            root,
            id,
            c,
            i,
            &t.author_session,
            t.baselines.as_ref(),
            catalog,
        )?;
        if step.receives_decisions {
            crate::decisions::mark_followed(owner, root, id)?;
        }
        let session = state
            .nodes
            .get(name)
            .and_then(|n| n.session.clone())
            .unwrap_or_default();
        out.push(BaselineAgent {
            harness: step.harness,
            model: step.model.to_string(),
            session,
            mounts: step.mounts,
        });
    }
    Ok(out)
}

/// The steps that left some question that blocks: their dependents wait for the decision.
/// An unreadable plan or unreadable decisions are an error: taking them as "no questions" would
/// dispatch the dependents that had to wait (8r, A5).
pub(super) fn steps_with_questions(root: &Path, id: &JobId) -> R<BTreeSet<String>> {
    let approved = approved_plan(root, id)?;
    Ok(decisions_engine::current(root, id)?
        .into_iter()
        .filter(|d| decisions::blocks(d, approved.as_ref()))
        .map(|d| d.step)
        .collect())
}

/// An instrument already fulfilled is not run again. Returns `true` if it skipped it; `false` if it
/// has to be executed. Changing its name or its declaration after it ran is an error, as in the linear
/// chain: the implementation already exists and checking again that it fails is not possible.
pub(super) fn skip_instrument(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    d: &Path,
    (c, p): (&Combination, &combination::Step),
    state: &mut DagState,
) -> Result<bool, Halt> {
    let instruments = crate::store::progress_of(d).instruments;
    let read = match instruments.get(&p.name) {
        Some(h) if *h == step_fingerprint(p) => InstrumentMark::Valid,
        Some(_) => InstrumentMark::Invalid,
        None if !instruments.is_empty() => InstrumentMark::OtherRun,
        None => InstrumentMark::NoMark,
    };
    match planner::decide_instrument(read) {
        InstrumentDecision::Execute => Ok(false),
        InstrumentDecision::Skip => {
            state.meet(c, &p.name);
            persist(owner, root, id, state)?;
            Ok(true)
        }
        InstrumentDecision::DeclarationChange => Err(
            crate::job::dag_run::error::Error::InstrumentDeclarationChanged {
                name: p.name.clone(),
                id: id.to_string(),
            }
            .into(),
        ),
        InstrumentDecision::NameChange => {
            Err(crate::job::dag_run::error::Error::InstrumentNameChanged {
                name: p.name.clone(),
                id: id.to_string(),
            }
            .into())
        }
    }
}
