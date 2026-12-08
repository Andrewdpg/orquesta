//! The parts of saving the preparation that turn what the person sent into the text of each piece.

use super::Save;
use crate::R;
use crate::baselines;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::{BASELINES, DOCKERFILE, Project, SERVICES};
use orquesta_env::services::{self, Service};
use std::path::Path;

/// Copies each service file whose `from` is a project-relative path into the person's folder outside
/// the project and points the service at the copy.
fn copy_relative_files(root: &Path, services: &mut [Service]) -> R<()> {
    for s in services {
        for f in s.files.iter_mut().filter(|f| f.from.is_relative()) {
            f.from = services::copy_into_home(root, &s.name, &f.from.to_string_lossy())?;
        }
    }
    Ok(())
}

/// The pieces the proposal wrote that this save does not keep: archiving the proposal would lose them.
pub(super) fn lost_pieces(root: &Path, id: &JobId, g: &Save) -> R<Vec<&'static str>> {
    let dir = Project::new(root).job(id).proposal();
    let kept = [
        (DOCKERFILE, g.dockerfile.is_some()),
        (SERVICES, g.services.is_some()),
        (BASELINES, g.baselines.is_some()),
    ];
    let mut lost = Vec::new();
    for (name, kept) in kept {
        if !kept
            && agent::read_text(&dir, name, agent::CAP)
                .if_exists()?
                .is_some()
        {
            lost.push(name);
        }
    }
    Ok(lost)
}

/// The text of `services.yaml` for the services of this save, validated; `None` if it saves none.
pub(super) fn services_text(root: &Path, g: &Save) -> R<Option<String>> {
    let Some(s) = &g.services else {
        return Ok(None);
    };
    let mut s = s.clone();
    if g.copy_files == Some(true) {
        copy_relative_files(root, &mut s)?;
    }
    let text = serde_saphyr::to_string(&s).map_err(|source| {
        crate::preparation::error::Error::ServicesNotSerialized {
            source: Box::new(source),
        }
    })?;
    let path = Project::new(root).services();
    let mut read_files = services::from_text(&text).map_err(|e| crate::Error::Context {
        context: path.display().to_string(),
        source: Box::new(e.into()),
    })?;
    services::validate_files(root, &mut read_files).map_err(|e| crate::Error::Context {
        context: path.display().to_string(),
        source: Box::new(e.into()),
    })?;
    Ok(Some(text))
}

/// The text of `baselines.yaml` for this save, validated; `None` if it saves none.
pub(super) fn baselines_text(root: &Path, g: &Save) -> R<Option<String>> {
    let Some(b) = &g.baselines else {
        return Ok(None);
    };
    let text = serde_saphyr::to_string(b).map_err(|source| {
        crate::preparation::error::Error::BaselinesNotSerialized {
            source: Box::new(source),
        }
    })?;
    baselines::from_text(root, &text)?;
    Ok(Some(text))
}
