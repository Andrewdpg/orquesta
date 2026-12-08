pub(super) mod error;
mod registry;

pub use orquesta_domain::growth::{History, HistoryOutcome, Pending};
pub(in crate::job) use registry::{
    delete_pending, delete_pending_in, pending_in, record_history, resolve_pending,
    resolve_pending_in, save_pending, write_pending_in,
};
pub use registry::{history, read_pending};

use super::steps::{
    add_automatic_reviews_raw, raw_unique_name, require_steps_intact, require_steps_intact_raw,
};
use crate::R;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{Combination, DeclaredShape, RawCombination, RawStep, Session};
use orquesta_domain::harness::Harness;
use orquesta_domain::{combination, floor};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Request {
    pub(super) why: String,
    pub(super) keep_going: bool,
    pub(super) steps: Vec<RawStep>,
    pub(super) insert_before: BTreeMap<String, Vec<String>>,
}

fn request(p: &Pending) -> Request {
    Request {
        why: p.why.clone(),
        keep_going: p.keep_going,
        steps: p.steps.clone(),
        insert_before: p.insert_before.clone(),
    }
}

pub(super) struct GrowInputs<'a> {
    pub(super) root: &'a Path,
    pub(super) asked: &'a str,
    pub(super) started: &'a BTreeSet<String>,
    pub(super) unchanged: bool,
    pub(super) previous_alone: u32,
    pub(super) with_max_cost: bool,
    pub(super) harness: Harness,
    pub(super) model: &'a str,
    pub(super) id: &'a JobId,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Growth {
    pub(super) plan: Combination,
    pub(super) added: Vec<String>,
    pub(super) alone: bool,
    pub(super) retains: bool,
    pub(super) new_reads: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRequest {
    why: String,
    #[serde(default)]
    keep_going: bool,
    steps: Vec<Value>,
}

// Why by hand: the agent writes this file, and `insert_before` is a growth-only key that `RawStep`
// (`deny_unknown_fields`) rejects, so each step is split before it is parsed; it also gives the agent
// one precise error per mistake (which step, which field).
pub(super) fn read_request(text: &str) -> R<Request> {
    let raw: RawRequest = serde_saphyr::from_str(text).map_err(|source| {
        crate::job::growth::error::Error::MalformedGrowth {
            source: Box::new(source),
        }
    })?;
    if raw.why.trim().is_empty() {
        return Err(crate::job::growth::error::Error::GrowthWithoutWhy.into());
    }
    if raw.steps.is_empty() {
        return Err(crate::job::growth::error::Error::GrowthWithoutSteps.into());
    }
    let mut steps = Vec::with_capacity(raw.steps.len());
    let mut insert_before = BTreeMap::new();
    for (i, value) in raw.steps.into_iter().enumerate() {
        let mut obj = value.as_object().cloned().ok_or_else(|| {
            crate::job::growth::error::Error::GrowthStepWithoutMap { number: i + 1 }
        })?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| crate::job::growth::error::Error::GrowthStepWithoutName {
                number: i + 1,
            })?
            .to_string();
        if let Some(value) = obj.remove("insert_before") {
            let list = value.as_array().ok_or_else(|| {
                crate::job::growth::error::Error::GrowthBeforeNotList { name: name.clone() }
            })?;
            let mut waits = Vec::with_capacity(list.len());
            for x in list {
                let x = x.as_str().ok_or_else(|| {
                    crate::job::growth::error::Error::GrowthBeforeNotText { name: name.clone() }
                })?;
                waits.push(x.to_string());
            }
            insert_before.insert(name.clone(), waits);
        }
        let step: RawStep = serde_json::from_value(Value::Object(obj)).map_err(|e| {
            crate::job::growth::error::Error::GrowthInvalidStep {
                name: name.clone(),
                detail: e.to_string(),
            }
        })?;
        steps.push(step);
    }
    Ok(Request {
        why: raw.why,
        keep_going: raw.keep_going,
        steps,
        insert_before,
    })
}

