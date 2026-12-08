#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "the tests set up the disk by hand"
    )
)]
pub(crate) use orquesta_store as store;
pub mod ask;
pub mod baselines;
pub mod cases;
pub mod chains;
pub mod changes;
pub mod combination;
pub mod decisions;
pub mod error;
pub mod intents;
pub mod job;
pub mod lease;
pub mod links;
pub mod preparation;
pub mod project_context;
pub mod record;
pub mod templates;
pub mod workspace;

pub use error::{Error, Kind, R};

/// The id of a job, for those who build views over the engine without depending on `orquesta-core`
/// (which touches the disk).
pub use orquesta_core::JobId;

/// Discarding an error with a named reason, for those who build views over the engine without
/// depending on `orquesta-core` (see `orquesta_core::discard`).
pub use orquesta_core::{Discard, Discardable, take};

/// The error codes of this crate with their class, for the error table
/// (`crates/orquesta/tests/errores.rs`).
pub fn error_codes() -> Vec<(&'static str, Option<crate::Kind>)> {
    [
        error::Error::CODES,
        ask::error::Error::CODES,
        baselines::error::Error::CODES,
        cases::error::Error::CODES,
        decisions::error::Error::CODES,
        preparation::error::Error::CODES,
        links::error::Error::CODES,
        workspace::error::Error::CODES,
        &job::error_codes(),
    ]
    .concat()
}
