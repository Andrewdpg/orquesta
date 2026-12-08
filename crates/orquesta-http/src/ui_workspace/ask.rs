//! The simple question from the side panel: one read-only agent answers about the project.

use crate::dto;
use crate::error::Error;
use crate::server::Server;
use orquesta_engine::ask;
use orquesta_presentation::view;
use std::sync::Arc;

use super::projects::project;
use super::{Answer, Request, answer, body};

/// `POST /api/projects/<id>/ask`: blocks until the agent answers. It does not lease the project: it
/// only reads, so it works while a job runs. Nothing is stored.
pub(super) fn ask(server: &Arc<Server>, p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::AskQuestion = body(&p.body, crate::error::actions::Body::Project)?;
        let environment = server.ops.loose_environment(&root);
        let a =
            ask::ask(&environment, &body.question, body.model.as_deref()).map_err(Error::from)?;
        Ok(Answer::json(view::Asked {
            text: a.text,
            cost_usd: a.cost_usd,
            seconds: a.seconds,
            agent: a.agent,
            read: a.read,
        }))
    })
}
