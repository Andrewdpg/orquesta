//! The errors of the chain templates: each names the file and the field.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.chains")]
pub enum Error {
    #[error("`{}` is malformed: {source}", .path.display())]
    #[es("`{}` mal formada: {source}", .path.display())]
    #[kind(Invalid)]
    Malformed {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },

    #[error("`{}`: `jobs` is empty: a chain needs at least one job", .path.display())]
    #[es("`{}`: `jobs` está vacío: una cadena necesita al menos una tarea", .path.display())]
    #[kind(Invalid)]
    NoJobs { path: PathBuf },

    #[error("`{}`: the job name `{name}` must use lowercase letters, numbers and hyphens", .path.display())]
    #[es("`{}`: el nombre de tarea `{name}` va con minúsculas, números y guiones", .path.display())]
    #[kind(Invalid)]
    JobName { path: PathBuf, name: String },

    #[error("`{}`: the job `{name}` is repeated", .path.display())]
    #[es("`{}`: la tarea `{name}` está repetida", .path.display())]
    #[kind(Invalid)]
    JobRepeated { path: PathBuf, name: String },

    #[error("`{}`: the job `{name}` has an empty `task`; leave it out to use the journey's", .path.display())]
    #[es("`{}`: la tarea `{name}` tiene `task` vacío; omítelo para usar el del recorrido", .path.display())]
    #[kind(Invalid)]
    JobWithoutTask { path: PathBuf, name: String },

    #[error("`{}`: the job `{name}` uses the intent `{intent}`, which does not exist", .path.display())]
    #[es("`{}`: la tarea `{name}` usa la intención `{intent}`, que no existe", .path.display())]
    #[kind(Invalid)]
    UnknownIntent {
        path: PathBuf,
        name: String,
        intent: String,
    },

    #[error("`{}`: the job `{name}` uses the intent `{intent}`, which cannot be used: {reason}", .path.display())]
    #[es("`{}`: la tarea `{name}` usa la intención `{intent}`, que no se puede usar: {reason}", .path.display())]
    #[kind(Invalid)]
    UnusableIntent {
        path: PathBuf,
        name: String,
        intent: String,
        reason: String,
    },

    #[error("`{}`: the job `{name}` asks for the option `{option}`, which the intent `{intent}` does not have", .path.display())]
    #[es("`{}`: la tarea `{name}` pide la opción `{option}`, que la intención `{intent}` no tiene", .path.display())]
    #[kind(Invalid)]
    UnknownOption {
        path: PathBuf,
        name: String,
        intent: String,
        option: String,
    },

    #[error("`{}`: the job `{name}` starts from `{after}`, which is not a job before it in the list", .path.display())]
    #[es("`{}`: la tarea `{name}` parte de `{after}`, que no es una tarea anterior de la lista", .path.display())]
    #[kind(Invalid)]
    AfterNotBefore {
        path: PathBuf,
        name: String,
        after: String,
    },

    #[error("`{}`: the job `{name}` lists `{after}` twice in `after`", .path.display())]
    #[es("`{}`: la tarea `{name}` repite `{after}` en `after`", .path.display())]
    #[kind(Invalid)]
    AfterRepeated {
        path: PathBuf,
        name: String,
        after: String,
    },

    #[error(
        "a journey that continues a job cannot be created in a new worktree: the job is in another folder"
    )]
    #[es(
        "un recorrido que sigue a una tarea no se puede crear en un worktree nuevo: la tarea está en otra carpeta"
    )]
    #[kind(Invalid)]
    AfterInWorktree,

    #[error("a journey needs a task: say what it is for")]
    #[es("un recorrido necesita una tarea: di para qué es")]
    #[kind(Invalid)]
    EmptyTask,

    #[error("cannot derive a name from the task: give one with `--name`")]
    #[es("no se puede derivar un nombre de la tarea: da uno con `--name`")]
    #[kind(Invalid)]
    NoName,

    #[error("there is no chain `{name}` in `{}`", .dir.display())]
    #[es("no hay una cadena `{name}` en `{}`", .dir.display())]
    #[kind(NotFound)]
    Unknown { name: String, dir: PathBuf },

    #[error("`{}` is a link or not a plain file: a template has to be a regular file", .path.display())]
    #[es("`{}` es un enlace o no es un archivo común: una plantilla tiene que ser un archivo normal", .path.display())]
    #[kind(Invalid)]
    NotPlain { path: PathBuf },

    #[error("`{name}` is not a valid name: lowercase letters, numbers and hyphens")]
    #[es("`{name}` no es un nombre válido: minúsculas, números y guiones")]
    #[kind(Invalid)]
    Name { name: String },

    #[error("the job `{id}` already exists: the journey would not replace it")]
    #[es("la tarea `{id}` ya existe: el recorrido no la reemplazaría")]
    #[kind(Invalid)]
    JobExists { id: String },
}
