use crate::error::R;
use orquesta_engine::job;
use orquesta_engine::job::queries::ArtifactError;
use orquesta_presentation::view::artifact;
use std::path::Path;

pub(crate) fn read_artifact(
    root: &Path,
    id: &str,
    path: &str,
    from_area: bool,
) -> R<serde_json::Value> {
    let not_found = || crate::error::operations::Error::JobNotFound { id: id.to_string() };
    let id = orquesta_engine::JobId::new(id).map_err(|_| not_found())?;
    // One that is missing is 404; one that cannot be read is an orquesta error, not "no existe" (8s).
    match job::queries::load(root, &id) {
        Ok(_) => {}
        Err(e) if e.kind() == orquesta_engine::Kind::NotFound => return Err(not_found().into()),
        Err(e) => return Err(e.into()),
    }
    let content = artifact::artifact(root, &id, path, from_area).map_err(artifact_error)?;
    // The HTTP edge keeps the alphabetical key order that the usual `Value` emitted.
    serde_json::to_value(content)
        .map_err(|source| crate::error::views::Error::ArtifactNotSerializable { source }.into())
}

/// Each read failure keeps the text and the status it always had.
fn artifact_error(e: ArtifactError) -> crate::error::Error {
    use crate::error::views::Error as V;
    match e {
        ArtifactError::JobNotOnDisk => V::JobNotOnDisk,
        ArtifactError::PathNotFound { path } => V::PathNotFound { path },
        ArtifactError::PathLeavesJob => V::PathLeavesJob,
        ArtifactError::PathNotFile { path } => V::PathNotFile { path },
        ArtifactError::TooLarge { path, mb } => V::ArtifactTooLarge { path, mb },
        ArtifactError::NotText { path } => V::ArtifactNotText { path },
    }
    .into()
}
