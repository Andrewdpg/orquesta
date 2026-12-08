//! The owning process of an installation (review 11, F3): who is the only server
//! ([`owner::Owner`]) and the registry of the operations that run in it ([`operation::Registry`]).
//! It knows nothing about HTTP: the transport belongs to `orquesta-http`.
pub mod operation;
pub mod owner;

/// The result of the server's operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "owner")]
pub enum Error {
    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Engine(Box<orquesta_engine::Error>),
    #[error(transparent)]
    #[kind(wrap)]
    Owner(#[from] owner::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Operation(#[from] operation::Error),
}

impl From<orquesta_engine::Error> for Error {
    fn from(e: orquesta_engine::Error) -> Self {
        Error::Engine(Box::new(e))
    }
}

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<orquesta_core::Kind>)> {
    [
        Error::CODES,
        owner::error::Error::CODES,
        operation::Error::CODES,
    ]
    .concat()
}
