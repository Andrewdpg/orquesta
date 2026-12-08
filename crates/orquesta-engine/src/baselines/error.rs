//! The errors of this module: what happened, with the data that names it.

use std::path::PathBuf;

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.baselines")]
pub enum Error {
    #[error("`{path}` is malformed: {source}")]
    #[es("`{path}` mal formado: {source}")]
    #[kind(Invalid)]
    MalformedBaselines {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },

    #[error("`{path}`: `intentos` must be 1 or more")]
    #[es("`{path}`: `intentos` tiene que ser 1 o más")]
    #[kind(Invalid)]
    BaselineAttempts { path: PathBuf },

    #[error("guideline `{value}`: must be a relative path inside the project")]
    #[es("lineamiento `{value}`: tiene que ser una ruta relativa adentro del proyecto")]
    #[kind(Invalid)]
    GuidelineRelative { value: String },

    #[error("guideline `{value}` is outside the project")]
    #[es("lineamiento `{value}` está fuera del proyecto")]
    #[kind(Invalid)]
    GuidelineOutside { value: String },

    #[error("guideline `{value}`: does not exist")]
    #[es("lineamiento `{value}`: no existe")]
    #[kind(Invalid)]
    GuidelineNotFound { value: String },

    #[error("`{field}` of `{check}`: `{value}` must be a relative path inside the project")]
    #[es("`{field}` de `{check}`: `{value}` tiene que ser una ruta relativa adentro del proyecto")]
    #[kind(Invalid)]
    CheckPathRelative {
        field: &'static str,
        check: String,
        value: String,
    },

    #[error("the project does not declare baselines (.orquesta/baselines.yaml)")]
    #[es("el proyecto no declara bases (.orquesta/baselines.yaml)")]
    #[kind(Invalid)]
    ProjectWithoutBaselines,

    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
}

/// An error from this module halts a run as a failure. It lives here and not next to `Halt`: the type
/// below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}
