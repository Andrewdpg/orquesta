#![cfg_attr(
    test,
    expect(
        clippy::too_many_lines,
        reason = "the 80-line limit is for production; a scenario test is read from top to bottom"
    )
)]
pub use error::{Error, R, combination::CombinationError};

pub mod baselines;
pub mod check;
pub mod combination;
pub mod dag;
pub mod decisions;
pub mod divergence;
pub mod error;
pub mod findings;
pub mod floor;
pub mod growth;
pub mod harness;
pub mod ids;
pub mod job;
pub mod links;
pub mod log_name;
pub mod models;
pub mod needs;
pub mod progress;
pub mod research;
pub mod roles;
pub mod rounds;
pub mod run;
pub mod scope;
pub mod structure;
pub mod template;
pub mod templates;
pub mod verb;
pub mod verdict;

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<orquesta_core::Kind>)> {
    [
        Error::CODES,
        CombinationError::CODES,
        dag::Error::CODES,
        template::TemplateError::CODES,
        template::ShapeProblem::CODES,
    ]
    .concat()
}
