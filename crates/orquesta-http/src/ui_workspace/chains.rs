//! «New journey»: the jobs of a template, each starting from the previous one.

use crate::dto;
use crate::error::R;
use crate::server::Server;
use orquesta_domain::harness::Harness;
use orquesta_engine::{cases, chains};
use orquesta_presentation::view;
use std::path::PathBuf;
use std::sync::Arc;

use super::projects::project;
use super::{Answer, Request, answer, body};

/// Creates the jobs of the template `template` for a task in project `pid`, or in a new worktree of it
/// named after the journey. It launches nothing: the jobs are proposed and linked, ready to be approved.
pub(super) fn create_chain(server: &Arc<Server>, p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::CreateChain = body(&p.body, crate::error::actions::Body::Project)?;
        Ok(Answer::json(build(server, &root, pid, body)?))
    })
}

fn build(
    server: &Arc<Server>,
    root: &PathBuf,
    pid: &str,
    body: dto::CreateChain,
) -> R<view::ChainCreated> {
    let chain = chains::read(root, &body.template)?;
    let harness = body
        .harness
        .as_deref()
        .map(str::parse::<Harness>)
        .transpose()?;
    let (harness, model) = orquesta_env::config::resolve(harness, body.model.as_deref())
        .map_err(orquesta_engine::Error::from)?;
    let name = match body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(n) => n.to_string(),
        None => chains::name_from(&body.task)
            .ok_or_else(|| orquesta_engine::Error::from(chains::Error::NoName))?,
    };
    if body.after.is_some() && body.worktree {
        return Err(orquesta_engine::Error::from(chains::Error::AfterInWorktree).into());
    }
    // The ids are checked before anything is created: a worktree is not left behind for a taken id.
    chains::ids(&chain, &name)?;
    // And the task and the templates, for the same reason: nothing is made for a journey that cannot be.
    chains::plans(root, &chain, &body.task, (harness, &model))?;
    let (project, target) = if body.worktree {
        let created = cases::CreateWorktree {
            branch: name.clone(),
            base: None,
        }
        .execute(&server.ops.loose_environment(root))?;
        (created.id, created.root)
    } else {
        (pid.to_string(), root.clone())
    };
    let environment = server.ops.loose_environment(&target);
    let journey = chains::Journey {
        name: &name,
        task: &body.task,
        module: body
            .module
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty()),
        after: body.after.as_deref(),
        templates_from: body.worktree.then_some(root.as_path()),
    };
    let made = chains::create(
        environment.owner(),
        &target,
        &chain,
        &journey,
        (harness, &model),
        &environment.origin,
    )?;
    Ok(view::ChainCreated {
        ok: true,
        project,
        root: target.display().to_string(),
        degraded: made
            .iter()
            .filter_map(|c| {
                c.degraded.as_ref().map(|d| view::ChainDegraded {
                    job: c.id.clone(),
                    asked: d.asked.clone(),
                    used: d.used.clone(),
                })
            })
            .collect(),
        jobs: made.into_iter().map(|c| c.id).collect(),
    })
}
