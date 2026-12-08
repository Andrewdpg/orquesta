#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "the tests set up the disk by hand"
    )
)]
pub mod cli;
pub mod client;
pub mod commands;
pub mod error;
pub mod help;
pub mod say;

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<orquesta_core::Kind>)> {
    [error::Error::CODES].concat()
}
