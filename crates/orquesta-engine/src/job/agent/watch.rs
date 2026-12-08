use super::{ChildGuard, RunningAgent, provider_failure};
use crate::job::read::log_step;
use crate::job::types::{Halt, Stoppage};
use orquesta_core::JobId;
use orquesta_core::{Discard, Discardable};
use orquesta_env::harness::progress;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;

/// What the watch has counted for an agent while it runs.
pub(super) struct Growth {
    pub(super) last_growth: Instant,
    tools: usize,
    last_size: u64,
    original: u64,
}

impl Growth {
    /// Starts the count with the size the log already has: what came before does not count as activity.
    pub(super) fn on_start(log: &Path) -> Self {
        let last_growth = Instant::now();
        let last_size = fs::metadata(log)
            .map(|m| m.len())
            .discard(Discard::Accessory)
            .unwrap_or(0);
        Self {
            last_growth,
            tools: 0,
            last_size,
            original: last_size,
        }
    }
}

/// Checks how much the log grew since the last measurement. If it grew, it reads the new part: a
/// provider error or passing the tool cap stops the agent. If the log was truncated, what comes
/// after counts as activity again.
pub(super) fn measure_growth(
    owner: &orquesta_core::Owner,
    cx: &RunningAgent<'_>,
    child: &mut ChildGuard<'_>,
    growth: &mut Growth,
    tool_cap: Option<usize>,
) -> Result<(), Halt> {
    let RunningAgent {
        root,
        id,
        name,
        harness,
        log,
        ..
    } = *cx;
    let size = fs::metadata(log)
        .map(|m| m.len())
        .discard(Discard::Accessory)
        .unwrap_or(growth.last_size);
    if size != growth.last_size {
        growth.last_size = size;
        growth.last_growth = Instant::now();
        if size > growth.original {
            let new = new_lines(log, &mut growth.original, size).unwrap_or_default();
            if let Some(text) = orquesta_env::harness::provider_error(harness, &new) {
                child.cut();
                return Err(provider_failure(name, id, harness, text));
            }
            growth.tools += progress(harness, &new).tools;
            if let Some(cap) = tool_cap.filter(|t| growth.tools > *t) {
                child.cut();
                note_cut(
                    owner,
                    root,
                    id,
                    name,
                    &format!("the run exceeded the limit of {cap} tools and stopped"),
                );
                return Err(Halt::Stopped(Stoppage::ToolCap {
                    id: id.to_string(),
                    step: log_step(name).to_string(),
                    cap,
                }));
            }
        } else {
            // The log was truncated: what comes after counts as activity again.
            growth.original = size;
        }
    }
    Ok(())
}

/// The complete lines the log added since `original`, and advances `original` to the end of the
/// last one. A line that is half written stays for the next read.
pub(super) fn new_lines(path: &Path, original: &mut u64, size: u64) -> Option<String> {
    let mut file = orquesta_core::file::open_if_exists(path)
        .discard(Discard::Accessory)
        .flatten()?;
    file.seek(SeekFrom::Start(*original))
        .discard(Discard::Accessory)?;
    let mut added = Vec::new();
    file.take(size - *original)
        .read_to_end(&mut added)
        .discard(Discard::Accessory)?;
    let end = added.iter().rposition(|b| *b == b'\n')?;
    *original += end as u64 + 1;
    Some(String::from_utf8_lossy(&added[..end]).into_owned())
}

pub(super) fn note_cut(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    name: &str,
    reason: &str,
) {
    let content = crate::job::control::interruption(reason);
    // It does not replace the halt: if it cannot be written, the cut is still reported.
    crate::job::persistence::with_section(owner, root, id, |s| {
        s.with_state(|e| e.interruptions.runs.insert(name.to_string(), content));
        Ok(())
    })
    .ignore(Discard::Accessory); // ignored: it does not replace the halt; the cut is reported anyway
}
