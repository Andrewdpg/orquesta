//! The adopt-scope action: sets what a job covers and closes the listed questions as out of scope.
//! The case validates the paths and the questions when it runs.

use super::conversion::Execution;
use super::types::AdoptScopeRequest;
use super::validation::required_job_id;

use crate::error::R;
use orquesta_core::Text;
use orquesta_engine::cases;
use orquesta_engine::job::Halt;

pub(super) fn prepare_adopt_scope(r: &AdoptScopeRequest) -> R<Execution> {
    let case = cases::AdoptScope {
        job: required_job_id(&r.job)?,
        inside: r.inside.clone(),
        outside: r.outside.clone(),
        context: r.context.clone(),
        questions: r.questions.clone(),
    };
    let job = case.job.clone();
    let count = case.questions.len();
    Ok(Box::new(move |environment, _server, _origins| {
        case.execute(environment).map_err(Halt::failure)?;
        let message = Text::new(
            format!("`{job}` scope updated; {count} question(s) listed as out of scope"),
            format!(
                "alcance de `{job}` actualizado; {count} pregunta(s) marcadas fuera de alcance"
            ),
        );
        Ok((message, Some(job.clone())))
    }))
}
