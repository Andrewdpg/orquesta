//! The actions on the project's baselines: check them, and accept (or take back) the red of one check.

use super::conversion::{Execution, annotate};
use super::types::{AcceptBaseRequest, CheckRequest};
use super::validation::required_job_id;

use crate::error::R;
use orquesta_core::{Locale, Text};
use orquesta_domain::baselines::Outcome;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;

pub(super) fn prepare_accept_base(r: &AcceptBaseRequest) -> R<Execution> {
    let revoke = r.revoke;
    let case = cases::AcceptBase {
        job: required_job_id(&r.job)?,
        check: r.check.clone(),
        note: r.note.clone(),
        revoke,
    };
    let (job, check) = (case.job.clone(), case.check.clone());
    Ok(Box::new(move |environment, registry, _origins| {
        let r = case.execute(environment).map_err(Halt::failure)?;
        annotate(environment, registry, |d| d.baselines = Some(r.clone()));
        let message = if revoke {
            Text::new(
                format!("`{job}`: `{check}` is judged again"),
                format!("`{job}`: `{check}` se vuelve a juzgar"),
            )
        } else {
            Text::new(
                format!("`{job}`: red `{check}` accepted, it is not judged"),
                format!("`{job}`: el rojo de `{check}` queda aceptado, no se juzga"),
            )
        };
        Ok((message, Some(job.clone())))
    }))
}

pub(super) fn prepare_check(r: &CheckRequest) -> R<Execution> {
    let CheckRequest { job, .. } = r;
    let case = cases::CheckBaselines {
        job: required_job_id(job)?,
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, registry, _origins| {
        let r = case.execute(environment).map_err(Halt::failure)?;
        annotate(environment, registry, |d| d.baselines = Some(r.clone()));
        let message = match r {
            Outcome::Pass => Text::new("baselines: pass", "baselines: pasan"),
            Outcome::NotMet { reason, .. } => Text::new(
                format!("baselines: not met: {}", reason.get(Locale::En)),
                format!("baselines: no cumplen: {}", reason.get(Locale::Es)),
            ),
            Outcome::CouldNot { reason, .. } => Text::new(
                format!("baselines: could not run: {}", reason.get(Locale::En)),
                format!(
                    "baselines: no se pudieron correr: {}",
                    reason.get(Locale::Es)
                ),
            ),
        };
        Ok((message, Some(job.clone())))
    }))
}
