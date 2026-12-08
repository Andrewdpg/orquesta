use super::super::approval::approve_combination_in;
use super::super::lock::take_in_progress;
use super::super::persistence::with_section;
use super::super::plan::propose_with_module_and_mark;
use super::super::scheduler::run_combination;
use super::super::steps::review_step;
use super::super::types::Halt;
use super::common::{author_step, normalize_context, normalize_writes, review_model};
use super::link::link;
use crate::baselines;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{Combination, Step};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::environment::Environment;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct NewRequest<'a> {
    pub harness: Harness,
    pub model: &'a str,
    pub task: &'a str,
    pub module: Option<&'a str>,
    pub scope: &'a orquesta_domain::scope::Scope,
    pub writes: Option<&'a [String]>,
    pub reads: Option<&'a [String]>,
    pub max_cost: Option<f64>,
    pub require_verification: bool,
    pub part_of: &'a [orquesta_domain::links::Origin],
}

pub fn new(
    root: &Path,
    id: &JobId,
    request: NewRequest<'_>,
    environment: &Environment,
) -> Result<Run, Halt> {
    crate::links::validate_acyclic(root, id, request.part_of)?;
    // A direct job approves itself and runs: that is an approval too.
    crate::links::require_origins_not_halted(request.part_of, id)?;
    // Without `--writes` the author can write the whole project; the step declares it with `.`,
    // which the floor accepts as a relative root.
    // With a scope that names where to work, that is where the author writes by default.
    let writes = normalize_writes(root, request.writes)?.or_else(|| {
        Some(if request.scope.inside.is_empty() {
            vec![".".into()]
        } else {
            request.scope.inside.clone()
        })
    });
    let context = normalize_context(root, request.reads)?;
    // An invalid `baselines.yaml` is detected before spending on the author.
    baselines::read(root)?;
    let d = Project::new(root).job(id).dir();
    if crate::job::persistence::exists(&Project::new(root).job(id)) {
        return Err(crate::job::error::Error::JobAlreadyExists {
            id: id.to_string(),
            path: d.clone(),
        }
        .into());
    }
    orquesta_core::io(fs::create_dir_all(&d), &d)?;
    let _lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::New,
        &environment.origin,
    )?;
    let author = author_step(
        request.harness,
        request.model,
        request.task,
        writes,
        context.clone(),
    );
    let (review_harness, review_model) = review_model(root, request.harness, request.model);
    let review = review_step(
        id,
        "review".into(),
        review_harness,
        &review_model,
        context,
        None,
    );
    let author = Step::validate(author, &[], &[])?;
    let review = Step::validate(review, std::slice::from_ref(&author), &[])?;
    let c = Combination::from_steps(vec![author, review])?;
    let text = serde_saphyr::to_string(&c).map_err(|source| {
        crate::job::cycle::error::Error::PlanNotSerialized {
            id: id.to_string(),
            source: Box::new(source),
        }
    })?;
    propose_with_module_and_mark(
        environment.owner(),
        root,
        id,
        &text,
        request.module,
        Some(request.scope),
    )?;
    with_section(environment.owner(), root, id, |s| {
        let mut t = s.load_job()?;
        t.set_cap(request.max_cost)
            .map_err(|e| crate::job::error::Error::InvalidMaxCost { value: e.value })?;
        t.require_verification = request.require_verification;
        link(root, id, &mut t, request.part_of)?;
        approve_combination_in(s, root, id, &mut t, false).map(|_| ())
    })?;
    drop(_lock);
    run_combination(root, id, None, environment)
}
