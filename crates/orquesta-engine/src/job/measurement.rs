//! The run's cost meter (review 11, step 11, see `orquesta_env::meter`): the harness talks to the
//! provider through the host, and what is measured stays in the job's folder, which the agent can
//! only read. The cost that counts is the larger of what was measured and what the log says: a false
//! `result` can only lower the one from the log.

use super::types::Halt;
use orquesta_core::paths::OpenJob;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::container::Mounts;
use orquesta_env::meter::{Meter, Provider};
use std::path::PathBuf;

pub(super) struct Measurement {
    meter: Meter,
    path: PathBuf,
}

/// Which provider is measured: Claude talks to Anthropic; OpenCode, to OpenRouter if the model is an
/// OpenRouter one. agy and `opencode-go` are not measured: the cost from the log is kept.
fn provider(harness: Harness, model: &str) -> Option<Provider> {
    match harness {
        Harness::Claude => Some(Provider::Anthropic),
        Harness::Opencode if model.starts_with("openrouter/") => Some(Provider::OpenRouter),
        _ => None,
    }
}

/// Starts the run's meter with what is left of the job's cap and hands it to the harness.
pub(super) fn for_step(
    t: &OpenJob,
    name: &str,
    harness: Harness,
    model: &str,
    m: &mut Mounts,
) -> Result<Option<Measurement>, Halt> {
    let Some(p) = provider(harness, model) else {
        return Ok(None);
    };
    let cap = super::logs::remaining(t.root(), t.id()).map_err(Halt::failure)?;
    let meter = Meter::start(p, cap).map_err(Halt::failure)?;
    m.meter = Some(meter.endpoint());
    Ok(Some(Measurement {
        meter,
        path: t.measured(name),
    }))
}

/// Records what was measured and, if the cap was reached, the run ends at the cap's halt, as if it
/// had seen it before launching.
pub(super) fn close(
    med: Option<&Measurement>,
    t: &OpenJob,
    name: &str,
    r: Result<Run, Halt>,
) -> Result<Run, Halt> {
    let Some(med) = med else {
        return r;
    };
    let account = med.meter.account();
    if account.requests > 0 {
        let text = serde_json::to_string(&crate::store::Measured { usd: account.usd })
            .map_err(|source| Halt::failure(crate::Error::JsonSource { source }))?;
        if let Some(dir) = med.path.parent() {
            orquesta_core::io(std::fs::create_dir_all(dir), dir).map_err(Halt::failure)?;
        }
        orquesta_core::file::write_atomic(&med.path, &text).map_err(Halt::failure)?;
    }
    if account.truncated {
        super::logs::require_cap(t.root(), t.id(), name)?;
    }
    r.map(|mut c| {
        c.cost_usd = c.cost_usd.max(account.usd);
        c
    })
}
