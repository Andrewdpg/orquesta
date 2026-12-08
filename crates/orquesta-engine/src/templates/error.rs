//! The errors of saving a template: what is wrong with the request, apart from the template itself
//! (that is the loader's error of its kind, `intents::Error` or `chains::Error`).

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.templates")]
pub enum Error {
    #[error("a template cannot be empty")]
    #[es("una plantilla no puede estar vacía")]
    #[kind(Invalid)]
    Empty,

    #[error("a template cannot be larger than {max} bytes")]
    #[es("una plantilla no puede pesar más de {max} bytes")]
    #[kind(Invalid)]
    TooLarge { max: usize },

    #[error("`{}` already exists: saving would replace it", .path)]
    #[es("`{}` ya existe: guardar la reemplazaría", .path)]
    #[kind(Invalid)]
    Exists { path: String },

    #[error("`{}` does not exist, so there is nothing to delete", .path)]
    #[es("`{}` no existe, así que no hay nada que borrar", .path)]
    #[kind(Invalid)]
    Missing { path: String },

    #[error("the intent `{name}` is used by the journeys {journeys}: change them first")]
    #[es("la intención `{name}` la usan los recorridos {journeys}: cámbialos antes")]
    #[kind(Invalid)]
    InUse { name: String, journeys: String },

    #[error("the template cannot be written as a file: {reason}")]
    #[es("la plantilla no se puede escribir como archivo: {reason}")]
    #[kind(Invalid)]
    NotRenderable { reason: String },
}
