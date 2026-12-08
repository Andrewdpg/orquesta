//! The step constructors that the engine builds (the automatic review, a job step) and the plan
//! queries that the cycle, the edit and the executor use.

use crate::R;
use orquesta_core::JobId;
use orquesta_core::paths::{Project, RESEARCH, REVIEW};
use orquesta_domain::combination::RawCombination;
use orquesta_domain::combination::StepView;
use orquesta_domain::combination::{
    AgentDecl, Combination, DeclaredShape, Session, Step, StepData, StepKind,
};
use orquesta_domain::floor;
use orquesta_domain::harness::Harness;
use std::collections::BTreeSet;
use std::path::Path;

pub(crate) fn review_step(
    id: &str,
    name: String,
    harness: Harness,
    model: &str,
    reads: Vec<String>,
    focus: Option<String>,
) -> StepData {
    StepData {
        name: name.clone(),
        depends_on: None,
        writes: Some(vec![format!("{REVIEW}/{id}/{name}/")]),
        produces: vec![],
        reads,
        focus,
        decision: None,
        freezes: vec![],
        before: vec![],
        after: vec![],
        shape: DeclaredShape::Review,
        kind: StepKind::Agent(AgentDecl {
            harness,
            model: model.into(),
            session: Session::New,
            task: PROMPT_AUTOMATIC_REVIEW.into(),
            role: None,
        }),
    }
}

pub(crate) struct JobStepDeclaration<'a> {
    pub name: String,
    pub session: Session,
    pub task: String,
    pub writes: Option<Vec<String>>,
    pub reads: Vec<String>,
    pub harness: Harness,
    pub model: &'a str,
    pub shape: DeclaredShape,
}

pub(crate) fn job_step(d: JobStepDeclaration<'_>) -> StepData {
    StepData {
        name: d.name,
        depends_on: None,
        writes: d.writes,
        produces: vec![],
        reads: d.reads,
        focus: None,
        decision: None,
        freezes: vec![],
        before: vec![],
        after: vec![],
        shape: d.shape,
        kind: StepKind::Agent(AgentDecl {
            harness: d.harness,
            model: d.model.into(),
            session: d.session,
            task: d.task,
            role: None,
        }),
    }
}

pub(crate) fn unique_name(c: &Combination, base: &str) -> String {
    if !c.steps().iter().any(|p| p.name == base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|n| !c.steps().iter().any(|p| &p.name == n))
        .expect("the series of names does not run out")
}

/// Validates the step with the reading rules and adds it at the end: a step that `read` would reject
/// does not enter the combination (review 8, A2). The steps the engine builds have no role.
pub(crate) fn add(c: Combination, mut p: StepData) -> R<Combination> {
    if orquesta_domain::dag::is_dag(&c) {
        p.depends_on = Some(c.steps().iter().map(|q| q.name.clone()).collect());
    }
    let p = Step::validate(p, c.steps(), &[])?;
    Ok(c.add_step(p)?)
}

pub(in crate::job) fn author(c: &Combination) -> Option<&Step> {
    c.steps().iter().find(|p| p.is_author())
}

pub(in crate::job) fn author_writes(c: &Combination) -> Option<Vec<String>> {
    author(c).and_then(|p| p.writes.clone())
}

pub(crate) fn author_reads(c: &Combination) -> Vec<String> {
    author(c).map(|p| p.reads.clone()).unwrap_or_default()
}

const PROMPT_AUTOMATIC_REVIEW: &str = "You are an independent reviewer. Another agent did this work for me to approve.

Do not assume it is right. Look for what it missed or got wrong, checking it against the code, the project's documents and what was asked. Pay special attention to what it left out of scope or took as solved.

Each finding carries its evidence (file and line, or document), what consequence it would have if approved as is, and what you would change. Order them from most to least serious. If something is well solved, do not mention it.";

/// If the edit left a new job step without a review afterwards, orquesta adds one at the end. It is the
/// same as what `new`, `follow_up` and `review` do, but for what the editor adds.
pub(in crate::job) fn add_automatic_reviews(
    c: Combination,
    id: &str,
    harness: Harness,
    model: &str,
) -> R<Combination> {
    let deps = c.graph().dependencies.clone();
    let missing = c.steps().iter().any(|p| {
        floor::needs_review(p)
            && !c.steps().iter().any(|q| {
                q.shape == DeclaredShape::Review
                    && q.agent().is_some_and(|a| a.session == Session::New)
                    && orquesta_domain::dag::reaches(&deps, &q.name, &p.name)
            })
    });
    let c = if missing {
        let name = unique_name(&c, "review");
        let review = review_step(id, name, harness, model, author_reads(&c), None);
        add(c, review)?
    } else {
        c
    };
    add_integration_review(c, id, harness, model)
}

/// Two writers in parallel without a review that reaches both: nobody sees their design conflicts.
/// `audit-integracion` is added at the end, which depends on everything (review 11, step 10).
pub(in crate::job) fn add_integration_review(
    c: Combination,
    id: &str,
    harness: Harness,
    model: &str,
) -> R<Combination> {
    let deps = c.graph().dependencies.clone();
    let writers: Vec<&str> = c
        .steps()
        .iter()
        .filter(|q| crate::job::read::is_writer(q))
        .map(|q| q.name.as_str())
        .collect();
    let without_common_review = writers.iter().enumerate().any(|(i, a)| {
        writers[i + 1..].iter().any(|b| {
            !orquesta_domain::dag::reaches(&deps, a, b)
                && !orquesta_domain::dag::reaches(&deps, b, a)
                && !c.steps().iter().any(|q| {
                    q.shape == DeclaredShape::Review
                        && orquesta_domain::dag::reaches(&deps, &q.name, a)
                        && orquesta_domain::dag::reaches(&deps, &q.name, b)
                })
        })
    });
    if !without_common_review {
        return Ok(c);
    }
    let name = unique_name(&c, "integration-review");
    let review = review_step(id, name, harness, model, author_reads(&c), None);
    add(c, review)
}

