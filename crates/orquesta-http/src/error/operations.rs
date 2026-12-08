//! The HTTP errors of this module.

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "http.operations")]
pub enum Error {
    #[error("project `{project}` does not exist")]
    #[es("no existe el proyecto `{project}`")]
    #[kind(NotFound)]
    ProjectNotFound { project: String },

    #[error("job `{id}` does not exist")]
    #[es("no existe la tarea `{id}`")]
    #[kind(NotFound)]
    JobNotFound { id: String },

    #[error("the project has an action in progress; wait for it to finish")]
    #[es("el proyecto tiene una acción en curso; espera a que termine")]
    #[kind(Busy)]
    ProjectBusySimple,

    #[error("the job has an action in progress; wait for it to finish")]
    #[es("la tarea tiene una acción en curso; espera a que termine")]
    #[kind(Busy)]
    JobBusy,

    #[error("unknown control `{action}`")]
    #[es("control desconocido `{action}`")]
    #[kind(Invalid)]
    UnknownControl { action: String },
}
