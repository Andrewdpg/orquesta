//! Editing the research map: the person removes, merges, adds or reassigns areas in the page, and what
//! is saved is the same `map.yaml` the agent wrote, checked by the rules the approval applies. It is not
//! a free text editor.
//!
//! The map can be changed while it waits for approval and after it, for as long as no operation holds
//! the job: pause a running research, change the agent of the areas that have not run, resume. An
//! approved map stays approved; the change is noted in the approvals' registry.

use super::approval::waiting_step;
use super::lock::{in_progress, take_in_progress};
use super::persistence::with_section;
use super::read::{load, require_approved};
use super::registry::{changed_lines, register};
use crate::R;
use crate::job::Operation;
use orquesta_core::paths::{OUTPUT, Project};
use orquesta_core::{Discard, Discardable, JobId};
use orquesta_domain::combination::StepKind;
use orquesta_domain::job::Stage;
use orquesta_domain::research::{Map, read_map};
use orquesta_env::origin::Origin;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Whether the map of a job can be changed now, and in which way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MapEditing {
    /// No map, or one that cannot change in this stage (the job is closed, finished or not approved yet).
    No,
    /// The job waits for the approval of the map.
    BeforeApproval,
    /// The map is approved and nothing is running: it can still change.
    AfterApproval,
    /// An operation holds the job; pausing it frees the map.
    Running,
}

/// The file of the map that counts now, and whether it was already approved.
pub struct MapTarget {
    pub step: String,
    /// The step that researches this map, whose finished areas an edit must not undo.
    pub researcher: Option<String>,
    pub path: PathBuf,
    pub after_approval: bool,
}

/// The step of `c` that researches the map of `step`.
fn researcher_of(c: &orquesta_domain::combination::Combination, step: &str) -> Option<String> {
    c.steps().iter().find_map(|s| match &s.kind {
        StepKind::Researches { map, .. } if map == step => Some(s.name.clone()),
        _ => None,
    })
}

/// The map a person can edit now: the one that waits at its gate, else the approved copy of the map step
/// while the job is ready, halted, paused or waiting at another gate.
pub fn target(root: &Path, id: &JobId) -> Option<MapTarget> {
    let t = load(root, id).discard(Discard::View)?;
    let paths = Project::new(root).job(id);
    let c = require_approved(root, &paths).discard(Discard::View)?;
    if t.stage() == Stage::Wait
        && let Some(step) = waiting_step(root, id).discard(Discard::View)
        && let Some(file) = step.map_file()
    {
        return Some(MapTarget {
            path: paths.output(&step.name).join(file),
            researcher: researcher_of(&c, &step.name),
            step: step.name.clone(),
            after_approval: false,
        });
    }
    if !matches!(
        t.stage(),
        Stage::Ready | Stage::Halted | Stage::Paused | Stage::Wait
    ) {
        return None;
    }
    c.steps().iter().find_map(|s| {
        let path = paths.step_approved(&s.name).join(s.map_file()?);
        path.is_file().then(|| MapTarget {
            researcher: researcher_of(&c, &s.name),
            step: s.name.clone(),
            path,
            after_approval: true,
        })
    })
}

/// A fingerprint of the map text. The page sends back the one it read, so an edit made on an older
/// copy (another tab, the agent) is refused instead of silently undoing the newer one.
fn digest(text: &str) -> String {
    format!("{:016x}", orquesta_core::fnv_bytes(text.as_bytes()))
}

/// The fingerprint of the map that counts now, if there is one to edit.
pub fn map_digest(root: &Path, id: &JobId) -> Option<String> {
    let target = target(root, id)?;
    let text = orquesta_core::file::read_text(&target.path)
        .for_view()
        .unwrap_or_default();
    Some(digest(&text))
}

/// What the page offers for the map of the job.
pub fn editing(root: &Path, id: &JobId) -> MapEditing {
    match target(root, id) {
        None => MapEditing::No,
        Some(_) if in_progress(root, id).is_some() => MapEditing::Running,
        Some(t) if t.after_approval => MapEditing::AfterApproval,
        Some(_) => MapEditing::BeforeApproval,
    }
}

