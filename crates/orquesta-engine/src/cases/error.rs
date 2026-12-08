//! The errors of this module: what happened, with the data that names it.

use std::path::PathBuf;

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.cases")]
pub enum Error {
    #[error("cannot read `{path}`: {source}")]
    #[es("no puedo leer `{path}`: {source}")]
    #[kind(by = Self::read_kind)]
    CannotRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(
        "the plan has models that require confirmation; open the plan review, change them or confirm the models before approving"
    )]
    #[es(
        "el plan tiene modelos que requieren confirmación; abre la revisión del plan, cámbialos o confirma los modelos antes de aprobar"
    )]
    #[kind(Invalid)]
    PlanNeedsConfirmation,

    #[error(
        "the map gives these areas a model that requires confirmation: {areas}; change them or confirm the models before approving"
    )]
    #[es(
        "el mapa da a estas áreas un modelo que requiere confirmación: {areas}; cámbialos o confirma los modelos antes de aprobar"
    )]
    #[kind(Invalid)]
    MapNeedsConfirmation { areas: String },

    #[error("missing file path after `@`")]
    #[es("después de `@` falta la ruta del archivo")]
    #[kind(Invalid)]
    TaskWithoutPath,

    #[error("the task cannot leave the project")]
    #[es("la tarea no puede salir del proyecto")]
    #[kind(Invalid)]
    TaskOutsideProject,

    #[error("the task cannot be empty")]
    #[es("la tarea no puede estar vacía")]
    #[kind(Invalid)]
    EmptyTask,

    #[error("the task is too long")]
    #[es("la tarea es demasiado larga")]
    #[kind(Invalid)]
    TaskTooLong,

    #[error("{halt}")]
    #[es("{halt}")]
    #[kind(wrap)]
    PlanProposal { halt: Box<crate::job::Halt> },

    /// The request's rules: each case validates them before running, so the UI and the CLI say the same.
    #[error(
        "with plan, each step declares where it writes and what it reads: remove writes and context"
    )]
    #[es("con plan, cada paso declara dónde escribe y qué lee: saca escribe y contexto")]
    #[kind(Invalid)]
    PlanWithWritesAndContext,

    #[error("an intent writes its own plan: it does not go with a plan, writes or context")]
    #[es("una intención escribe su propio plan: no va con plan, escribe ni contexto")]
    #[kind(Invalid)]
    IntentWithPlanOrPaths,

    #[error("options belong to an intent: add `--intent`")]
    #[es("las opciones son de una intención: agrega `--intent`")]
    #[kind(Invalid)]
    OptionsWithoutIntent,

    #[error("to reject, a reason is needed")]
    #[es("para rechazar hace falta un motivo")]
    #[kind(Invalid)]
    RejectionWithoutReason,

    #[error("the reason is too long")]
    #[es("el motivo es demasiado largo")]
    #[kind(Invalid)]
    ReasonTooLong,

    #[error("the parallel value must be greater than zero")]
    #[es("el paralelo tiene que ser mayor que cero")]
    #[kind(Invalid)]
    ParallelZero,

    #[error("the review focus cannot be empty")]
    #[es("el foco de la revisión no puede estar vacío")]
    #[kind(Invalid)]
    EmptyFocus,

    #[error("the review focus is too long")]
    #[es("el foco de la revisión es demasiado largo")]
    #[kind(Invalid)]
    FocusTooLong,

    #[error("the fix decision cannot be empty")]
    #[es("la decisión de la corrección no puede estar vacía")]
    #[kind(Invalid)]
    EmptyDecision,

    #[error("the fix message cannot be empty")]
    #[es("el mensaje de la corrección no puede estar vacío")]
    #[kind(Invalid)]
    EmptyFixMessage,

    #[error("the fix message is too long")]
    #[es("el mensaje de la corrección es demasiado largo")]
    #[kind(Invalid)]
    FixMessageTooLong,
}

impl Error {
    /// The path was written by the person: if it is missing, that is theirs; if it cannot be read, not.
    fn read_kind(&self) -> crate::Kind {
        match self {
            Error::CannotRead { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
                crate::Kind::NotFound
            }
            _ => crate::Kind::Internal,
        }
    }
}

/// An error from this module halts a run as a failure. It lives here and not next to `Halt`: the
/// type below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}
