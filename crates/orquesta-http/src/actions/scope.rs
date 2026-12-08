//! The scope action: sets what a job covers. The case validates the paths when it runs.

use super::conversion::Execution;
use super::types::ScopeRequest;
use super::validation::required_job_id;

use crate::error::R;
use orquesta_core::Text;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;

pub(super) fn prepare_scope(r: &ScopeRequest) -> R<Execution> {
    let case = cases::SetScope {
        job: required_job_id(&r.job)?,
        inside: r.inside.clone(),
        outside: r.outside.clone(),
        context: r.context.clone(),
    };
    let job = case.job.clone();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        let message = Text::new(
            format!("`{job}` scope updated"),
            format!("alcance de `{job}` actualizado"),
        );
        Ok((message, Some(job.clone())))
    }))
}
