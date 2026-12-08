//! The errors of this module: what happened, with the data that names it.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.preparation")]
pub enum Error {
    #[error("a preparation proposal is already open: {id}")]
    #[es("ya hay una propuesta de preparación abierta: {id}")]
    #[kind(Busy)]
    PreparationOpen { id: String },

    #[error("the agent of the preparation proposal did not report its session; see {path}")]
    #[es("el agente de la propuesta de preparación no informó su sesión; ver {path}")]
    #[kind(Invalid)]
    PreparationWithoutSession { path: PathBuf },

    #[error("the proposal `{id}` is already archived")]
    #[es("la propuesta `{id}` ya está archivada")]
    #[kind(Invalid)]
    ProposalArchived { id: String },

    #[error(
        "saving `{id}` would lose its {pieces}: they are invalid or were left out; confirm to discard them"
    )]
    #[es(
        "guardar `{id}` perdería su {pieces}: son inválidas o se dejaron fuera; confirma para descartarlas"
    )]
    #[kind(Invalid)]
    ProposalPiecesLost { id: String, pieces: String },

    #[error("`{id}` is not a preparation proposal: cannot archive it as such")]
    #[es("`{id}` no es una propuesta de preparación: no se puede archivar como tal")]
    #[kind(Invalid)]
    ProposalNotPreparation { id: String },

    #[error("the proposal `{id}` is running: wait for it to finish")]
    #[es("la propuesta `{id}` está corriendo: espera a que termine")]
    #[kind(Busy)]
    ProposalRunning { id: String },

    #[error("another process is changing the project's preparation: try again when it finishes")]
    #[es("otro está cambiando la preparación del proyecto: prueba cuando termine")]
    #[kind(Busy)]
    PreparationChanging,

    #[error("could not serialize the services: {source}")]
    #[es("no se pudieron serializar los servicios: {source}")]
    #[kind(Internal)]
    ServicesNotSerialized {
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },

    #[error("could not serialize the bases: {source}")]
    #[es("no se pudieron serializar las bases: {source}")]
    #[kind(Internal)]
    BaselinesNotSerialized {
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },
}

/// An error of this module halts a run as a failure. It lives here and not next to `Halt`: the type
/// below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}
