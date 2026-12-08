//! A halted origin stops its followers from being approved: a gate asked a person to look at its
//! evidence, and what follows would build on a result nobody has accepted.

use crate::R;
use crate::job;
use orquesta_core::{Discard, Discardable, JobId};
use orquesta_domain::job::Stage;
use orquesta_domain::links::Origin;

/// The origins that are halted now. One that cannot be read does not count: it never stopped work
/// before (see `origins`) and `UnreadableOrigin` already reports it where it matters.
pub fn halted_origins(origins: &[Origin]) -> Vec<String> {
    origins
        .iter()
        .filter(|o| {
            job::verify_id(&o.job)
                .discard(Discard::NotTheShape)
                .and_then(|id| job::load(&super::root_of(o), &id).discard(Discard::Accessory))
                .is_some_and(|t| t.stage() == Stage::Halted)
        })
        .map(|o| o.job.clone())
        .collect()
}

/// Fails, naming them, if any origin is halted. The check lives where a person approves, not in
/// every approval: editing or continuing a job already approved is not blocked by this.
pub fn require_origins_not_halted(origins: &[Origin], id: &JobId) -> R<()> {
    let halted = halted_origins(origins);
    if halted.is_empty() {
        return Ok(());
    }
    Err(super::error::Error::HaltedOrigin {
        id: id.to_string(),
        origins: halted.join(", "),
    }
    .into())
}
