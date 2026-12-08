use orquesta_engine::preparation;
use std::path::PathBuf;

use super::actions::with_free_project;
use super::{Answer, Request, answer, body};
use crate::error::Error;
use crate::server::Server;
use orquesta_presentation::view;
use std::sync::Arc;

pub(super) fn project_preparation(pid: &str) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    match preparation::state(&root) {
        Ok(e) => Answer::json(e),
        Err(e) => Answer::from(crate::error::views::Error::Preparation {
            source: Box::new(e),
        }),
    }
}

/// The folder of project `pid` (its stable id), with the error already in response form.
pub(super) fn project(pid: &str) -> Result<PathBuf, Answer> {
    crate::actions::root_of(pid).map_err(Answer::from)
}

/// The project's model policy as the file says it (the default one if there is no file).
pub(super) fn project_policy(pid: &str) -> Answer {
    answer(|| {
        Ok(Answer::json(
            orquesta_env::models::read(&project(pid)?).to_json(),
        ))
    })
}

/// The project's symlinks that leave it (see `orquesta_env::links`).
pub(super) fn outside_links(pid: &str) -> Answer {
    answer(|| {
        let links = orquesta_env::links::list(&project(pid)?)
            .map_err(|e| Error::from(orquesta_engine::Error::from(e)))?;
        Ok(Answer::json(links))
    })
}

/// What the project page can do with a link that leaves the project.
#[derive(Clone, Copy)]
pub(super) enum LinkAction {
    /// Let runs that do not write it read its target (`orquesta_env::links::allow_reading`).
    Allow,
    /// Replace it with a real folder (`orquesta_env::links::replace`).
    Replace,
}

/// Replacing changes the person's tree, so it waits for the project to be free; allowing only
/// writes the app's trust registry, like accepting the preparation.
pub(super) fn link_action(server: &Arc<Server>, p: &Request, pid: &str, a: LinkAction) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let b: crate::dto::LinkAction = body(&p.body, crate::error::actions::Body::Link)?;
        let Some(link) = b.link.filter(|l| !l.trim().is_empty()) else {
            return Err(crate::error::actions::Error::MissingLink.into());
        };
        let run = || {
            match a {
                LinkAction::Allow => orquesta_env::links::allow_reading(&root, &link),
                LinkAction::Replace => orquesta_env::links::replace(&root, &link),
            }
            .map(|()| Answer::json(view::Ok { ok: true }))
            .map_err(|e| Answer::from(Error::from(orquesta_engine::Error::from(e))))
        };
        match a {
            LinkAction::Allow => run(),
            LinkAction::Replace => with_free_project(
                server,
                pid,
                None,
                crate::error::operations::Error::ProjectBusySimple.into(),
                |_| run(),
            ),
        }
    })
}
