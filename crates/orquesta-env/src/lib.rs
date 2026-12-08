#![cfg_attr(
    test,
    expect(
        clippy::too_many_lines,
        clippy::disallowed_methods,
        reason = "the 80-line limit is for production code; a scenario test reads top to bottom; tests build the disk by hand"
    )
)]
pub use environment::Environment;
pub use error::{Error, R};
pub use origin::{Launcher, Origin};

pub mod browser;
pub mod catalog;
pub mod check;
pub mod combination;
pub mod config;
pub mod connection;
pub mod container;
pub mod context;
pub mod credentials;
pub mod docker;
pub mod editor;
pub mod environment;
pub mod error;
pub mod git;
pub mod harness;
pub mod home;
pub mod init;
pub mod links;
pub mod meter;
pub mod models;
pub mod origin;
pub mod project;
pub mod roles;
pub mod services;
pub mod structure;
pub mod templates;
pub mod token;
pub mod trust;

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<orquesta_core::Kind>)> {
    [
        error::Error::CODES,
        check::Failure::CODES,
        token::Error::CODES,
        git::integration::Rejection::CODES,
        git::new_worktree::Error::CODES,
    ]
    .concat()
}
