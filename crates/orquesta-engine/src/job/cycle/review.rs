use super::super::lock::take_in_progress;
use super::super::logs::require_no_rejections;
use super::super::persistence::require_job;
use super::super::read::{load, require};
use super::super::steps::{add, author_reads, review_step, unique_name};
use super::super::types::Halt;
use super::common::read_plan;
use super::common::require_no_open_short_question;
use super::common::{publish_and_run, review_model};
use crate::baselines;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::paths::REVIEW;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_domain::verb::Verb;
use orquesta_env::environment::Environment;
use std::path::Path;

pub fn review(
    root: &Path,
    id: &JobId,
    harness: Option<Harness>,
    model: Option<&str>,
    focus: Option<&str>,
    seen: bool,
    environment: &Environment,
) -> Result<(Run, String), Halt> {
    require_job(root, id)?;
    let _lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::Review,
        &environment.origin,
    )?;
    let t = load(root, id)?;
    require_no_open_short_question(root, id)?;
    require(Verb::Review, &t, id)?;
    super::super::rounds::require_rounds(root, id)?;
    require_no_rejections(root, id, seen)?;
    baselines::read(root)?;
    let c = read_plan(root, id)?;
    // Without flags, the review uses the model of its role in the policy; if there is none, the author's.
    let (harness, model) = match (harness, model) {
        (None, None) => review_model(root, t.harness, &t.model),
        (a, m) => (a.unwrap_or(t.harness), m.unwrap_or(&t.model).to_string()),
    };
    let model = model.as_str();
    let name = unique_name(&c, "review");
    let review = format!("{REVIEW}/{id}/{name}/review.md");
    let step = review_step(
        id,
        name,
        harness,
        model,
        author_reads(&c),
        focus.map(String::from),
    );
    let c = add(c, step)?;
    let run = publish_and_run(root, id, &c, false, _lock, environment)?;
    Ok((run, review))
}
