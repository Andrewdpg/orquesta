//! The errors of this HTTP module.

use std::path::PathBuf;

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "http.server")]
pub enum Error {
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Internal)]
    PathNotResolved {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot listen on 127.0.0.1:{port}: {source}")]
    #[es("no puedo escuchar en 127.0.0.1:{port}: {source}")]
    #[kind(Internal)]
    Listen {
        port: u16,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot listen on socket `{}`: {source}", path.display())]
    #[es("no puedo escuchar en el socket `{}`: {source}", path.display())]
    #[kind(Internal)]
    ListenSocket {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("unknown harness `{harness}`: claude, opencode or agy")]
    #[es("arnés desconocido `{harness}`: claude, opencode o agy")]
    #[kind(Invalid)]
    UnknownHarness { harness: String },

    #[error("cannot open `{path}`: {source}")]
    #[es("no puedo abrir `{path}`: {source}")]
    #[kind(Invalid)]
    DirNotOpened {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("`{path}` is not a folder")]
    #[es("`{path}` no es una carpeta")]
    #[kind(Invalid)]
    NotADir { path: String },

    #[error("cannot read `{path}`: {source}")]
    #[es("no puedo leer `{path}`: {source}")]
    #[kind(Internal)]
    DirNotRead {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("path `{path}` is outside the allowed roots")]
    #[es("ruta `{path}` fuera de las raíces permitidas")]
    #[kind(Forbidden)]
    PathOutsideRoots { path: String },

    #[error("the server at {url} does not respond on its socket: {source}")]
    #[es("el servidor de {url} no responde por su socket: {source}")]
    #[kind(Internal)]
    OwnerNotResponding {
        url: String,
        #[source]
        source: std::io::Error,
    },

    #[error("the server at {url} did not open the workspace: {message}")]
    #[es("el servidor de {url} no abrió el workspace: {message}")]
    #[kind(Conflict)]
    OwnerRejects { url: String, message: String },

    #[error("`{path}` is not a workspace: it has no `workspace.yaml`")]
    #[es("`{path}` no es un workspace: no tiene `workspace.yaml`")]
    #[kind(Invalid)]
    NotAWorkspace { path: String },

    #[error("workspace `{workspace}` is not open in this installation")]
    #[es("el workspace `{workspace}` no está abierto en esta instalación")]
    #[kind(NotFound)]
    WorkspaceNotOpen { workspace: String },

    #[error("too many connections: try again in a moment")]
    #[es("demasiadas conexiones: intenta de nuevo en un momento")]
    #[kind(Environment)]
    TooManyConnections,

    #[error("the remote server requires token authentication and has no token configured")]
    #[es("el servidor remoto exige autenticación por token y no tiene un token configurado")]
    #[kind(Invalid)]
    TokenRequired,
}
