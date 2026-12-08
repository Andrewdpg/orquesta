use super::super::approval::approve_combination_in;
use super::super::lock::take_in_progress;
use super::super::persistence::{Confirmed, Section, with_section};
use super::super::read::load;
use super::super::registry::{changed_lines, register};
use super::super::steps::{add_automatic_reviews, require_steps_intact};
use crate::R;
use crate::job::Operation;
use crate::store::Plan;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{Combination, StepView};
use orquesta_domain::floor;
use orquesta_domain::job::{Job, Stage};
use orquesta_env::harness;
use orquesta_env::origin::Origin;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Changes only the model of the indicated steps of a proposal. It does not accept a free YAML: the
/// plan review offers a bounded field and the server validates the combination and the floor again.
pub fn edit_models(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    changes: &BTreeMap<String, String>,
    origin: &Origin,
) -> R<()> {
    // It is read before the lock only to keep the error of a job that does not exist; the state
    // being modified is read again, already under the lock.
    let _ = load(root, id)?;
    if changes.is_empty() {
        return Err(crate::job::plan::error::Error::ModelUnchanged.into());
    }
    let d = Project::new(root).job(id).dir();
    let _lock = take_in_progress(owner, root, id, Operation::Edit, origin)?;
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        let text = draft_in(s, id)?;
        let c = crate::combination::read(root, &text)?;
        let c = c.edit_steps(|steps| {
            for (name, model) in changes {
                let model = model.trim();
                if model.is_empty()
                    || model.chars().count() > 200
                    || !model.chars().all(|x| x.is_ascii_graphic())
                {
                    return Err(orquesta_domain::CombinationError::InvalidStepModel {
                        step: name.clone(),
                        model: model.to_string(),
                    }
                    .into());
                }
                let step = steps.iter_mut().find(|x| &x.name == name).ok_or_else(|| {
                    orquesta_domain::CombinationError::UnknownEditStep { step: name.clone() }
                })?;
                if step.agent().is_none() {
                    return Err(orquesta_domain::CombinationError::EditStepWithoutAgent {
                        step: name.clone(),
                    }
                    .into());
                }
                if crate::store::progress_of(&d).dag.done(&step.name) {
                    return Err(orquesta_domain::CombinationError::EditStepDone {
                        step: name.clone(),
                    }
                    .into());
                }
                // The review's selector shows both catalogs. The prefix is enough for the step to change
                // harness together with the model; without this, choosing OpenCode would run it with Claude.
                let changed = step.set_model(harness::harness_for_model(model), model);
                debug_assert!(changed, "it was already checked that an agent is running");
            }
            Ok(())
        })?;
        set_author_model(&mut t, &c);
        let text = serde_saphyr::to_string(&c).map_err(|source| {
            crate::job::plan::error::Error::CombinationNotSerialized {
                id: id.to_string(),
                source: Box::new(source),
            }
        })?;
        floor::check(&c).map_err(|errors| crate::job::plan::error::Error::PlanNotEditable {
            id: id.to_string(),
            errors,
        })?;
        s.save_plan(Plan::Draft, Some(text.clone()));
        let confirmed = publish_edit_in(s, root, id, &mut t)?;
        register(
            &confirmed,
            "combination",
            "modelos",
            changes.len(),
            Some("model change in plan review"),
        )?;
        Ok(())
    })?;
    Ok(())
}

/// The job's model is that of the first step that carries the author's session; if the review
/// changed that step, the header and the simple actions have to show the new model.
fn set_author_model(t: &mut Job, c: &Combination) {
    if let Some(author) = c
        .steps()
        .iter()
        .find(|x| x.is_author())
        .or_else(|| c.steps().first())
        && let Some(a) = author.agent()
    {
        t.harness = a.harness;
        t.model = a.model.clone();
    }
}

/// Edits the dependencies of a DAG plan in proposal. It is not a free YAML editor: it receives the
/// list of dependencies per step, validates the graph and the floor like any approval and keeps the
/// rest of the combination.
pub fn edit_dependencies(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    changes: &BTreeMap<String, Vec<String>>,
    origin: &Origin,
) -> R<()> {
    // It is read before the lock only to keep the error of a job that does not exist; the state
    // being modified is read again, already under the lock.
    let _ = load(root, id)?;
    if changes.is_empty() {
        return Err(crate::job::plan::error::Error::DependenciesUnchanged.into());
    }
    let d = Project::new(root).job(id).dir();
    let _lock = take_in_progress(owner, root, id, Operation::Edit, origin)?;
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        let text = draft_in(s, id)?;
        let c = crate::combination::read(root, &text)?;
        if !orquesta_domain::dag::is_dag(&c) {
            return Err(crate::job::plan::error::Error::LinearPlan { id: id.to_string() }.into());
        }
        let applicable = applicable_dependencies(&c, changes, &d)?;
        // The edit returns a new combination and validates the graph again: cycles, writes,
        // sessions and gates. If it fails, the file is not touched.
        let c = c
            .edit_steps(|steps| {
                for (name, cleaned) in applicable {
                    let step = steps
                        .iter_mut()
                        .find(|x| x.name == name)
                        .expect("nombre validado");
                    step.set_dependencies(Some(cleaned));
                }
                Ok(())
            })
            .map_err(|e| crate::job::error::Error::PlanWithDependencies {
                cause: Box::new(e.into()),
            })?;
        let text = serde_saphyr::to_string(&c).map_err(|source| {
            crate::job::plan::error::Error::CombinationNotSerialized {
                id: id.to_string(),
                source: Box::new(source),
            }
        })?;
        floor::check(&c).map_err(|errors| crate::job::plan::error::Error::PlanNotEditable {
            id: id.to_string(),
            errors,
        })?;
        s.save_plan(Plan::Draft, Some(text.clone()));
        let confirmed = publish_edit_in(s, root, id, &mut t)?;
        register(
            &confirmed,
            "combination",
            "dependencias",
            changes.len(),
            Some("dependency edit in plan review"),
        )?;
        Ok(())
    })?;
    Ok(())
}