pub(super) fn read_from_step(root: &Path, id: &JobId, step: &str) -> R<Option<Request>> {
    let t = Project::new(root).job(id);
    let p = t.growth(step);
    let Some(text) = agent::read_text(&t.grow(), format!("{step}.yaml"), agent::CAP).if_exists()?
    else {
        return Ok(None);
    };
    read_request(&text).map(Some).map_err(|source| {
        crate::job::error::Error::PlanUnreadable {
            path: p.clone(),
            source: Box::new(source),
        }
        .into()
    })
}

pub(super) fn apply_pending(c: &Combination, p: &Pending, cx: &GrowInputs) -> R<Growth> {
    apply(c, &request(p), cx)
}

pub(super) fn transitive_dependents(c: &Combination, root: &str) -> BTreeSet<String> {
    let deps = c.graph().dependencies.clone();
    let mut out = BTreeSet::new();
    let mut stack = vec![root.to_string()];
    while let Some(name) = stack.pop() {
        for (step, waits) in &deps {
            if waits.iter().any(|d| d == &name) && out.insert(step.clone()) {
                stack.push(step.clone());
            }
        }
    }
    out
}

fn follow_up_step(
    name: &str,
    asked: &combination::Step,
    requests: &[RawStep],
    cx: &GrowInputs,
) -> RawStep {
    let steps: Vec<&str> = requests.iter().map(|p| p.name.as_str()).collect();
    let mut paths: Vec<String> = Vec::new();
    for p in requests {
        for r in p.writes.iter().flatten() {
            if !paths.contains(r) {
                paths.push(r.clone());
            }
        }
    }
    // Why: `RawStep` has no `Default` on purpose: this literal lists every field, so adding one to
    // the plan format fails the build here until someone decides what a follow-up does with it.
    RawStep {
        name: name.to_string(),
        role: None,
        harness: Some(cx.harness),
        model: Some(cx.model.into()),
        session: Some(Session::Author),
        task: Some(format!(
            "{} finished; read what they left in {} and carry on with your task.",
            steps.join(", "),
            paths.join(", ")
        )),
        depends_on: None,
        writes: asked.writes.clone(),
        produces: vec![],
        reads: asked.reads.clone(),
        focus: None,
        decision: None,
        approves: None,
        freezes: vec![],
        before: vec![],
        after: vec![],
        shape: DeclaredShape::Free,
        instrument: false,
        measures: None,
        experiment: false,
        mutation: None,
        divergence: None,
        map_divergence: None,
        proposes_structure: false,
        structure: None,
        deliverable: None,
        proposes_map: false,
        researches: None,
    }
}

fn add_wait(deps: &mut Vec<String>, name: &str, own: &str) {
    if name != own && !deps.iter().any(|d| d == name) {
        deps.push(name.to_string());
    }
}

/// Reviews the request before touching the plan: names, the step that asked and whether it can
/// follow up. It gathers the errors and returns them all together. Returns the position of the step
/// that asked and whether it is eligible.
fn review_request<'c>(
    c: &'c Combination,
    p: &Request,
    cx: &GrowInputs,
) -> R<(usize, &'c orquesta_domain::combination::Step, bool)> {
    let mut errors: Vec<crate::Error> = Vec::new();
    let mut seen = BTreeSet::new();
    for q in &p.steps {
        if c.steps().iter().any(|x| x.name == q.name) {
            errors.push(
                crate::job::growth::error::Error::GrowthRepeatedNamePlan {
                    step: q.name.clone(),
                }
                .into(),
            );
        }
        if !seen.insert(q.name.clone()) {
            errors.push(
                crate::job::growth::error::Error::GrowthRepeatedName {
                    step: q.name.clone(),
                }
                .into(),
            );
        }
    }
    for (name, waits) in &p.insert_before {
        for x in waits {
            if !c.steps().iter().any(|q| &q.name == x) {
                errors.push(
                    crate::job::growth::error::Error::GrowthBeforeMissing {
                        step: name.clone(),
                        before: x.clone(),
                    }
                    .into(),
                );
            } else if cx.started.contains(x) {
                errors.push(
                    crate::job::growth::error::Error::GrowthBeforeAlreadyStarted {
                        step: x.clone(),
                    }
                    .into(),
                );
            }
        }
    }
    let Some((asked_idx, asked)) = c
        .steps()
        .iter()
        .enumerate()
        .find(|(_, q)| q.name == cx.asked)
    else {
        errors.push(
            crate::job::growth::error::Error::GrowthStepWithoutPlan {
                step: cx.asked.to_string(),
            }
            .into(),
        );
        return Err(crate::Error::GrowthErrors { errors });
    };
    let author = c.steps().iter().find(|q| q.is_author());
    let eligible = asked.agent().is_some_and(|a| a.session == Session::Author)
        || author.is_some_and(|q| q.name == cx.asked);
    if p.keep_going && !eligible {
        errors.push(
            crate::job::growth::error::Error::GrowthFollowingNotEligible {
                step: cx.asked.to_string(),
            }
            .into(),
        );
    }
    if !errors.is_empty() {
        return Err(crate::Error::GrowthErrors { errors });
    }
    Ok((asked_idx, asked, eligible))
}

