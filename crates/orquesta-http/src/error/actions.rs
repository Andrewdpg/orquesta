//! The errors of this HTTP module.

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

/// The JSON body that failed to parse, as the head of the error message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    Changes,
    Project,
    Plan,
    Module,
    Control,
    ConnectionRequest,
    Code,
    Workspace,
    Link,
}

impl orquesta_core::Message for Body {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        use orquesta_core::Locale::{En, Es};
        match (self, locale) {
            (Self::Changes, En) => "malformed changes".into(),
            (Self::Changes, Es) => "cambios mal formados".into(),
            (Self::Project, En) => "malformed project".into(),
            (Self::Project, Es) => "proyecto mal formado".into(),
            (Self::Plan, En) => "malformed plan".into(),
            (Self::Plan, Es) => "plan mal formado".into(),
            (Self::Module, En) => "malformed module".into(),
            (Self::Module, Es) => "módulo mal formado".into(),
            (Self::Control, En) => "malformed control".into(),
            (Self::Control, Es) => "control mal formado".into(),
            (Self::ConnectionRequest, En) => "malformed connection request".into(),
            (Self::ConnectionRequest, Es) => "pedido de conexión mal formado".into(),
            (Self::Code, En) => "malformed code".into(),
            (Self::Code, Es) => "código mal formado".into(),
            (Self::Workspace, En) => "malformed workspace".into(),
            (Self::Workspace, Es) => "workspace mal formado".into(),
            (Self::Link, En) => "malformed link".into(),
            (Self::Link, Es) => "enlace mal formado".into(),
        }
    }
}

impl std::fmt::Display for Body {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&orquesta_core::Message::message(
            self,
            orquesta_core::Locale::En,
        ))
    }
}

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "http.actions")]
pub enum Error {
    #[error("malformed request: {source}")]
    #[es("solicitud mal formada: {source}")]
    #[kind(Invalid)]
    MalformedRequest {
        #[source]
        source: serde_json::Error,
    },

    #[error("unknown action `{action}`: the UI does not run arbitrary commands")]
    #[es("acción desconocida `{action}`: la UI no ejecuta comandos arbitrarios")]
    #[kind(Invalid)]
    UnknownAction { action: String },

    #[error("{body}: {source}")]
    #[es("{body}: {source}")]
    #[kind(Invalid)]
    MalformedBody {
        body: Body,
        #[source]
        source: serde_json::Error,
    },

    #[error("malformed preparation: {source}")]
    #[es("preparación mal formada: {source}")]
    #[kind(Invalid)]
    MalformedPreparation {
        #[source]
        source: serde_json::Error,
    },

    #[error("missing job id")]
    #[es("falta el id de la tarea")]
    #[kind(Invalid)]
    MissingJobId,

    #[error("missing job")]
    #[es("falta la tarea")]
    #[kind(Invalid)]
    MissingJob,

    #[error("missing task")]
    #[es("falta la tarea")]
    #[kind(Invalid)]
    MissingTask,

    #[error("missing question `Q-n`")]
    #[es("falta la pregunta `Q-n`")]
    #[kind(Invalid)]
    MissingQuestion,

    #[error("missing output: `answer`, `assumption`, `delegate`, `research` or `block`")]
    #[es("falta la salida: `answer`, `assumption`, `delegate`, `research` o `block`")]
    #[kind(Invalid)]
    MissingOutput,

    #[error(
        "unknown output `{output}`: use `answer`, `assumption`, `delegate`, `research` or `block`"
    )]
    #[es(
        "salida desconocida `{output}`: usa `answer`, `assumption`, `delegate`, `research` o `block`"
    )]
    #[kind(Invalid)]
    UnknownOutput { output: String },

    #[error("the id `{id}`: use letters, numbers, `-`, `_` and `.`")]
    #[es("el id `{id}`: usa letras, números, `-`, `_` y `.`")]
    #[kind(Invalid)]
    InvalidId { id: String },

    #[error("missing source job")]
    #[es("falta de qué tarea parte")]
    #[kind(Invalid)]
    MissingPartOf,

    #[error("missing service to recreate")]
    #[es("falta el servicio a recrear")]
    #[kind(Invalid)]
    MissingService,

    #[error("the project needs a name")]
    #[es("el proyecto necesita un nombre")]
    #[kind(Invalid)]
    ProjectNeedsName,

    #[error("the worktree needs a branch")]
    #[es("el worktree necesita una rama")]
    #[kind(Invalid)]
    WorktreeNeedsBranch,

    #[error("missing the link")]
    #[es("falta el enlace")]
    #[kind(Invalid)]
    MissingLink,

    #[error("missing models per step")]
    #[es("faltan los modelos por paso")]
    #[kind(Invalid)]
    MissingModels,

    #[error("no {harness} login in progress: reconnect it")]
    #[es("no hay un login de {harness} en curso: conectalo de nuevo")]
    #[kind(NotFound)]
    NoLoginInProgress { harness: String },

    #[error("missing API key")]
    #[es("falta la API key")]
    #[kind(Invalid)]
    MissingKey,

    #[error("missing the map")]
    #[es("falta el mapa")]
    #[kind(Invalid)]
    MissingMap,

    #[error("missing dependencies per step")]
    #[es("faltan las dependencias por paso")]
    #[kind(Invalid)]
    MissingDependencies,

    #[error("missing plan id")]
    #[es("falta el id del plan")]
    #[kind(Invalid)]
    MissingPlanId,

    #[error("missing plan combination")]
    #[es("falta la combinación del plan")]
    #[kind(Invalid)]
    MissingCombination,

    #[error("the model policy was not saved: {message}")]
    #[es("no se guardó la política de modelos: {message}")]
    #[kind(Invalid)]
    PolicyRejected { message: String },

    #[error("missing control action")]
    #[es("falta la acción de control")]
    #[kind(Invalid)]
    MissingControlAction,

    #[error(
        "{jobs} left uncommitted changes in this folder that nobody approved yet: another writer would mix its changes with theirs. Confirm to launch it anyway (CLI: `--confirm-shared-tree`)"
    )]
    #[es(
        "{jobs} dejó cambios sin commitear en esta carpeta que nadie aprobó todavía: otro escritor mezclaría sus cambios con los suyos. Confirma para lanzarlo igual (CLI: `--confirm-shared-tree`)"
    )]
    #[kind(Conflict)]
    SharedTree { jobs: String },

    #[error("missing artifact path")]
    #[es("falta la ruta del artefacto")]
    #[kind(Invalid)]
    MissingArtifactPath,

    #[error("missing file to show the diff of")]
    #[es("falta el archivo del que mostrar el diff")]
    #[kind(Invalid)]
    MissingDiffFile,
}