/// Validates each dependency change against the plan: the step must exist, not depend on itself
/// or repeat a dependency, and it cannot have started. Returns the changes already cleaned.
fn applicable_dependencies(
    c: &Combination,
    changes: &BTreeMap<String, Vec<String>>,
    d: &Path,
) -> R<Vec<(String, Vec<String>)>> {
    let names: Vec<String> = c.steps().iter().map(|x| x.name.clone()).collect();
    let mut applicable: Vec<(String, Vec<String>)> = Vec::new();
    for (name, deps) in changes {
        if !names.iter().any(|x| x == name) {
            return Err(crate::job::plan::error::Error::StepWithoutPlanSimple {
                step: name.clone(),
            }
            .into());
        }
        let mut cleaned: Vec<String> = Vec::new();
        for dep in deps {
            let dep = dep.trim();
            if dep.is_empty() {
                continue;
            }
            if dep == name {
                return Err(crate::job::plan::error::Error::StepDependsOnItself {
                    step: name.clone(),
                }
                .into());
            }
            if !names.iter().any(|x| x == dep) {
                return Err(crate::job::plan::error::Error::DependencyNotFound {
                    step: name.clone(),
                    dep: dep.to_string(),
                }
                .into());
            }
            if cleaned.iter().any(|x| x == dep) {
                return Err(crate::job::error::Error::RepeatedDependency {
                    step: name.clone(),
                    dep: dep.to_string(),
                }
                .into());
            }
            cleaned.push(dep.to_string());
        }
        if crate::store::progress_of(d).dag.done(name) {
            return Err(crate::job::error::Error::StepAlreadyDone { step: name.clone() }.into());
        }
        applicable.push((name.clone(), cleaned));
    }
    Ok(applicable)
}

/// Steps marked as done are not changed, deleted or moved: they are the history of what already
/// ran. In a linear plan the position is the dependency, so inserting before also counts as changing
/// the step that is done.
pub(super) fn require_done_intact(d: &Path, old: &Combination, new: &Combination) -> R<()> {
    let dag = crate::store::progress_of(d).dag;
    let started: BTreeSet<String> = old
        .steps()
        .iter()
        .filter(|p| dag.done(&p.name))
        .map(|p| p.name.clone())
        .collect();
    require_steps_intact(old, new, &started)
}

/// After an edit by the person: in proposal it is saved so that they review and approve it; in any
/// other stage, the edit is already approved and the job is ready to run.
fn publish_edit_in<'s>(
    s: &'s Section,
    root: &Path,
    id: &JobId,
    t: &mut Job,
) -> crate::R<Confirmed<'s>> {
    t.remove_rejection();
    if t.stage() == Stage::Proposal {
        return Ok(s.save_job(t)?);
    }
    if t.stage().finished() {
        t.archive_approval();
    }
    approve_combination_in(s, root, id, t, false)
}

/// Replaces the combination of a plan that is not running. In proposal it is left to approve; outside
/// proposal, the person's edit is already approved. Steps that are done are not touched.
pub fn edit_plan(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    text: &str,
    origin: &Origin,
) -> R<()> {
    // It is read before the lock only to keep the error of a job that does not exist; the state
    // being modified is read again, already under the lock.
    let _ = load(root, id)?;
    let d = Project::new(root).job(id).dir();
    let _lock = take_in_progress(owner, root, id, Operation::Edit, origin)?;
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        let old = crate::combination::read(root, &draft_in(s, id)?)?;
        let c = crate::combination::read(root, text)?;
        let steps_before = c.steps().len();
        let c = add_automatic_reviews(c, id, t.harness, &t.model)?;
        require_done_intact(&d, &old, &c)?;
        floor::check(&c).map_err(|errors| crate::job::plan::error::Error::PlanNotEditable {
            id: id.to_string(),
            errors,
        })?;
        orquesta_domain::scope::check_plan(&t.scope, &c)?;
        if let Some(author) = c
            .steps()
            .iter()
            .find(|p| p.is_author())
            .or_else(|| c.steps().first())
            && let Some(a) = author.agent()
        {
            t.harness = a.harness;
            t.model = a.model.clone();
            t.task = a.task.clone();
        }
        // If the automatic review did not have to be added, the text is saved as the person sent it.
        let text = if c.steps().len() == steps_before {
            text.to_string()
        } else {
            serde_saphyr::to_string(&c).map_err(|source| {
                crate::job::plan::error::Error::CombinationNotSerialized {
                    id: id.to_string(),
                    source: Box::new(source),
                }
            })?
        };
        let previous = s.plan(Plan::Proposal).unwrap_or_default();
        s.propose_plan(&text);
        let changed = changed_lines(&previous, &text);
        // The activity goes after `job.yaml`, which confirms the edit: without it, it is not recorded.
        let confirmed = publish_edit_in(s, root, id, &mut t)?;
        register(
            &confirmed,
            "combination",
            "edited",
            changed,
            Some("plan graph edit"),
        )?;
        Ok(())
    })?;
    Ok(())
}

/// The draft plan, read in the transaction.
fn draft_in(s: &Section, id: &JobId) -> crate::R<String> {
    s.plan(Plan::Draft)
        .ok_or_else(|| crate::job::plan::error::Error::NoPlan { id: id.to_string() }.into())
}
