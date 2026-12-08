//! The action that gives an approved or closed job back to the person to correct it.

use super::conversion::Execution;
use super::types::ReopenRequest;
use super::validation::required_job_id;

use crate::error::R;
use orquesta_core::Text;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;

pub(super) fn prepare(r: &ReopenRequest) -> R<Execution> {
    let case = cases::Reopen {
        job: required_job_id(&r.job)?,
        reason: r.reason.clone().unwrap_or_default(),
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, _registry, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        Ok((Text::new("reopened", "reabierto"), Some(job.clone())))
    }))
}
