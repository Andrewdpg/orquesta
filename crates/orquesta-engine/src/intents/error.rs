//! The errors of the intent templates: each names the file, the field and, for a plan, the options.

use orquesta_domain::floor;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.intents")]
pub enum Error {
    #[error("`{}` is malformed: {source}", .path.display())]
    #[es("`{}` mal formada: {source}", .path.display())]
    #[kind(Invalid)]
    Malformed {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },

    #[error("`{}`: step `{step}`: {reason}", .path.display())]
    #[es("`{}`: paso `{step}`: {reason}", .path.display())]
    #[kind(Invalid)]
    Step {
        path: PathBuf,
        step: String,
        reason: String,
    },

    #[error("`{}`: `steps` is empty: an intent needs at least one step", .path.display())]
    #[es("`{}`: `steps` está vacío: una intención necesita al menos un paso", .path.display())]
    #[kind(Invalid)]
    NoSteps { path: PathBuf },

    #[error("`{}`: the option name `{name}` must use lowercase letters, numbers and hyphens", .path.display())]
    #[es("`{}`: el nombre de opción `{name}` va con minúsculas, números y guiones", .path.display())]
    #[kind(Invalid)]
    OptionName { path: PathBuf, name: String },

    #[error("`{}`: an intent can have at most {max} options", .path.display())]
    #[es("`{}`: una intención puede tener como máximo {max} opciones", .path.display())]
    #[kind(Invalid)]
    TooManyOptions { path: PathBuf, max: usize },

    #[error("`{}`: step `{step}` mentions the option `{option}`, which is not declared in `options`", .path.display())]
    #[es("`{}`: el paso `{step}` menciona la opción `{option}`, que no está declarada en `options`", .path.display())]
    #[kind(Invalid)]
    UndeclaredOption {
        path: PathBuf,
        step: String,
        option: String,
    },

    #[error("`{}`: `requires` and `fallback` go together", .path.display())]
    #[es("`{}`: `requires` y `fallback` van juntos", .path.display())]
    #[kind(Invalid)]
    RequiresWithoutFallback { path: PathBuf },

    #[error("`{}`: `fallback: {name}` is not a valid intent without `requires`", .path.display())]
    #[es("`{}`: `fallback: {name}` no es una intención válida y sin `requires`", .path.display())]
    #[kind(Invalid)]
    BadFallback { path: PathBuf, name: String },

    #[error("`{}`: `fallback: {name}` has no option `{option}`: a job that degrades keeps the options the person chose, so the fallback must declare them all", .path.display())]
    #[es("`{}`: `fallback: {name}` no tiene la opción `{option}`: una tarea que degrada conserva las opciones elegidas, así que el fallback debe declararlas todas", .path.display())]
    #[kind(Invalid)]
    FallbackLacksOption {
        path: PathBuf,
        name: String,
        option: String,
    },

    #[error("`{}`: the plan {with} cannot be read: {source}", .path.display())]
    #[es("`{}`: el plan {with} no se puede leer: {source}", .path.display())]
    #[kind(wrap = source)]
    Plan {
        path: PathBuf,
        /// Which options were on, for the message («with no options», «with `tdd`»).
        with: String,
        #[source]
        source: Box<crate::Error>,
    },

    #[error("`{}`: the plan {with} breaks the rules floor: {}", .path.display(), .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("`{}`: el plan {with} no cumple el piso de reglas: {}", .path.display(), orquesta_core::join_messages(errors, locale, "; "))]
    #[kind(Invalid)]
    Floor {
        path: PathBuf,
        with: String,
        errors: Vec<floor::Error>,
    },

    #[error("the plan could not be written: {reason}")]
    #[es("no se pudo escribir el plan: {reason}")]
    #[kind(Invalid)]
    Write { reason: String },

    #[error("there is no intent `{name}`")]
    #[es("no hay una intención `{name}`")]
    #[kind(NotFound)]
    Unknown { name: String },

    #[error("`{}` is a link or not a plain file: a template has to be a regular file", .path.display())]
    #[es("`{}` es un enlace o no es un archivo común: una plantilla tiene que ser un archivo normal", .path.display())]
    #[kind(Invalid)]
    NotPlain { path: PathBuf },

    #[error("`{name}` is not a valid name: lowercase letters, numbers and hyphens")]
    #[es("`{name}` no es un nombre válido: minúsculas, números y guiones")]
    #[kind(Invalid)]
    Name { name: String },

    #[error("the intent `{intent}` has no option `{option}`")]
    #[es("la intención `{intent}` no tiene la opción `{option}`")]
    #[kind(Invalid)]
    UnknownOption { intent: String, option: String },
}
