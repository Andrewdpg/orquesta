//! A job's cost cap: validating it and setting it from a command.

use crate::R;
use crate::job::Operation;
use crate::job::read::load;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_env::origin::Origin;
use std::path::Path;

/// The `--max-cost` of a command on an existing job: raises or lowers the cap and it is saved.
/// The cost cap, if one came, meets the domain rule. `set_max_cost` and the creation of a job both
/// require it: every edge (CLI or UI) goes through one of the two.
pub(crate) fn validate_max_cost(max_cost: Option<f64>) -> R<()> {
    match max_cost {
        Some(value) if !orquesta_domain::job::valid_cost_cap(value) => {
            Err(crate::job::error::Error::InvalidMaxCost { value }.into())
        }
        _ => Ok(()),
    }
}

pub fn set_max_cost(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    max_cost: Option<f64>,
    origin: &Origin,
) -> R<()> {
    let Some(max_cost) = max_cost else {
        return Ok(());
    };
    validate_max_cost(Some(max_cost))?;
    // Read before the lock only to keep the error of a job that does not exist; the state being
    // modified is read again once it is under the lock.
    let _ = load(root, id)?;
    let _lock = crate::job::lock::take_in_progress(owner, root, id, Operation::MaxCost, origin)?;
    crate::job::persistence::modify(owner, root, id, |t| {
        if t.max_cost() != Some(max_cost) {
            t.set_cap(Some(max_cost))
                .map_err(|e| crate::job::error::Error::InvalidMaxCost { value: e.value })?;
        }
        Ok(())
    })?;
    Ok(())
}

/// `--harness/--model` of a command on an existing job: the author steps it adds from now on (catch-up,
/// fix, continue) use them. Only the job's choice changes; steps already in the plan keep theirs.
/// Without `model`, a new harness takes the configured default model (the old one is for another harness).
pub fn set_agent(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    harness: Option<orquesta_domain::harness::Harness>,
    model: Option<&str>,
    origin: &Origin,
) -> R<()> {
    if harness.is_none() && model.is_none() {
        return Ok(());
    }
    let current = load(root, id)?;
    let (harness, model) = match (harness, model) {
        (Some(h), m) if h != current.harness => orquesta_env::config::resolve(Some(h), m)?,
        (_, Some(m)) => (current.harness, m.to_string()),
        _ => return Ok(()),
    };
    let _lock = crate::job::lock::take_in_progress(owner, root, id, Operation::Agent, origin)?;
    crate::job::persistence::modify(owner, root, id, |t| {
        t.harness = harness;
        t.model = model.clone();
        Ok(())
    })?;
    // The steps still pending or failed in the plan (a failed catch-up runs again before the new one)
    // would go on with the old agent: they take the new one too. Done steps keep theirs.
    let t = Project::new(root).job(id);
    if let Some(text) = crate::store::plan(&t, crate::store::Plan::Draft)? {
        let done = crate::store::progress_of(&t.dir());
        let c = crate::combination::read(root, &text)?.edit_steps(|steps| {
            for step in steps.iter_mut().filter(|x| !done.dag.done(&x.name)) {
                step.set_model(Some(harness), &model);
            }
            Ok(())
        })?;
        let text = serde_saphyr::to_string(&c).map_err(|source| {
            crate::job::cycle::error::Error::PlanNotSerialized {
                id: id.to_string(),
                source: Box::new(source),
            }
        })?;
        crate::job::persistence::with_section(owner, root, id, |s| {
            s.save_plan(crate::store::Plan::Draft, Some(text));
            Ok(())
        })?;
    }
    Ok(())
}
