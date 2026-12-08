//! The HTTP error: request rejections, authentication, router and views.
//!
//! Engine errors arrive with `#[from]`; their classification is the engine's. This crate's errors
//! name which part of the request or the view failed, and `Kind` is the only thing the router and the
//! handlers use to choose the status.

pub mod actions;
pub mod auth;
pub mod operations;
pub mod server;
pub mod views;

/// The result of the HTTP layer.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "http")]
pub enum Error {
    #[error(transparent)]
    #[kind(wrap)]
    Engine(#[from] Box<orquesta_engine::Error>),
    /// From the owner process (`orquesta-owner`): the installation lock and the operations.
    #[error(transparent)]
    #[kind(wrap)]
    Owner(#[from] Box<orquesta_owner::Error>),
    #[error(transparent)]
    #[kind(wrap)]
    Domain(#[from] orquesta_domain::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Environment(#[from] orquesta_env::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Auth(#[from] auth::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Actions(#[from] actions::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Operations(#[from] operations::Error),
    /// From the HTTP transport: listening, the socket, the folders and the workspaces requested.
    #[error(transparent)]
    #[kind(wrap)]
    Server(#[from] server::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Views(#[from] views::Error),
}

impl From<orquesta_engine::Error> for Error {
    fn from(e: orquesta_engine::Error) -> Self {
        Error::Engine(Box::new(e))
    }
}

impl From<orquesta_owner::Error> for Error {
    fn from(e: orquesta_owner::Error) -> Self {
        Error::Owner(Box::new(e))
    }
}

impl From<orquesta_owner::operation::Error> for Error {
    fn from(e: orquesta_owner::operation::Error) -> Self {
        Error::Owner(Box::new(e.into()))
    }
}

impl From<orquesta_owner::owner::error::Error> for Error {
    fn from(e: orquesta_owner::owner::error::Error) -> Self {
        Error::Owner(Box::new(e.into()))
    }
}

impl From<orquesta_engine::job::Error> for Error {
    fn from(e: orquesta_engine::job::Error) -> Self {
        Error::Engine(Box::new(orquesta_engine::Error::from(e)))
    }
}

#[cfg(test)]
mod tests;
