//! The errors of this HTTP module.

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "http.views")]
pub enum Error {
    #[error("{source}")]
    #[es("{source}")]
    #[kind(by = Self::view_kind)]
    EngineView {
        #[source]
        source: Box<orquesta_engine::Error>,
    },

    #[error("{source}")]
    #[es("{source}")]
    #[kind(wrap)]
    Preparation {
        #[source]
        source: Box<orquesta_engine::Error>,
    },

    #[error("could not serialize job detail: {source}")]
    #[es("no se pudo serializar el detalle de la tarea: {source}")]
    #[kind(Internal)]
    DetailNotSerializable {
        #[source]
        source: serde_json::Error,
    },

    #[error("the job is not on disk")]
    #[es("la tarea no está en disco")]
    #[kind(NotFound)]
    JobNotOnDisk,

    #[error("`{path}` does not exist")]
    #[es("no existe `{path}`")]
    #[kind(NotFound)]
    PathNotFound { path: String },

    #[error("the path is outside the job")]
    #[es("la ruta sale de la tarea")]
    #[kind(Invalid)]
    PathLeavesJob,

    #[error("`{path}` is not a file")]
    #[es("`{path}` no es un archivo")]
    #[kind(Invalid)]
    PathNotFile { path: String },

    #[error("`{path}` is {mb} MB; open it from the terminal")]
    #[es("`{path}` pesa {mb} MB; ábrelo desde la terminal")]
    #[kind(TooLarge)]
    ArtifactTooLarge { path: String, mb: u64 },

    #[error("`{path}` is not text")]
    #[es("`{path}` no es texto")]
    #[kind(Unsupported)]
    ArtifactNotText { path: String },

    #[error("could not serialize artifact: {source}")]
    #[es("no se pudo serializar el artefacto: {source}")]
    #[kind(Internal)]
    ArtifactNotSerializable {
        #[source]
        source: serde_json::Error,
    },

    #[error("subagent `{name}` does not exist")]
    #[es("no existe el subagente `{name}`")]
    #[kind(NotFound)]
    SubagentNotFound { name: String },

    #[error("invalid subagent name")]
    #[es("nombre de subagente inválido")]
    #[kind(Invalid)]
    InvalidSubagent,

    #[error("could not serialize trace: {source}")]
    #[es("no se pudo serializar la traza: {source}")]
    #[kind(Internal)]
    TraceNotSerializable {
        #[source]
        source: serde_json::Error,
    },
}

impl Error {
    /// A view brings no data from the request: if its source says "invalid", what is invalid is the
    /// state on disk (a broken manifest) and it is a 500. "Not found" and "busy" pass through as is.
    fn view_kind(&self) -> orquesta_core::Kind {
        match self {
            Error::EngineView { source } => match source.kind() {
                orquesta_core::Kind::Invalid => orquesta_core::Kind::Internal,
                other => other,
            },
            // Only its variant uses it (`#[kind(by = …)]`); no other variant reaches here.
            _ => orquesta_core::Kind::Internal,
        }
    }
}
