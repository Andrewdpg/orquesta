//! The errors of this module: what happened, with the data that names it.

use std::path::PathBuf;

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

/// What an id names, so the error says it in the reader's language.
#[derive(Debug, Clone, Copy)]
pub enum IdKind {
    Project,
    Gate,
}

impl IdKind {
    fn en(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Gate => "gate",
        }
    }

    fn es(self) -> &'static str {
        match self {
            Self::Project => "proyecto",
            Self::Gate => "compuerta",
        }
    }
}

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.workspace")]
pub enum Error {
    #[error("`{path}` is malformed: {source}")]
    #[es("`{path}` mal formado: {source}")]
    #[kind(Invalid)]
    MalformedWorkspace {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },

    #[error("`{path}` has no git repos to declare as projects")]
    #[es("`{path}` no tiene repos git que declarar como proyectos")]
    #[kind(Invalid)]
    NoReposToDeclare { path: PathBuf },

    #[error("`{path}` already exists: it is not replaced")]
    #[es("`{path}` ya existe: no se reemplaza")]
    #[kind(Invalid)]
    WorkspaceExists { path: PathBuf },

    #[error("could not write the manifest: {source}")]
    #[es("no se pudo escribir el manifiesto: {source}")]
    #[kind(Internal)]
    NotSerialized {
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },

    #[error("the workspace needs a `name`")]
    #[es("el workspace necesita un `name`")]
    #[kind(Invalid)]
    WorkspaceWithoutName,

    #[error("the workspace needs at least one project")]
    #[es("el workspace necesita al menos un proyecto")]
    #[kind(Invalid)]
    WorkspaceWithoutProjects,

    #[error("project `{id}` is repeated")]
    #[es("el proyecto `{id}` está repetido")]
    #[kind(Invalid)]
    RepeatedProject { id: String },

    #[error("project `{id}` needs a `name`")]
    #[es("el proyecto `{id}` necesita un `name`")]
    #[kind(Invalid)]
    ProjectNeedsName { id: String },

    #[error("project `{id}` needs a `raiz`")]
    #[es("el proyecto `{id}` necesita una `raiz`")]
    #[kind(Invalid)]
    ProjectNeedsRoot { id: String },

    #[error("a release needs a `name`")]
    #[es("un release necesita un `name`")]
    #[kind(Invalid)]
    ReleaseWithoutName,

    #[error("release `{name}` is repeated")]
    #[es("el release `{name}` está repetido")]
    #[kind(Invalid)]
    RepeatedRelease { name: String },

    #[error("release `{name}` names an unknown project: `{project}`")]
    #[es("el release `{name}` nombra un proyecto desconocido: `{project}`")]
    #[kind(Invalid)]
    ReleaseUnknownProject { name: String, project: String },

    #[error("release `{name}` repeats the gate `{gate}`")]
    #[es("el release `{name}` repite la compuerta `{gate}`")]
    #[kind(Invalid)]
    ReleaseRepeatedGate { name: String, gate: String },

    #[error("`{path}` exists and is not a folder")]
    #[es("`{path}` existe y no es una carpeta")]
    #[kind(Invalid)]
    PathNotDir { path: PathBuf },

    #[error("the folder `{path}` is already registered as a project")]
    #[es("la carpeta `{path}` ya está registrada como proyecto")]
    #[kind(Invalid)]
    DirAlreadyRegistered { path: PathBuf },

    #[error("gate `{id}` needs a `name`")]
    #[es("la compuerta `{id}` necesita un `name`")]
    #[kind(Invalid)]
    GateWithoutName { id: String },

    #[error("{} without `id`", kind.en())]
    #[es("{} sin `id`", kind.es())]
    #[kind(Invalid)]
    NoId { kind: IdKind },

    #[error("{} `{id}`: use lowercase letters, digits, `-` or `_`", kind.en())]
    #[es("{} `{id}`: usa minúsculas, dígitos, `-` o `_`", kind.es())]
    #[kind(Invalid)]
    IdWithCharacters { kind: IdKind, id: String },

    #[error("the path of a project is empty")]
    #[es("la ruta de un proyecto está vacía")]
    #[kind(Invalid)]
    EmptyProjectPath,

    #[error("the project needs a name")]
    #[es("el proyecto necesita un nombre")]
    #[kind(Invalid)]
    ProjectNameEmpty,

    #[error("could not serialize `{path}`: {source}")]
    #[es("no se pudo serializar `{path}`: {source}")]
    #[kind(Internal)]
    WorkspaceNotSerialized {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },

    #[error("cannot create `{path}`: {source}")]
    #[es("no puedo crear `{path}`: {source}")]
    #[kind(Internal)]
    CannotCreate {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("project `{id}` does not exist")]
    #[es("no existe el proyecto `{id}`")]
    #[kind(NotFound)]
    ProjectNotFound { id: String },

    #[error("the context `{context}` of the workspace `{}` cannot be read: {source}", workspace.display())]
    #[es("no se puede leer el contexto `{context}` del workspace `{}`: {source}", workspace.display())]
    #[kind(Internal)]
    ContextNotFound {
        context: String,
        workspace: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("root `{path}` does not exist")]
    #[es("no existe la raíz `{path}`")]
    #[kind(NotFound)]
    RootNotFound { path: PathBuf },

    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),

    #[error(transparent)]
    #[kind(wrap)]
    Environment(#[from] orquesta_env::Error),
}

/// An error from this module halts a run as a failure. It lives here and not next to `Halt`: the type
/// below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}
