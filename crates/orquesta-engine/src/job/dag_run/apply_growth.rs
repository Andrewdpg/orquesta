//! Application of growth requests: what can be applied alone and what awaits the approval of a
//! person.

use super::super::growth;
use super::super::persistence::{transaction, with_section};
use super::super::registry::{changed_lines, record_by};
use super::super::types::Halt;
use crate::store::Plan;
use orquesta_core::JobId;
use orquesta_core::time::now_unix;

use super::super::progress::{DagState, NodeState, started_of};
use crate::R;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::Combination;
use orquesta_domain::job::Job;
use std::collections::BTreeSet;
use std::path::Path;

const NAME: &str = "orquesta";

pub(super) fn discard_request(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    asked: &str,
    request: Option<&growth::Request>,
    reason: orquesta_core::Text,
) {
    let p = Project::new(root)
        .job(id)
        .grow()
        .join(format!("{asked}.yaml"));
    orquesta_core::file::delete_if_exists(&p).ignore(Discard::Cleanup); // ignored: old proposal; rewritten anyway
    let line = growth::History {
        asked: asked.to_string(),
        why: request.map(|p| p.why.clone()).unwrap_or_default(),
        steps: request
            .map(|p| p.steps.iter().map(|q| q.name.clone()).collect())
            .unwrap_or_default(),
        outcome: growth::HistoryOutcome::Discarded,
        reason: Some(reason),
        unix: now_unix(),
    };
    // The growth history is best-effort; it is not the job's activity.
    growth::record_history(owner, root, id, &line).discard(Discard::Accessory);
}

fn discard_pending(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    pending: &growth::Pending,
    reason: orquesta_core::Text,
) -> R<()> {
    growth::resolve_pending(
        owner,
        root,
        id,
        pending,
        growth::HistoryOutcome::Discarded,
        Some(reason),
    )
}

pub(super) fn finish_pending(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    c: &Combination,
    state: &mut DagState,
    d: &Path,
) -> Result<Option<orquesta_core::Text>, Halt> {
    let pending = growth::read_pending(root, id)?;
    if pending.is_empty() {
        return Ok(None);
    }
    let t_disco = super::super::read::load(root, id).map_err(Halt::failure)?;
    let started = started_of(c, d, &BTreeSet::new(), None);
    let mut plan = c.clone();
    let mut applied = Vec::new();
    for mut pending in pending {
        let Some(asked) = plan.steps().iter().find(|p| p.name == pending.asked) else {
            discard_pending(
                owner,
                root,
                id,
                &pending,
                orquesta_core::Text::new(
                    format!(
                        "the plan no longer has step `{}` that asked to grow",
                        pending.asked
                    ),
                    format!(
                        "el plan ya no tiene el paso `{}` que pidió crecer",
                        pending.asked
                    ),
                ),
            )?;
            continue;
        };
        let (harness, model) = asked
            .agent()
            .map(|a| (a.harness, a.model.clone()))
            .unwrap_or((t_disco.harness, t_disco.model.clone()));
        let cx = growth::GrowInputs {
            root,
            asked: &pending.asked,
            started: &started,
            unchanged: pending.unchanged,
            previous_alone: t_disco.self_grown,
            with_max_cost: t_disco.max_cost().is_some(),
            harness,
            model: &model,
            id,
        };
        match growth::apply_pending(&plan, &pending, &cx) {
            Ok(growth) => {
                pending.added = growth.added.clone();
                plan = growth.plan;
                applied.push(pending);
            }
            Err(e) => discard_pending(owner, root, id, &pending, orquesta_core::Text::of(&e))?,
        }
    }
    if applied.is_empty() {
        growth::delete_pending(owner, root, id)?;
        state.retained.clear();
        crate::job::progress::save_alone(owner, state, &Project::new(root).job(id))?;
        return Ok(None);
    }
    let text = serde_saphyr::to_string(&plan).map_err(|source| {
        crate::job::error::Error::GrowthNotSerialized {
            id: id.to_string(),
            source: Box::new(source),
        }
    })?;
    transaction(owner, root, id, |s| {
        s.propose_plan(&text);
        growth::write_pending_in(s, &applied);
        super::support::persist_in(s, state, Job::propose)
    })?;
    Ok(Some(orquesta_core::Text::new(
        format!("`{id}` asked for steps that write: review them and approve"),
        format!("`{id}` pidió pasos que escriben: revísalos y aprueba"),
    )))
}

pub(super) struct GrowthAloneInputs<'a> {
    pub request: &'a growth::Request,
    pub asked: &'a str,
    pub unchanged: bool,
    pub started: &'a BTreeSet<String>,
}

