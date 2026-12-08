use crate::error::{Error, R};
use orquesta_engine::job;
use orquesta_presentation::view::trace;
use std::path::Path;

/// The walk-through of a subagent, for the detail of an intervention. It is read only when someone
/// opens an intervention; the job detail does not load the full 96 logs.
pub(crate) fn trace_json(root: &Path, id: &str, name: &str) -> R<serde_json::Value> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(crate::error::views::Error::InvalidSubagent.into());
    }
    let id = job::verify_id(id).map_err(Error::from)?;
    job::queries::load(root, &id).map_err(Error::from)?;
    let detail = trace::trace_of(root, &id, name).ok_or_else(|| {
        crate::error::views::Error::SubagentNotFound {
            name: name.to_string(),
        }
    })?;
    // The HTTP edge keeps the alphabetical key order that the usual `Value` emitted.
    serde_json::to_value(&detail)
        .map_err(|source| crate::error::views::Error::TraceNotSerializable { source }.into())
}
