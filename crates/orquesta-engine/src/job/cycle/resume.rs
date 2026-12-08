use super::super::lock::{LockGuard, take_in_progress};
use super::super::logs::require_no_rejections;
use super::super::persistence::require_job;
use super::super::prompts::PROMPT_FOLLOW_UP;
use super::super::read::{load, require};
use super::super::steps::{add, author_reads, author_writes, job_step, review_step, unique_name};
use super::super::types::Halt;
use super::common::read_plan;
use super::common::require_no_open_short_question;
use super::common::{publish_and_run, review_model};
use super::reopen::reopen_with;
use crate::baselines;
use crate::decisions as decisions_engine;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{DeclaredShape, Session};
use orquesta_domain::run::Run;
use orquesta_domain::verb::Verb;
use orquesta_env::environment::Environment;
use std::path::Path;

pub(crate) struct AuthorStepRequest<'a> {
    pub name: &'a str,
    pub task: &'a str,
    /// What the step reads after its task, kept beside the job and not in the plan; empty for none.
    pub attachment: &'a str,
    pub seen: bool,
    pub reopens: bool,
}

/// Adds a step that follows the author and its automatic review, and runs it. The checks that do not
/// depend on the stage come before reopening: one that fails cannot leave an approved job reopened
/// and without a step. The lock comes in taken from the caller.
pub(super) fn add_author_step(
    root: &Path,
    id: &JobId,
    lock: LockGuard,
    request: AuthorStepRequest<'_>,
    environment: &Environment,
) -> Result<Run, Halt> {
    let name = request.name;
    let task = request.task;
    let seen = request.seen;
    let reopens = request.reopens;
    require_no_open_short_question(root, id)?;
    require_no_rejections(root, id, seen)?;
    baselines::read(root)?;
    if reopens {
        reopen_with(
            environment.owner(),
            root,
            id,
            "le llegaron novedades",
            &lock,
        )?;
    }
    let t = load(root, id)?;
    require(Verb::Continue, &t, id)?;
    let c = read_plan(root, id)?;
    let writes = author_writes(&c);
    let reads = author_reads(&c);
    let step_name = unique_name(&c, name);
    if !request.attachment.is_empty() {
        let path = Project::new(root).job(id).attachment(&step_name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| orquesta_core::Error::Io {
                path: dir.to_path_buf(),
                source,
            })?;
        }
        orquesta_core::file::write_atomic(&path, request.attachment)?;
    }
    let step = job_step(super::super::steps::JobStepDeclaration {
        name: step_name,
        session: Session::Author,
        task: task.to_string(),
        writes,
        reads: reads.clone(),
        harness: t.harness,
        model: &t.model,
        shape: DeclaredShape::Free,
    });
    let c = add(c, step)?;
    let (review_harness, review_model) = review_model(root, t.harness, &t.model);
    let review = review_step(
        id,
        unique_name(&c, "review"),
        review_harness,
        &review_model,
        reads,
        None,
    );
    let c = add(c, review)?;
    publish_and_run(root, id, &c, true, lock, environment)
}

/// Adds a follow-up and its automatic review: it is new work, even if it resumes the author's session.
pub fn follow_up(
    root: &Path,
    id: &JobId,
    message: Option<&str>,
    seen: bool,
    environment: &Environment,
) -> Result<Run, Halt> {
    require_job(root, id)?;
    super::super::rounds::require_rounds(root, id)?;
    let lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::FollowUp,
        &environment.origin,
    )?;
    let run = add_author_step(
        root,
        id,
        lock,
        AuthorStepRequest {
            name: "follow-up",
            task: message.unwrap_or(PROMPT_FOLLOW_UP),
            attachment: "",
            seen,
            reopens: false,
        },
        environment,
    )?;
    decisions_engine::mark_followed(environment.owner(), root, id)?;
    Ok(run)
}
