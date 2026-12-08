//! The round limit (phase F): a job finishes a few reviews and then waits for a person.
//!
//! The incident of 2026-11-25 was not an engine loop: an operator launched `fix`, `follow-up` and
//! `catch-up` over and over through the CLI. The stop therefore lives in the commands, not in a message.

use super::lock::take_in_progress;
use super::persistence::with_section;
use super::read::load;
use super::types::{Gate, Halt, RoundsCause};
use crate::R;
use crate::job::Operation;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable, JobId};
use orquesta_domain::combination::DeclaredShape;
use orquesta_domain::rounds::{Observation, RoundRelease, allowed};
use orquesta_env::origin::Origin;
use std::path::Path;

/// The names of the finished reviews, in plan order.
fn finished_reviews(root: &Path, id: &JobId) -> Vec<String> {
    let t = Project::new(root).job(id);
    let Some(text) = crate::store::plan(&t, crate::store::Plan::Draft)
        .discard(Discard::View)
        .flatten()
    else {
        return Vec::new();
    };
    let Some(plan) = crate::combination::read(root, &text).discard(Discard::View) else {
        return Vec::new();
    };
    let done = crate::store::progress_of(&t.dir());
    plan.steps()
        .iter()
        .filter(|s| s.shape == DeclaredShape::Review && done.dag.done(&s.name))
        .map(|s| s.name.clone())
        .collect()
}

/// Why the rounds ran out: every finding of the last review is about files an approved origin wrote
/// (the author of this job cannot apply them), or it is plain work for the author.
fn cause(root: &Path, id: &JobId, last: &str) -> RoundsCause {
    let text = orquesta_core::file::read_text(Project::new(root).job(id).review(last))
        .for_view()
        .unwrap_or_default();
    let Some(findings) = orquesta_domain::findings::parse(&text).discard(Discard::View) else {
        return RoundsCause::Plain;
    };
    for origin in crate::links::from_origins(root, id) {
        let belongs = |f: &String| origin.files.iter().any(|o| o == &root.join(f));
        let mut files: Vec<String> = findings
            .iter()
            .filter(|f| !f.files.is_empty() && f.files.iter().all(belongs))
            .flat_map(|f| f.files.clone())
            .collect();
        files.sort();
        files.dedup();
        if !files.is_empty() {
            return RoundsCause::Blocked {
                origin: origin.job,
                files,
            };
        }
    }
    RoundsCause::Plain
}

/// The gate that says the job finished all the reviews it is allowed, if it did.
fn exhausted(root: &Path, id: &JobId) -> Option<Gate> {
    let reviews = finished_reviews(root, id);
    let (releases, _) = crate::store::rounds_of(&Project::new(root).job(id).dir());
    let limit = allowed(&releases);
    let last = reviews.last().filter(|_| reviews.len() as u32 >= limit)?;
    Some(Gate::Rounds {
        id: id.to_string(),
        done: reviews.len() as u32,
        allowed: limit,
        cause: cause(root, id, last),
    })
}

/// The author steps that ended the last two times without changing a file, if nobody released the
/// job since: another review would repeat the same findings (incident of 2026-11-25: three `catch-up`
/// steps in a row said the environment lacked a tool and changed nothing, and three reviews followed).
fn unchanged(root: &Path, id: &JobId) -> Option<Vec<String>> {
    let t = Project::new(root).job(id);
    let text = crate::store::plan(&t, crate::store::Plan::Draft)
        .discard(Discard::View)
        .flatten()?;
    let plan = crate::combination::read(root, &text).discard(Discard::View)?;
    let writers: Vec<&str> = plan
        .steps()
        .iter()
        .filter(|s| super::read::is_writer(s) && s.shape != DeclaredShape::Review)
        .map(|s| s.name.as_str())
        .collect();
    let runs: Vec<_> = crate::changes::recorded(root, id)
        .into_iter()
        .filter(|(step, _, _)| writers.contains(&step.as_str()))
        .collect();
    let [.., (a, _, 0), (b, last, 0)] = runs.as_slice() else {
        return None;
    };
    let at = std::fs::metadata(t.change(last))
        .and_then(|m| m.modified())
        .discard(Discard::View)?
        .duration_since(std::time::UNIX_EPOCH)
        .discard(Discard::View)?
        .as_secs();
    let (releases, _) = crate::store::rounds_of(&t.dir());
    let released = releases.iter().any(|r| r.unix >= at);
    (!released).then(|| vec![a.clone(), b.clone()])
}