/// The same as `add_automatic_reviews`, but over the plan that is still raw: the growth gathers the
/// validation errors together with the floor's and those of the unvalidated plan, as before.
pub(in crate::job) fn add_automatic_reviews_raw(
    c: &mut RawCombination,
    id: &str,
    harness: Harness,
    model: &str,
) {
    let deps = orquesta_domain::dag::build_steps(&c.steps).dependencies;
    let missing = c.steps.iter().any(|p| {
        floor::needs_review(p)
            && !c.steps.iter().any(|q| {
                q.shape() == DeclaredShape::Review
                    && q.session() == Some(Session::New)
                    && orquesta_domain::dag::reaches(&deps, q.name(), p.name())
            })
    });
    if !missing {
        return;
    }
    let name = raw_unique_name(&c.steps, "review");
    let reads = c
        .steps
        .iter()
        .find(|p| p.is_author())
        .map(|p| p.reads.clone())
        .unwrap_or_default();
    let mut review = review_step(id, name, harness, model, reads, None).to_raw();
    if orquesta_domain::dag::is_dag_steps(&c.steps) {
        review.depends_on = Some(c.steps.iter().map(|q| q.name.clone()).collect());
    }
    c.steps.push(review);
}

pub(in crate::job) fn raw_unique_name(
    steps: &[orquesta_domain::combination::RawStep],
    base: &str,
) -> String {
    if !steps.iter().any(|p| p.name == base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|n| !steps.iter().any(|p| &p.name == n))
        .expect("the series of names does not run out")
}

/// The same as `require_done_intact`, but with the steps that have already started in memory. A growth
/// validates against the marks and the scheduler's in-flight nodes, without touching the disk.
pub(in crate::job) fn require_steps_intact(
    old: &Combination,
    new: &Combination,
    started: &BTreeSet<String>,
) -> R<()> {
    let old_deps = old.graph().dependencies.clone();
    let new_deps = new.graph().dependencies.clone();
    for p in old.steps() {
        if !started.contains(&p.name) {
            continue;
        }
        let Some(q) = new.steps().iter().find(|q| q.name == p.name) else {
            return Err(crate::job::error::Error::StepAlreadyDoneDelete {
                step: p.name.clone(),
            }
            .into());
        };
        // The presence of `depends_on` does not change the step: below, the effective dependencies are
        // compared, including the implicit ones of a linear plan.
        let mut before_declared = StepData::clone(p);
        before_declared.depends_on = None;
        let mut after_declared = StepData::clone(q);
        after_declared.depends_on = None;
        if after_declared != before_declared {
            return Err(crate::job::error::Error::StepAlreadyDone {
                step: p.name.clone(),
            }
            .into());
        }
        let mut before = old_deps.get(&p.name).cloned().unwrap_or_default();
        let mut after = new_deps.get(&p.name).cloned().unwrap_or_default();
        before.sort();
        after.sort();
        if before != after {
            return Err(crate::job::error::Error::StepAlreadyDoneMove {
                step: p.name.clone(),
            }
            .into());
        }
    }
    Ok(())
}

/// `require_steps_intact` against a plan that could not be validated yet, so that this error can be
/// joined with those of the floor and those of the steps already started.
pub(in crate::job) fn require_steps_intact_raw(
    old: &Combination,
    new: &RawCombination,
    started: &BTreeSet<String>,
) -> R<()> {
    let old_deps = old.graph().dependencies.clone();
    let new_deps = orquesta_domain::dag::build_steps(&new.steps).dependencies;
    for p in old.steps() {
        if !started.contains(&p.name) {
            continue;
        }
        let Some(q) = new.steps.iter().find(|q| q.name == p.name) else {
            return Err(crate::job::error::Error::StepAlreadyDoneDelete {
                step: p.name.clone(),
            }
            .into());
        };
        // The presence of `depends_on` does not change the step: below, the effective dependencies are
        // compared, including the implicit ones of a linear plan.
        let mut before_declared = p.to_raw();
        before_declared.depends_on = None;
        let mut after_declared = q.clone();
        after_declared.depends_on = None;
        if after_declared != before_declared {
            return Err(crate::job::error::Error::StepAlreadyDone {
                step: p.name.clone(),
            }
            .into());
        }
        let mut before = old_deps.get(&p.name).cloned().unwrap_or_default();
        let mut after = new_deps.get(&p.name).cloned().unwrap_or_default();
        before.sort();
        after.sort();
        if before != after {
            return Err(crate::job::error::Error::StepAlreadyDoneMove {
                step: p.name.clone(),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn discovery_dir(id: &str, question: &str) -> String {
    format!("{RESEARCH}/{id}/{question}/")
}

/// The job's plan, if it has one. No draft means a job without a plan (`None`); one that exists and
/// cannot be read is an error, never "no plan".
pub(in crate::job) fn job_plan(root: &Path, id: &JobId) -> R<Option<Combination>> {
    let t = Project::new(root).job(id);
    let Some(text) = crate::store::plan(&t, crate::store::Plan::Draft)? else {
        return Ok(None);
    };
    Ok(Some(crate::combination::read(root, &text)?))
}

pub(crate) fn plan_reads(root: &Path, id: &JobId) -> R<Vec<String>> {
    Ok(job_plan(root, id)?
        .map(|c| author_reads(&c))
        .unwrap_or_default())
}
