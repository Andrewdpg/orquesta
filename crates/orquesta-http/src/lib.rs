#![cfg_attr(
    test,
    expect(
        clippy::too_many_lines,
        clippy::disallowed_methods,
        reason = "the 80-line limit is for production code; a scenario test reads top to bottom; tests build the disk by hand"
    )
)]
pub mod actions;
pub mod client;
pub mod dto;
pub mod error;
mod server;
mod session;
pub mod ui;
pub mod ui_workspace;

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<orquesta_core::Kind>)> {
    [
        error::Error::CODES,
        error::actions::Error::CODES,
        error::auth::Error::CODES,
        error::operations::Error::CODES,
        error::server::Error::CODES,
        error::views::Error::CODES,
    ]
    .concat()
}