/// The origin every open finding of the last review is about, with those files: this job's author
/// cannot apply any of them, so a `fix` would only repeat. A mixed review is not blocked: the author
/// has something to apply.
fn blocked_by_origin(root: &Path, id: &JobId) -> Option<(String, Vec<String>)> {
    let open = open_findings(root, id);
    if open.is_empty() || open.iter().any(|o| o.files.is_empty()) {
        return None;
    }
    crate::links::from_origins(root, id)
        .into_iter()
        .find_map(|origin| {
            let belongs = |f: &String| origin.files.iter().any(|o| o == &root.join(f));
            open.iter().all(|o| o.files.iter().all(belongs)).then(|| {
                let mut files: Vec<String> = open.iter().flat_map(|o| o.files.clone()).collect();
                files.sort();
                files.dedup();
                (origin.job, files)
            })
        })
}

/// Stops `fix` while the open findings are all about what an approved origin wrote. A new review (or
/// the news an origin brings) is what lifts it, so `review` and `catch-up` are never stopped by this.
pub(super) fn require_not_blocked(root: &Path, id: &JobId) -> Result<(), Halt> {
    match blocked_by_origin(root, id) {
        Some((origin, files)) => Err(Halt::Stopped(super::types::Stoppage::Gate(
            Gate::FindingsOfOrigin {
                id: id.to_string(),
                origin,
                files,
            },
        ))),
        None => Ok(()),
    }
}

/// Stops `fix`, `follow-up` and `review` once the job finished all the reviews it is allowed.
pub(super) fn require_rounds(root: &Path, id: &JobId) -> Result<(), Halt> {
    if let Some(steps) = unchanged(root, id) {
        return Err(Halt::Stopped(super::types::Stoppage::Gate(
            Gate::Unchanged {
                id: id.to_string(),
                steps,
            },
        )));
    }
    match exhausted(root, id) {
        Some(gate) => Err(Halt::Stopped(super::types::Stoppage::Gate(gate))),
        None => Ok(()),
    }
}

/// What a person is told when the job ran out of reviews (both languages), for the pending list.
pub fn exhausted_text(root: &Path, id: &JobId) -> Option<orquesta_core::Text> {
    use orquesta_core::{Locale, Message};
    let gate = unchanged(root, id)
        .map(|steps| Gate::Unchanged {
            id: id.to_string(),
            steps,
        })
        .or_else(|| exhausted(root, id))?;
    Some(orquesta_core::Text::new(
        gate.message(Locale::En),
        gate.message(Locale::Es),
    ))
}

/// Grants `extra` more reviews, with who asked and why.
pub fn release(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    extra: u32,
    note: &str,
    origin: &Origin,
) -> R<()> {
    let _ = load(root, id)?;
    if extra == 0 {
        return Err(super::error::Error::NoExtraRounds { id: id.to_string() }.into());
    }
    let _lock = take_in_progress(owner, root, id, Operation::Rounds, origin)?;
    grant(owner, root, id, extra, note)
}

/// News from an origin is new information, not another turn of the same loop: it grants one review.
pub(super) fn grant_for_news(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    grant(owner, root, id, 1, "news from an origin")
}

fn grant(owner: &orquesta_core::Owner, root: &Path, id: &JobId, extra: u32, note: &str) -> R<()> {
    let record = RoundRelease {
        by: orquesta_env::origin::user().unwrap_or_else(|| "unknown".into()),
        unix: orquesta_core::now_unix(),
        extra,
        note: note.trim().to_string(),
    };
    with_section(owner, root, id, |s| {
        s.with_state(|st| st.round_releases.push(record));
        Ok(())
    })
}

/// The findings of the last review that no fix answered: what stays open if the job is approved now.
pub(super) fn open_findings(root: &Path, id: &JobId) -> Vec<Observation> {
    let t = Project::new(root).job(id);
    let Some(text) = crate::store::plan(&t, crate::store::Plan::Draft)
        .discard(Discard::View)
        .flatten()
    else {
        return Vec::new();
    };
    let Some(plan) = crate::combination::read(root, &text).discard(Discard::View) else {
        return Vec::new();
    };
    let steps = plan.steps();
    let Some(i) = steps.iter().rposition(|s| s.shape == DeclaredShape::Review) else {
        return Vec::new();
    };
    if steps[i + 1..]
        .iter()
        .any(|s| s.shape == DeclaredShape::Answer)
    {
        return Vec::new();
    }
    let review = orquesta_core::file::read_text(t.review(&steps[i].name))
        .for_view()
        .unwrap_or_default();
    orquesta_domain::findings::parse(&review)
        .discard(Discard::View)
        .unwrap_or_default()
        .into_iter()
        .map(|f| Observation {
            number: f.number as u32,
            title: f.title,
            files: f.files,
        })
        .collect()
}

/// The findings the person left open when approving the job, for whoever shows them.
pub fn observations(root: &Path, id: &JobId) -> Vec<Observation> {
    crate::store::rounds_of(&Project::new(root).job(id).dir()).1
}
