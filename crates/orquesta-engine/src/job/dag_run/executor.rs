//! Executor of a node: it assembles the step, runs it with the corresponding harness and returns the
//! result and the growth request already validated. It does not decide what to launch or when to
//! halt; that belongs to the scheduler and the loop.

use super::super::assemble::assemble_step;
use super::super::control::Control;
use super::super::divergence::{DivergenceRequest, run_divergence};
use super::super::persistence::modify;
use super::super::research::{ResearchRequest, run_research};
use super::super::step::run_named_step;
use super::super::types::AgentStep;
use orquesta_core::JobId;
use orquesta_core::time::now_unix;

use super::super::progress::started_of;
use super::NodeOutcome;
use super::unchanged_of;
use super::validation::{NodeValidationInputs, validate_node_request};
use crate::R;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination;
use orquesta_domain::combination::{Combination, StepKind};
use orquesta_domain::roles;
use orquesta_env::environment::Environment;
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// The node already assembled and what the loop's thread read before launching it.
pub(super) struct Prepared<'a> {
    pub step: AgentStep<'a>,
    pub log: Option<String>,
    pub started: BTreeSet<String>,
    pub previous_alone: u32,
    pub with_max_cost: bool,
}

/// What the loop's thread passes to the executor to assemble the node.
pub(super) struct Entry<'c, 'a> {
    pub root: &'a Path,
    pub id: &'a JobId,
    pub c: &'c Combination,
    pub i: usize,
    pub catalog: &'a [roles::Role],
    pub active: &'a BTreeSet<usize>,
}

/// Assembles the step and gathers what its thread needs. The assembly error is reported on the
/// loop's thread, as before: the failed node is not written to `state.json`.
pub(super) fn prepare<'c>(owner: &orquesta_core::Owner, e: Entry<'c, '_>) -> R<Prepared<'c>> {
    let Entry {
        root,
        id,
        c,
        i,
        catalog,
        active,
    } = e;
    let decl = &c.steps()[i];
    let d = Project::new(root).job(id).dir();
    let t = super::super::read::load(root, id)?;
    if super::super::assemble::asks_questions(decl) {
        crate::decisions::reserve_block(owner, root, id, &decl.name)?;
    }
    let step = assemble_step(
        root,
        id,
        c,
        i,
        &t.author_session,
        t.baselines.as_ref(),
        catalog,
    )?;
    // The own ones are cleared by `mark_followed`; the inherited ones are measured against
    // `up_to_date_unix`. Both are considered seen when launching the step that receives them.
    if step.receives_decisions {
        crate::decisions::mark_followed(owner, root, id)?;
        modify(owner, root, id, |t| {
            t.up_to_date_unix = t.up_to_date_unix.max(now_unix());
            Ok(())
        })?;
    }
    let log =
        if decl.divergence_mode().is_some() || matches!(decl.kind, StepKind::Researches { .. }) {
            None
        } else {
            Some(super::super::logs::next(owner, root, id, &decl.name)?)
        };
    let started = started_of(c, &d, active, Some(&decl.name));
    Ok(Prepared {
        step,
        log,
        started,
        previous_alone: t.self_grown,
        with_max_cost: t.max_cost().is_some(),
    })
}

/// Everything a node needs to run. It is assembled on the loop's thread and passed to the node's thread.
pub(super) struct Assignment<'a> {
    pub root: &'a Path,
    pub id: &'a JobId,
    pub c: &'a Combination,
    pub decl: &'a combination::Step,
    pub step: &'a AgentStep<'a>,
    pub log: Option<&'a str>,
    pub control: &'a Control,
    pub environment: &'a Environment,
    pub started: &'a BTreeSet<String>,
    pub previous_alone: u32,
    pub with_max_cost: bool,
}

pub(super) fn execute(owner: &orquesta_core::Owner, e: &Assignment<'_>) -> NodeOutcome {
    let r = catch_unwind(AssertUnwindSafe(|| match e.decl.divergence_mode() {
        Some((mode, approaches)) => run_divergence(
            e.root,
            e.id,
            e.step,
            &DivergenceRequest {
                mode,
                approaches,
                control: e.control,
            },
            e.environment,
        ),
        None if matches!(e.decl.kind, StepKind::Researches { .. }) => run_research(
            owner,
            e.root,
            e.id,
            e.step,
            &ResearchRequest {
                c: e.c,
                decl: e.decl,
                control: e.control,
            },
            e.environment,
        ),
        None => run_named_step(e.root, e.id, e.step, e.log, e.environment),
    }))
    .discard(Discard::Accessory)
    .unwrap_or_else(|| {
        Err(crate::job::dag_run::error::Error::NodeWithoutThread {
            name: e.decl.name.clone(),
            id: e.id.to_string(),
        }
        .into())
    });
    match r {
        Ok(run) => {
            let unchanged = e
                .log
                .is_some_and(|l| unchanged_of(&Project::new(e.root).job(e.id), l));
            let inputs = NodeValidationInputs {
                c: e.c,
                decl: e.decl,
                step: e.step,
                run: &run,
                started: e.started,
                unchanged,
                previous_alone: e.previous_alone,
                with_max_cost: e.with_max_cost,
            };
            let request = validate_node_request(e.root, e.id, &inputs, e.environment);
            NodeOutcome {
                run: Ok(run),
                request,
                unchanged,
            }
        }
        Err(f) => NodeOutcome {
            run: Err(f),
            request: None,
            unchanged: false,
        },
    }
}
