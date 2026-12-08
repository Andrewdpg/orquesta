//! The store's error: reading or writing the state document of a job.

use std::path::PathBuf;

pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "store")]
pub enum Error {
    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Domain(#[from] orquesta_domain::Error),
    #[error("job `{id}` does not exist ({path})")]
    #[es("no existe la tarea `{id}` ({path})")]
    #[kind(NotFound)]
    JobNotFound { id: String, path: PathBuf },
    #[error("job `{id}`, `{path}` is malformed: {source}")]
    #[es("tarea `{id}`, `{path}` mal formado: {source}")]
    #[kind(Invalid)]
    MalformedDecisions {
        id: String,
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("`{path}` is malformed: {source}")]
    #[es("`{path}` mal formado: {source}")]
    #[kind(Invalid)]
    MalformedJob {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("`{path}` is malformed: {source}")]
    #[es("`{path}` mal formado: {source}")]
    #[kind(Invalid)]
    MalformedState {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Invalid)]
    MalformedPending {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("`{path}`: the job is not valid: {reason}")]
    #[es("`{path}`: la tarea no es válida: {reason}")]
    #[kind(Invalid)]
    InvalidJob { path: PathBuf, reason: String },
    #[error("could not serialize the state of `{id}`: {source}")]
    #[es("no se pudo serializar el estado de `{id}`: {source}")]
    #[kind(Internal)]
    StateNotSerializable {
        id: String,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "`{path}` is from another orquesta version (schema {schema}); delete it or open the job with that version"
    )]
    #[es(
        "`{path}` es de otra versión de orquesta (esquema {schema}); bórralo o abre la tarea con esa versión"
    )]
    #[kind(Conflict)]
    OtherSchema { path: PathBuf, schema: u64 },
    /// Tests only: the document write fails, like a full disk.
    #[cfg(any(test, feature = "test-support"))]
    #[error("injected failure on commit")]
    #[es("falla inyectada al confirmar")]
    #[kind(Internal)]
    InjectedFailure,
}
