use super::super::approval::{approve_combination_in, approve_output_in, combination_changed};
use super::super::lock::take_in_progress;
use super::super::logs::require_no_rejections;
use super::super::persistence::with_section;
use super::super::read::{approved_plan, load, require};
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_domain::job::{Approval, Stage};

use super::common::read_plan;
use crate::R;
use crate::{baselines, decisions as decisions_engine};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::Outcome;
use orquesta_domain::decisions;
use orquesta_domain::floor;
use orquesta_domain::verb::Verb;
use orquesta_env::origin::Origin;
use std::path::Path;

/// Approves the job's combination or result according to its stage. `confirm_models` is the rule that
/// what waits for approval was confirmed by the person; it runs once the job is locked.
pub fn approve(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    seen: bool,
    origin: &Origin,
    confirm_models: impl FnOnce() -> R<()>,
) -> R<()> {
    // Read before the lock only to keep the error of a job that does not exist; the state being
    // modified is read again once it is under the data lock.
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Approve, origin)?;
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        require(Verb::ApproveCombination, &t, id)?;
        // Under the lock: what the early check of the caller saw may have been edited since.
        confirm_models()?;
        if t.stage() == Stage::Run && combination_changed(root, id)? {
            t.propose();
            crate::links::require_origins_not_halted(&t.part_of, id)?;
            return approve_combination_in(s, root, id, &mut t, true).map(|_| ());
        }
        match t.stage() {
            Stage::Proposal => {
                crate::links::require_origins_not_halted(&t.part_of, id)?;
                return approve_combination_in(s, root, id, &mut t, true).map(|_| ());
            }
            Stage::Wait => return approve_output_in(s, root, id, &mut t),
            _ => {}
        }
        // Approving the plan does not look at questions; the result does.
        let ds = decisions_engine::current(root, id)?;
        let unconfirmed: Vec<String> = decisions::unconfirmed(&ds)
            .iter()
            .map(|d| d.id.clone())
            .collect();
        let halts: Vec<&str> = decisions::block_approval(&ds, approved_plan(root, id)?.as_ref())
            .iter()
            .map(|d| d.id.as_str())
            .collect();
        if !halts.is_empty() && !seen {
            return Err(crate::job::cycle::error::Error::ApprovalWithPending {
                id: id.to_string(),
                ids: halts.join(", "),
            }
            .into());
        }
        // No step that writes can be left without review afterwards, even if the plan has already run.
        let c = read_plan(root, id)?;
        floor::check(&c).map_err(|errors| crate::job::cycle::error::Error::PlanNotApproving {
            id: id.to_string(),
            errors,
        })?;
        require_no_rejections(root, id, seen)?;
        // An old result does not halt the approval if the project no longer declares baselines that verify.
        if t.baselines.is_some()
            && let Some(b) = baselines::read(root).discard(Discard::SafeSide)
            && !b.is_some_and(|b| b.verifies())
        {
            t.baselines = None;
        }
        let failing_baselines = t.baselines.as_ref().and_then(|u| match &u.outcome {
            Outcome::Pass => None,
            Outcome::NotMet { reason, .. } | Outcome::CouldNot { reason, .. } => {
                Some(reason.clone())
            }
        });
        if let Some(reason) = &failing_baselines
            && !seen
        {
            return Err(crate::job::cycle::error::Error::BaselinesRed {
                id: id.to_string(),
                reason: reason.clone(),
            }
            .into());
        }
        let unix = orquesta_core::now_unix();
        let by = orquesta_env::origin::user().unwrap_or_else(|| "unknown".into());
        t.approve(Approval {
            by,
            unix,
            failing_baselines,
            unconfirmed,
        });
        // The snapshot goes first: if it fails, the job stays unapproved and it can be retried.
        crate::links::save_snapshot(root, id, unix)?;
        s.save_job(&t)?;
        // What the review found and nobody answered stays on record: approving is not forgetting it.
        let open = super::super::rounds::open_findings(root, id);
        s.with_state(|st| st.observations = open);
        Ok(())
    })?;
    Ok(())
}
