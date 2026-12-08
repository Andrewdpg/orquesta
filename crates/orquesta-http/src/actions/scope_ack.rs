//! The scope-ack action: keeps the listed steps of a job as they are under its current scope.
//! The case ignores the steps that are not affected when it runs.

use super::conversion::Execution;
use super::types::ScopeAckRequest;
use super::validation::required_job_id;

use crate::error::R;
use orquesta_core::Text;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;

pub(super) fn prepare_scope_ack(r: &ScopeAckRequest) -> R<Execution> {
    let case = cases::AckScope {
        job: required_job_id(&r.job)?,
        steps: r.steps.clone(),
    };
    let job = case.job.clone();
    let count = case.steps.len();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        let message = Text::new(
            format!("`{job}`: {count} step(s) kept as they are"),
            format!("`{job}`: {count} paso(s) mantenidos tal como están"),
        );
        Ok((message, Some(job.clone())))
    }))
}