/// How an edit ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edited {
    Saved,
    /// Nothing was written: an approved map gives these areas a model the policy asks to confirm, and the
    /// person did not confirm it. Before approval the confirmation is asked when approving.
    NeedsConfirmation(Vec<String>),
}

/// What a person sends to change the map.
pub struct MapEdit<'a> {
    pub map: &'a Map,
    /// The person confirmed the models of an approved map that the policy marks.
    pub confirm: bool,
    /// The fingerprint ([`map_digest`]) of the map the person was looking at.
    pub expected: &'a str,
}

/// The areas already researched that `after` removes or hands to another agent. Their questions may
/// change (that researches them again); the rest would leave findings and a decision with no owner.
fn undone(done: &[String], before: &Map, after: &Map) -> Vec<String> {
    let agent_of = |m: &Map, n: &str| {
        m.areas
            .iter()
            .find(|a| a.name == n)
            .map(|a| a.agent.clone())
    };
    done.iter()
        .filter(|n| agent_of(before, n).is_some() && agent_of(before, n) != agent_of(after, n))
        .cloned()
        .collect()
}

/// Replaces the map with `edit.map`, once it passes the rules of `read_map`.
pub fn edit_map(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    edit: MapEdit<'_>,
    origin: &Origin,
) -> R<Edited> {
    let MapEdit {
        map,
        confirm,
        expected,
    } = edit;
    // Read before the lock only to keep the error of a job that does not exist.
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Edit, origin)?;
    with_section(owner, root, id, |s| {
        let target = target(root, id).ok_or_else(|| {
            crate::job::approval::error::Error::NoEditableMap { id: id.to_string() }
        })?;
        let text = serde_saphyr::to_string(map).map_err(|source| {
            crate::job::plan::error::Error::CombinationNotSerialized {
                id: id.to_string(),
                source: Box::new(source),
            }
        })?;
        // What is written is what reads back: the same rules the agent's map passes.
        read_map(&text)?;
        let before = orquesta_core::file::read_text(&target.path)
            .if_exists()?
            .unwrap_or_default();
        if digest(&before) != expected {
            return Err(
                crate::job::approval::error::Error::MapChanged { id: id.to_string() }.into(),
            );
        }
        if target.after_approval {
            let old = read_map(&before).discard(Discard::SafeSide);
            if let (Some(old), Some(researcher)) = (&old, &target.researcher) {
                let done: Vec<String> =
                    crate::store::progress_of(&Project::new(root).job(id).dir())
                        .elements
                        .get(researcher)
                        .map(|e| e.keys().cloned().collect())
                        .unwrap_or_default();
                let changed = undone(&done, old, map);
                if !changed.is_empty() {
                    return Err(crate::job::approval::error::Error::ResearchedAreaChanged {
                        id: id.to_string(),
                        areas: changed.join(", "),
                    }
                    .into());
                }
            }
            // Only the agents that this edit sets are asked about again, not those confirmed before.
            let marked: Vec<String> = marked_areas(root, map)
                .into_iter()
                .filter(|n| {
                    let agent = |m: &Map| {
                        m.areas
                            .iter()
                            .find(|a| &a.name == n)
                            .map(|a| a.agent.clone())
                    };
                    old.as_ref().is_none_or(|o| agent(o) != agent(map))
                })
                .collect();
            if !confirm && !marked.is_empty() {
                return Ok(Edited::NeedsConfirmation(marked));
            }
        }
        orquesta_core::file::write_atomic(&target.path, &text)?;
        if target.after_approval {
            let confirmed = s.save_job(&s.load_job()?)?;
            register(
                &confirmed,
                &format!("{OUTPUT}{}", target.step),
                "edited_after_approval",
                changed_lines(&before, &text),
                None,
            )?;
        }
        Ok(Edited::Saved)
    })
}

/// The areas whose agent the policy asks the person to confirm.
pub fn marked_areas(root: &Path, map: &Map) -> Vec<String> {
    let policy = orquesta_env::models::read(root);
    map.areas
        .iter()
        .filter(|a| {
            a.agent.as_ref().is_some_and(|g| {
                orquesta_domain::models::model_requires_confirmation(&policy, &g.model)
            })
        })
        .map(|a| a.name.clone())
        .collect()
}
