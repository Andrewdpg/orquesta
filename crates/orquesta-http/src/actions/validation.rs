use orquesta_domain::decisions::{Level, Output};
use orquesta_domain::harness::Harness;
use orquesta_engine::JobId;

use crate::error::R;

pub(super) fn question(question: &Option<String>) -> R<String> {
    question
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .ok_or_else(|| crate::error::Error::from(crate::error::actions::Error::MissingQuestion))
}

pub(super) fn request_output(
    output: &Option<String>,
    text: &Option<String>,
    level: &Option<String>,
) -> R<Output> {
    let output = output
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .ok_or(crate::error::actions::Error::MissingOutput)?;
    let text = text.as_deref().map(str::trim).unwrap_or_default();
    Ok(match output {
        // Whether the answer or the assumption carries text is required by the engine when deciding.
        "answer" => Output::Answer(text.into()),
        "assumption" => Output::Assumption(text.into()),
        "delegate" => Output::Delegate,
        "research" => Output::Research,
        "out_of_scope" => Output::OutOfScope,
        "block" => Output::Block {
            level: level.as_deref().map(Level::from_text).transpose()?,
        },
        other => {
            return Err(crate::error::actions::Error::UnknownOutput {
                output: other.to_string(),
            }
            .into());
        }
    })
}

pub(super) fn task(t: &Option<String>) -> R<String> {
    let t = t
        .as_deref()
        .ok_or(crate::error::actions::Error::MissingTask)?;
    // The rule belongs to the case; here it is only brought forward to respond in the request. An
    // `@file` is checked only when it is read, in the case.
    // The length of a task written in the request is bounded by the body cap of each transport
    // (`ui_workspace::server`): over TCP, the UI's; over the socket, the CLI's, which sends long
    // tasks. A project's `@file` is bounded when it is read (`MAX_TASK`).
    if !t.trim_start().starts_with('@') {
        orquesta_engine::cases::validate_task(t)
            .map_err(|e| crate::error::Error::from(orquesta_engine::Error::from(e)))?;
    }
    Ok(t.to_string())
}

pub(super) fn optional_harness(harness: &Option<String>) -> R<Option<Harness>> {
    Ok(harness.as_deref().map(str::parse::<Harness>).transpose()?)
}

/// Translates the single rule for job ids into this edge's error.
pub(crate) fn parse_job_id(id: &str) -> R<JobId> {
    JobId::new(id).map_err(|e| crate::error::actions::Error::InvalidId { id: e.id }.into())
}

pub(super) fn required_job_id(job: &Option<String>) -> R<JobId> {
    let job = job
        .as_deref()
        .ok_or(crate::error::actions::Error::MissingJob)?;
    parse_job_id(job)
}
