//! Saving the project's own templates (intents and journeys) from the templates page.

use crate::dto::{self, TemplateKind};
use crate::error::Error;
use orquesta_engine::templates::{self, Kind};
use orquesta_presentation::view;

use super::projects::project;
use super::{Answer, Request, answer, body};

/// Writes the template of the body in project `pid` if the engine accepts it; otherwise nothing is
/// written and the answer carries the reason. It writes only under the project's own `.orquesta/`.
pub(super) fn save(p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::SaveTemplate = body(&p.body, crate::error::actions::Body::Project)?;
        let kind = match body.kind {
            TemplateKind::Intent => Kind::Intent,
            TemplateKind::Journey => Kind::Journey,
        };
        let source = templates::render(&body.definition).map_err(Error::from)?;
        let path = templates::save(&root, kind, &body.name, &source, body.overwrite)
            .map_err(Error::from)?;
        Ok(Answer::json(view::TemplateSaved {
            name: body.name,
            path: path.display().to_string(),
        }))
    })
}

/// Deletes the own template of the body in project `pid`; where it replaced a built-in one, that comes back.
pub(super) fn delete(p: &Request, pid: &str) -> Answer {
    answer(|| {
        let root = project(pid)?;
        let body: dto::DeleteTemplate = body(&p.body, crate::error::actions::Body::Project)?;
        let kind = match body.kind {
            TemplateKind::Intent => Kind::Intent,
            TemplateKind::Journey => Kind::Journey,
        };
        let path = templates::delete(&root, kind, &body.name).map_err(Error::from)?;
        Ok(Answer::json(view::TemplateSaved {
            name: body.name,
            path: path.display().to_string(),
        }))
    })
}
