//! The errors of `owner`: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "owner.lease")]
pub enum Error {
    #[error("an orquesta server is already running at {url} (pid {pid}): use it or stop it first")]
    #[es("ya hay un servidor de orquesta en {url} (pid {pid}): úsalo o detenlo antes")]
    #[kind(Busy)]
    AlreadyRunning { pid: u32, url: String },

    #[error("an orquesta server is already running, but it has not said where it listens yet")]
    #[es("ya hay un servidor de orquesta corriendo, que todavía no dijo dónde escucha")]
    #[kind(Busy)]
    AlreadyRunningNoData,

    #[error("there is no orquesta data folder: set ORQUESTA_HOME, XDG_DATA_HOME or HOME")]
    #[es("no hay carpeta de datos de orquesta: define ORQUESTA_HOME, XDG_DATA_HOME o HOME")]
    #[kind(Invalid)]
    NoHome,

    #[error("could not serialize `server.json`: {source}")]
    #[es("no se pudo serializar `server.json`: {source}")]
    #[kind(Internal)]
    NotSerializable {
        #[source]
        source: serde_json::Error,
    },
}
