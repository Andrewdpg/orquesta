//! The errors of this HTTP module.

/// The result of this module's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "http.auth")]
pub enum Error {
    #[error("not found")]
    #[es("no está")]
    #[kind(NotFound)]
    NotFound,

    #[error("method not allowed; try {methods}")]
    #[es("método no permitido; prueba con {methods}")]
    #[kind(MethodNotAllowed)]
    MethodNotAllowed { methods: String },

    #[error("host not allowed")]
    #[es("host no permitido")]
    #[kind(Forbidden)]
    HostNotAllowed,

    #[error("the UI is read-only; it does not edit the workspace")]
    #[es("la UI está en solo lectura; no edita el workspace")]
    #[kind(Forbidden)]
    ReadOnly,

    #[error("origin not allowed")]
    #[es("origen no permitido")]
    #[kind(Forbidden)]
    OriginNotAllowed,

    #[error("the action token is missing; reload the page")]
    #[es("falta el token de acción; recarga la página")]
    #[kind(Forbidden)]
    MissingToken,

    #[error("authentication is missing or the token is invalid")]
    #[es("falta autenticación o el token es inválido")]
    #[kind(Unauthenticated)]
    Unauthenticated,

    /// The installation token: its I/O lives in `orquesta-env`, with the same texts.
    #[error(transparent)]
    #[kind(wrap)]
    Token(#[from] orquesta_env::token::Error),
}
