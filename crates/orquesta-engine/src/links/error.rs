//! The errors of this module: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.links")]
pub enum Error {
    #[error("job `{id}` does not exist in {root}")]
    #[es("la tarea `{id}` no existe en {root}")]
    #[kind(Invalid)]
    OriginNotFound { id: String, root: String },

    #[error("`{id}` is repeated in parte_de")]
    #[es("`{id}` está repetido en parte_de")]
    #[kind(Invalid)]
    RepeatedOrigin { id: String },

    #[error("cycle: `{job}` is already part of `{id}`, cannot be its origin")]
    #[es("ciclo: `{job}` ya parte de `{id}`, no puede ser su origen")]
    #[kind(Invalid)]
    Cycle { job: String, id: String },

    #[error(
        "`{job}` is ambiguous: it is in {other} and in {root}; inherited questions are named only by job id, so two `{job}` from different projects cannot come in"
    )]
    #[es(
        "`{job}` es ambiguo: está en {other} y en {root}; las preguntas heredadas se nombran solo con el id de la tarea, así que no pueden venir dos `{job}` de proyectos distintos"
    )]
    #[kind(Invalid)]
    AmbiguousOrigin {
        job: String,
        other: String,
        root: String,
    },

    #[error(
        "`{id}` cannot be approved yet: its origin {origins} is halted; resolve it first (look at its evidence and approve or close it), or remove it from the origins"
    )]
    #[es(
        "`{id}` todavía no se puede aprobar: su origen {origins} está frenado; resuélvelo primero (mira su evidencia y apruébalo o ciérralo), o quítalo de los orígenes"
    )]
    #[kind(Invalid)]
    HaltedOrigin { id: String, origins: String },

    #[error("could not serialize the snapshot: {source}")]
    #[es("no se pudo serializar la foto: {source}")]
    #[kind(Internal)]
    SnapshotNotSerialized {
        #[source]
        source: serde_json::Error,
    },

    #[error("`{id}`: cannot read the origin {origins}; fix the path or remove it from parte_de")]
    #[es("`{id}`: no se puede leer el origen {origins}; arregla la ruta o sácalo de parte_de")]
    #[kind(Invalid)]
    UnreadableOrigin { id: String, origins: String },
}

/// An error of this module halts a run as a failure. It lives here and not next to `Halt`: the type
/// below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}