/// A step that asks to wait for another (in DAG mode) connects with the follow-up and with the steps
/// that depend on the one that asked.
fn chain_waits(
    new: &mut RawCombination,
    p: &Request,
    cx: &GrowInputs,
    dependents: &BTreeSet<String>,
    follow_up_name: &Option<String>,
    requests: &[RawStep],
) {
    let wait: Vec<String> = follow_up_name
        .clone()
        .map(|n| vec![n])
        .unwrap_or_else(|| requests.iter().map(|q| q.name.clone()).collect());
    for name in dependents {
        if cx.started.contains(name) {
            continue;
        }
        let Some(q) = new.steps.iter_mut().find(|q| &q.name == name) else {
            continue;
        };
        let own = q.name.clone();
        let deps = q.depends_on.get_or_insert_with(Vec::new);
        for x in &wait {
            add_wait(deps, x, &own);
        }
    }
    for (name, waits) in &p.insert_before {
        for x in waits {
            let Some(q) = new.steps.iter_mut().find(|q| &q.name == x) else {
                continue;
            };
            let own = q.name.clone();
            let deps = q.depends_on.get_or_insert_with(Vec::new);
            add_wait(deps, name, &own);
        }
    }
}

/// Validates the plan that results from adding the steps: it is read as a combination, the floor is
/// checked, and the steps that already started did not change. It gathers all the validation errors.
fn validate_grown_plan(c: &Combination, new: &RawCombination, cx: &GrowInputs) -> R<Combination> {
    let mut validation_errors: Vec<crate::Error> = Vec::new();
    let text = serde_saphyr::to_string(new).map_err(|source| {
        crate::job::error::Error::GrowthNotSerialized {
            id: cx.id.to_string(),
            source: Box::new(source),
        }
    })?;
    let plan = match crate::combination::read(cx.root, &text) {
        Ok(plan) => plan,
        Err(e) => {
            validation_errors.push(e);
            let deps = orquesta_domain::dag::build_steps(&new.steps).dependencies;
            if let Err(errors) = floor::check_steps(&new.steps, &deps) {
                validation_errors.push(crate::job::error::Error::Floor { errors }.into());
            }
            if let Err(e) = require_steps_intact_raw(c, new, cx.started) {
                validation_errors.push(e);
            }
            return Err(crate::Error::GrowthErrors {
                errors: validation_errors,
            });
        }
    };
    if let Err(errors) = floor::check(&plan) {
        validation_errors.push(crate::job::error::Error::Floor { errors }.into());
    }
    if let Err(e) = require_steps_intact(c, &plan, cx.started) {
        validation_errors.push(e);
    }
    if !validation_errors.is_empty() {
        return Err(crate::Error::GrowthErrors {
            errors: validation_errors,
        });
    }
    Ok(plan)
}

/// How many read steps a job may add on its own (`Job::self_grown`) when it has no `max_cost`; the
/// next one asks for approval. With a cap the cost is already bounded, so the count does not apply.
const FREE_SELF_GROWN_READS: u32 = 3;

