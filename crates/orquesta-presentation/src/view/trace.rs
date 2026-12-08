//! The trace of a subagent for the UI: text and tools, in order. It is not the `.jsonl`.
//! It reads the log through `orquesta_engine::job::queries`; it does not touch the disk.

use orquesta_engine::JobId;
use std::path::Path;

use orquesta_domain::run::TraceEvent as Event;
use orquesta_engine::job;
use orquesta_engine::job::queries;
use orquesta_engine::job::queries::trace;

use super::{Trace, TraceEvent};

/// The trace of an intervention is for reading, not for archiving: the first actions are enough,
/// and it says how many were left out.
pub const MAX_TRACE: usize = 200;

/// The trace of a subagent. `None` if its log does not exist or cannot be read.
pub fn trace_of(root: &Path, id: &JobId, name: &str) -> Option<Trace> {
    let text = queries::log(root, id, name)?;
    let harness = job::queries::log_harness(&text);
    let t = trace(harness, &text, root, MAX_TRACE);
    let events: Vec<TraceEvent> = t.events.iter().map(trace_event).collect();
    let total = t.total;
    Some(Trace {
        name: name.to_string(),
        truncated: total > events.len(),
        events,
        total,
    })
}

pub fn trace_event(event: &Event) -> TraceEvent {
    match event {
        Event::Text { text } => TraceEvent::Text { text: text.clone() },
        Event::Tool {
            tool,
            summary,
            state,
            error,
        } => TraceEvent::Tool {
            tool: tool.clone(),
            summary: summary.clone(),
            state: state.clone(),
            error: *error,
        },
    }
}
