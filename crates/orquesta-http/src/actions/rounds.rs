//! The action that gives a job more reviews once it ran out of the ones it is allowed.

use super::conversion::Execution;
use super::types::RoundsRequest;
use super::validation::required_job_id;

use crate::error::R;
use orquesta_core::Text;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;

pub(super) fn prepare(r: &RoundsRequest) -> R<Execution> {
    let case = cases::Rounds {
        job: required_job_id(&r.job)?,
        extra: r.extra,
        note: r.note.clone(),
    };
    let (job, extra) = (case.job.clone(), case.extra);
    Ok(Box::new(move |environment, _registry, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        let message = Text::new(
            format!("`{job}`: {extra} more reviews granted"),
            format!("`{job}`: {extra} revisiones más concedidas"),
        );
        Ok((message, Some(job.clone())))
    }))
}