/// A growth is `alone` if everything new is reads or the follow-up: it does not halt the person.
/// Returns that and how many new reads it brings.
fn decide_alone(
    plan: &Combination,
    added: &[String],
    follow_up_name: &Option<String>,
    automatic_reviews: &[String],
    cx: &GrowInputs,
) -> (bool, u32) {
    let new_reads = added
        .iter()
        .filter(|n| {
            follow_up_name.as_deref() != Some(n.as_str())
                && plan
                    .steps()
                    .iter()
                    .find(|q| &q.name == *n)
                    .is_some_and(floor::is_read)
        })
        .count() as u32;
    let all_alone = added.iter().all(|n| {
        follow_up_name.as_deref() == Some(n.as_str())
            || automatic_reviews.iter().any(|r| r == n)
            || plan
                .steps()
                .iter()
                .find(|q| &q.name == n)
                .is_some_and(floor::is_read)
    });
    let alone = all_alone
        && (cx.with_max_cost
            || cx.previous_alone.saturating_add(new_reads) <= FREE_SELF_GROWN_READS);
    (alone, new_reads)
}

pub(super) fn apply(c: &Combination, p: &Request, cx: &GrowInputs) -> R<Growth> {
    let (asked_idx, asked, eligible) = review_request(c, p, cx)?;
    let read_only_request = !p.steps.is_empty() && p.steps.iter().all(floor::is_read);
    let with_keep_going = p.keep_going || (cx.unchanged && read_only_request && eligible);

    // Inserting after the one that asked cannot move a step that already started: in a chain that
    // forces a move to explicit dependencies to keep the ones it had.
    let after_started = c
        .steps()
        .iter()
        .skip(asked_idx + 1)
        .any(|q| cx.started.contains(&q.name));
    let dag_mode = orquesta_domain::dag::is_dag(c) || !p.insert_before.is_empty() || after_started;
    let dependents: BTreeSet<String> = if dag_mode {
        transitive_dependents(c, cx.asked)
    } else {
        BTreeSet::new()
    };
    let mut new = RawCombination::from(c);
    if dag_mode && !orquesta_domain::dag::is_dag(c) {
        for i in 0..new.steps.len() {
            let deps = if i == 0 {
                vec![]
            } else {
                vec![new.steps[i - 1].name.clone()]
            };
            new.steps[i].depends_on = Some(deps);
        }
    }
    let mut requests = p.steps.clone();
    if dag_mode {
        for q in &mut requests {
            let mut deps = q.depends_on.take().unwrap_or_default();
            add_wait(&mut deps, cx.asked, &q.name);
            q.depends_on = Some(deps);
        }
    } else {
        for q in &mut requests {
            q.depends_on = None;
        }
    }
    let mut with_requests = new.clone();
    with_requests.steps.extend(requests.iter().cloned());
    let follow_up_name = with_keep_going
        .then(|| raw_unique_name(&with_requests.steps, &format!("follow-up-{}", cx.asked)));
    let follow_up = follow_up_name.as_ref().map(|name| {
        let mut new_step = follow_up_step(name, asked, &requests, cx);
        if dag_mode {
            new_step.depends_on = Some(requests.iter().map(|q| q.name.clone()).collect());
        }
        new_step
    });
    let mut insert = requests.clone();
    if let Some(new_step) = follow_up {
        insert.push(new_step);
    }
    new.steps.splice(asked_idx + 1..asked_idx + 1, insert);

    if dag_mode {
        chain_waits(&mut new, p, cx, &dependents, &follow_up_name, &requests);
    }

    let mut added: Vec<String> = requests.iter().map(|q| q.name.clone()).collect();
    if let Some(name) = &follow_up_name {
        added.push(name.clone());
    }

    let before_reviews = new.steps.len();
    add_automatic_reviews_raw(&mut new, cx.id, cx.harness, cx.model);
    let automatic_reviews: Vec<String> = new.steps[before_reviews..]
        .iter()
        .map(|q| q.name.clone())
        .collect();
    added.extend(automatic_reviews.iter().cloned());

    let plan = validate_grown_plan(c, &new, cx)?;
    let (alone, new_reads) = decide_alone(&plan, &added, &follow_up_name, &automatic_reviews, cx);
    let retains = !alone && cx.unchanged;
    Ok(Growth {
        plan,
        added,
        alone,
        retains,
        new_reads,
    })
}

#[cfg(test)]
mod tests;
