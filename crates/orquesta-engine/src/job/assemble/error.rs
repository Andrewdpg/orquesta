//! The errors of `job::assemble`: what happened, with the data that names it.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.assemble")]
pub enum Error {
    #[error("step `{step}`: is an approval step and no agent runs")]
    #[es("paso `{step}`: es de aprobación y no corre ningún agente")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    StepRunsNoAgent { step: String },
    #[error("step `{step}`: role `{role}` is no longer in the catalog")]
    #[es("paso `{step}`: el rol `{role}` ya no está en el catálogo")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    RoleNotInCatalog { step: String, role: String },
    #[error("step `{step}`: there is no author session to resume yet")]
    #[es("paso `{step}`: todavía no hay sesión del autor que reanudar")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    NoAuthorStepSession { step: String },
    #[error("step `{step}`: the instrument it measures has no manifest")]
    #[es("paso `{step}`: el instrumento que mide no tiene manifiesto")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    MeasuredWithoutManifest { step: String },
    #[error(
        "step `{step}`: everything it can write is frozen by the instrument; it needs to write something outside the instrument"
    )]
    #[es(
        "paso `{step}`: todo lo que puede escribir queda congelado por el instrumento; necesita escribir algo fuera del instrumento"
    )]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    MeasuredAllFrozen { step: String },
    #[error("step `{step}`: `shape: answer` needs a review before the one it depends on")]
    #[es("paso `{step}`: `shape: answer` necesita una revisión antes de la que dependa")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    AnswerWithoutReview { step: String },
    #[error("`{path}`: {source}")]
    #[es("`{path}`: {source}")]
    #[kind(wrap = source)]
    FindingsNotCounted {
        path: PathBuf,
        #[source]
        source: Box<crate::Error>,
    },
    #[error("step `{step}`: current decisions are missing")]
    #[es("paso `{step}`: faltan las decisiones vigentes")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    NoCurrentDecisions { step: String },
    #[error("the structure of `{step}` in `{id}` is not approved yet: {path} does not exist")]
    #[es("la estructura de `{step}` en `{id}` todavía no está aprobada: no existe {path}")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    ApprovedStructureNotFound {
        step: String,
        id: String,
        path: PathBuf,
    },
    #[error("`{id}` has no step `{step}` with `proposes_structure`")]
    #[es("`{id}` no tiene un paso `{step}` con `proposes_structure`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    NoProposesStructure { id: String, step: String },
}
