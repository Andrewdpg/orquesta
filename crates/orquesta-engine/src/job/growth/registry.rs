//! The host's state about a job's growth: the requests waiting on a person and their history. They
//! live in the job's document (`store::Growth`) and change only inside a transaction: two DAG
//! threads, or the CLI and the server, do not overwrite each other's request (review 11, C2.3).

use super::{History, HistoryOutcome, Pending};
use crate::R;
use crate::job::persistence::{Section, with_section};
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_core::time::now_unix;
use orquesta_core::{Discard, Discardable};

use std::path::Path;

/// The pending requests, from a consistent read of the document.
pub fn read_pending(root: &Path, id: &JobId) -> R<Vec<Pending>> {
    Ok(crate::store::read(&Project::new(root).job(id))?
        .growth
        .pending)
}

/// The pending requests, within the transaction.
pub(in crate::job) fn pending_in(s: &Section) -> Vec<Pending> {
    s.growth(|c| c.pending.clone())
}

pub(in crate::job) fn write_pending_in(s: &Section, requests: &[Pending]) {
    s.growth(|c| c.pending = requests.to_vec());
}

/// A new request that waits on a person, with its entry in the history, in one transaction.
pub(in crate::job) fn save_pending(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    new: &Pending,
    line: &History,
) -> R<()> {
    with_section(owner, root, id, |s| {
        s.growth(|c| {
            c.pending.push(new.clone());
            c.history.push(line.clone());
        });
        Ok(())
    })
}

pub(in crate::job) fn delete_pending_in(s: &Section) {
    s.growth(|c| c.pending.clear());
}

pub(in crate::job) fn delete_pending(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
) -> R<()> {
    with_section(owner, root, id, |s| {
        delete_pending_in(s);
        Ok(())
    })
}

pub(in crate::job) fn record_history(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    line: &History,
) -> R<()> {
    with_section(owner, root, id, |s| {
        s.growth(|c| c.history.push(line.clone()));
        Ok(())
    })
}

/// Like [`resolve_pending_in`], in its own transaction.
pub(in crate::job) fn resolve_pending(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    pending: &Pending,
    outcome: HistoryOutcome,
    reason: Option<orquesta_core::Text>,
) -> R<()> {
    with_section(owner, root, id, |s| {
        resolve_pending_in(s, pending, outcome, reason);
        Ok(())
    })
}

/// A pending item is born as a `pending` entry; when approved or discarded, that same entry is
/// replaced, so that the history still has one per request.
pub(in crate::job) fn resolve_pending_in(
    s: &Section,
    pending: &Pending,
    outcome: HistoryOutcome,
    reason: Option<orquesta_core::Text>,
) {
    let requests = pending.requests();
    let line = History {
        asked: pending.asked.clone(),
        why: pending.why.clone(),
        steps: if outcome == HistoryOutcome::Applied {
            pending.aggregates()
        } else {
            requests.clone()
        },
        outcome,
        reason,
        unix: now_unix(),
    };
    s.growth(|c| {
        let open = c.history.iter().rposition(|h| {
            h.outcome == HistoryOutcome::Pending
                && h.asked == pending.asked
                && h.why == pending.why
                && h.steps == requests
        });
        // Without a `pending` entry but with this same one already written, it is a retry: it is not repeated.
        let already_written = || {
            c.history.iter().any(|h| {
                h.outcome == line.outcome
                    && h.asked == line.asked
                    && h.why == line.why
                    && h.steps == line.steps
            })
        };
        match open {
            Some(i) => c.history[i] = line,
            None if already_written() => {}
            None => c.history.push(line),
        }
    });
}

/// The growth history, for display. An unreadable state is shown as having no history.
pub fn history(root: &Path, id: &JobId) -> Vec<History> {
    crate::store::read(&Project::new(root).job(id))
        .discard(Discard::View)
        .map(|e| e.growth.history)
        .unwrap_or_default()
}
