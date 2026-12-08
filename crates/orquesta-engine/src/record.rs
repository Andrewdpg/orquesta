//! What each step changed, with its content: the host commits the project's state before and after
//! every step in a git repo it keeps in the job's folder (`orquesta_env::git::shadow`), one per repo
//! of the project. The diff of a step, or of the whole job, is read from there: no `git` runs in the
//! project's own repo and nothing the agent wrote can configure it.
//!
//! The record is for showing. If it cannot be kept (no git, a full disk) the step goes on and the page
//! says there is no diff for it; it never decides what runs.

use crate::R;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_env::git::{self, shadow::Shadow};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub use orquesta_env::git::shadow::Count;

/// Two steps of a job can run at once and share the record's index.
// ponytail: one lock for the whole process, so every confirmation of every project is serialized; a
// map of locks per job if confirmations of different jobs ever contend.
static LOCK: Mutex<()> = Mutex::new(());

/// The commits a step is compared between, in one repo of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Points {
    pub before: String,
    pub after: String,
}

/// A step that panicked while holding it leaves nothing half-done that matters: the record is only for showing.
fn hold() -> std::sync::MutexGuard<'static, ()> {
    match LOCK.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn folder(root: &Path, id: &JobId, repo: &str) -> PathBuf {
    let name = if repo == "." {
        "root".to_string()
    } else {
        repo.replace('/', "__")
    };
    Project::new(root).job(id).dir().join("record").join(name)
}

/// The record of `repo`, with the nested repos below it left out (they have their own).
fn open(root: &Path, id: &JobId, repo: &str, all: &[String]) -> R<Shadow> {
    let tree = crate::changes::repo_path(root, repo);
    let excluded: Vec<String> = all
        .iter()
        .filter(|o| o.as_str() != repo)
        .filter_map(|o| {
            if repo == "." {
                Some(o.clone())
            } else {
                o.strip_prefix(&format!("{repo}/")).map(String::from)
            }
        })
        .collect();
    Ok(Shadow::open(&tree, &folder(root, id, repo), &excluded)?)
}

fn before_file(root: &Path, id: &JobId, repo: &str, step: &str) -> PathBuf {
    folder(root, id, repo).join(format!("before-{step}"))
}

/// Notes the state of the project before `step` runs. A step that runs again keeps the first one, as
/// the hash snapshot of the same step does. Best effort: see the module.
pub(crate) fn before(root: &Path, id: &JobId, step: &str) {
    record_before(root, id, step).ignore(Discard::View); // ignored: the record is only for showing
}

fn record_before(root: &Path, id: &JobId, step: &str) -> R<()> {
    let _held = hold();
    let all = git::repos_in(root);
    for repo in &all {
        let marker = before_file(root, id, repo, step);
        if marker.is_file() {
            continue;
        }
        let sha = open(root, id, repo, &all)?.commit(&format!("before {step}"))?;
        orquesta_core::file::write_atomic(&marker, &sha)?;
    }
    Ok(())
}

/// Notes the state after `step` and says, per repo, the two commits it is compared between. Repos
/// that could not be recorded are left out.
pub(crate) fn after(root: &Path, id: &JobId, step: &str) -> BTreeMap<String, Points> {
    let _held = hold();
    let all = git::repos_in(root);
    let mut out = BTreeMap::new();
    for repo in &all {
        let Some(Some(before)) = orquesta_core::file::read_text(before_file(root, id, repo, step))
            .if_exists()
            .discard(Discard::View)
        else {
            continue;
        };
        let after = open(root, id, repo, &all)
            .and_then(|s| Ok(s.commit(&format!("after {step}"))?))
            .discard(Discard::View);
        if let Some(after) = after {
            out.insert(
                repo.clone(),
                Points {
                    before: before.trim().to_string(),
                    after,
                },
            );
        }
    }
    out
}

/// Lines gained and lost per file of `repo` between two of its commits; empty if the record cannot be read.
pub fn counts(root: &Path, id: &JobId, repo: &str, p: &Points) -> Vec<Count> {
    let all = git::repos_in(root);
    open(root, id, repo, &all)
        .and_then(|s| Ok(s.counts(&p.before, &p.after)?))
        .discard(Discard::View)
        .unwrap_or_default()
}

/// What one file's diff says: the unified text and whether it was cut.
pub struct FileDiff {
    pub diff: String,
    pub truncated: bool,
}

/// The diff of `file` of `repo` between two commits of its record.
pub fn file_diff(root: &Path, id: &JobId, repo: &str, p: &Points, file: &str) -> R<FileDiff> {
    let all = git::repos_in(root);
    let (diff, truncated) = open(root, id, repo, &all)?.file_diff(&p.before, &p.after, file)?;
    Ok(FileDiff { diff, truncated })
}