/// A growth that is not alone stays pending: a person approves it. The steps that depend on the one
/// that asked are retained and the request is saved for later.
fn leave_pending(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    state: &mut DagState,
    current: &Combination,
    ctx: &GrowthAloneInputs<'_>,
    growth: &growth::Growth,
) -> R<()> {
    let GrowthAloneInputs {
        request,
        asked,
        unchanged,
        ..
    } = *ctx;
    if growth.retains {
        for name in growth::transitive_dependents(current, asked) {
            if state.nodes.get(&name).map(|n| n.state) != Some(NodeState::Done) {
                state.retained.insert(name);
            }
        }
    }
    let pending = growth::Pending {
        asked: asked.to_string(),
        unchanged,
        why: request.why.clone(),
        keep_going: request.keep_going,
        steps: request.steps.clone(),
        insert_before: request.insert_before.clone(),
        added: growth.added.clone(),
    };
    let line = growth::History {
        asked: asked.to_string(),
        why: request.why.clone(),
        steps: request.steps.iter().map(|q| q.name.clone()).collect(),
        outcome: growth::HistoryOutcome::Pending,
        reason: None,
        unix: now_unix(),
    };
    growth::save_pending(owner, root, id, &pending, &line)?;
    let p = Project::new(root)
        .job(id)
        .grow()
        .join(format!("{asked}.yaml"));
    orquesta_core::file::delete_if_exists(&p).ignore(Discard::Cleanup); // ignored: old proposal; rewritten anyway
    Ok(())
}

/// The grown plan is written in a single step: first the derived plan, then `job.yaml`, and
/// the activity at the end.
fn write_grown_plan(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    asked: &str,
    growth: &growth::Growth,
) -> R<()> {
    let text = serde_saphyr::to_string(&growth.plan).map_err(|source| {
        crate::job::error::Error::GrowthNotSerialized {
            id: id.to_string(),
            source: Box::new(source),
        }
    })?;
    // A single transaction: the grown plan (draft, proposed and approved), the job and the registry.
    with_section(owner, root, id, |s| {
        let previous = s.plan(Plan::Draft).unwrap_or_default();
        s.propose_plan(&text);
        s.save_plan(Plan::Approved, Some(text.clone()));
        let changed = changed_lines(&previous, &text);
        let mut t = s.load_job()?;
        t.self_grown = t.self_grown.saturating_add(growth.new_reads);
        let reason = format!("growth requested by `{asked}`");
        let by = format!("{NAME} (growth requested by `{asked}`)");
        // The registry entry goes after the job: if the process dies before, the line is missing;
        // a line that had no effect never appears.
        let confirmed = s.save_job(&t)?;
        record_by(
            &confirmed,
            super::super::registry::ApprovalDetail {
                what: "combination",
                outcome: "growth",
                changed,
                by: &by,
                reason: Some(&reason),
            },
        )
    })
}

pub(super) fn apply_growth_alone(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    current: &mut Combination,
    state: &mut DagState,
    ctx: &GrowthAloneInputs<'_>,
) -> R<bool> {
    let GrowthAloneInputs {
        request,
        asked,
        unchanged,
        started,
    } = *ctx;
    let t_disco = super::super::read::load(root, id)?;
    let (harness, model) = current
        .steps()
        .iter()
        .find(|p| p.name == asked)
        .and_then(|p| p.agent())
        .map(|a| (a.harness, a.model.clone()))
        .unwrap_or((t_disco.harness, t_disco.model.clone()));
    let cx = growth::GrowInputs {
        root,
        asked,
        started,
        unchanged,
        previous_alone: t_disco.self_grown,
        with_max_cost: t_disco.max_cost().is_some(),
        harness,
        model: &model,
        id,
    };
    let ta = Project::new(root).job(id);
    let on_disk = crate::combination::read(
        root,
        &crate::store::plan(&ta, Plan::Draft)?.unwrap_or_default(),
    )
    .map_err(|source| crate::job::error::Error::PlanUnreadable {
        path: crate::store::path(&ta).join(Plan::Draft.name()),
        source: Box::new(source),
    })?;
    if &on_disk != current {
        return Err(crate::job::dag_run::error::Error::GrowthCombinationChanged.into());
    }
    let growth = growth::apply(current, request, &cx)?;
    if !growth.alone {
        leave_pending(owner, root, id, state, current, ctx, &growth)?;
        return Ok(false);
    }
    write_grown_plan(owner, root, id, asked, &growth)?;
    let line = growth::History {
        asked: asked.to_string(),
        why: request.why.clone(),
        steps: growth.added.clone(),
        outcome: growth::HistoryOutcome::Applied,
        reason: None,
        unix: now_unix(),
    };
    growth::record_history(owner, root, id, &line)?;
    let p = Project::new(root)
        .job(id)
        .grow()
        .join(format!("{asked}.yaml"));
    orquesta_core::file::delete_if_exists(&p).ignore(Discard::Cleanup); // ignored: old proposal; rewritten anyway
    *current = growth.plan;
    Ok(true)
}
