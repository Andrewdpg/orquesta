//! Which files each step changed, in which repo, what is still left to commit and the suggested message.
//! The source is the snapshot before and after each step; `git status` only says what is still dirty.

use crate::job;
use crate::record::{self, Points};
use crate::{Error, R};
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_env::git;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "RepoChange"))]
pub struct Repo {
    pub repo: String,
    pub files: Vec<File>,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "FileChange"))]
pub struct File {
    pub file: String,
    pub steps: Vec<String>,
    pub deleted: bool,
    pub pending: bool,
    /// Lines the job added to the file and took from it, over the whole job. `None` for a binary file or
    /// when no diff was kept (a job from before the record, or one whose record could not be read).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<u32>,
    /// The file did not exist before the job (same source as the counts: the job's record).
    #[serde(default)]
    pub new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "MessageChange"))]
pub struct Message {
    pub step: String,
    pub text: String,
    pub by_agent: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    step: String,
    run: String,
    files: Vec<SavedFile>,
    /// Per repo, the two commits of the job's record this run is compared between.
    #[serde(default)]
    points: BTreeMap<String, Points>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedFile {
    repo: String,
    file: String,
    deleted: bool,
}

/// Saves the diff of a run: which files changed or were deleted, and in which repo.
/// `changed` and `deleted_files` already come without the repos that could not be listed.
pub(crate) fn write(
    root: &Path,
    id: &JobId,
    step: &str,
    run: &str,
    changed: &[String],
    deleted_files: &[String],
    points: BTreeMap<String, Points>,
) -> R<()> {
    let repos_in = git::repos_in(root);
    let mut files: Vec<SavedFile> = changed
        .iter()
        .map(|a| SavedFile {
            repo: git::repo_of(&repos_in, a).to_string(),
            file: a.clone(),
            deleted: false,
        })
        .chain(deleted_files.iter().map(|a| SavedFile {
            repo: git::repo_of(&repos_in, a).to_string(),
            file: a.clone(),
            deleted: true,
        }))
        .collect();
    files.sort_by(|a, b| (&a.repo, &a.file).cmp(&(&b.repo, &b.file)));
    let saved_entry = Saved {
        step: step.to_string(),
        run: run.to_string(),
        files,
        points,
    };
    let t = Project::new(root).job(id);
    let d = t.changes();
    orquesta_core::io(fs::create_dir_all(&d), &d)?;
    let path = t.change(run);
    Ok(orquesta_core::file::write_atomic(
        &path,
        &serde_json::to_string(&saved_entry).map_err(|source| Error::Serialization { source })?,
    )?)
}

fn saved(root: &Path, id: &JobId) -> Vec<Saved> {
    let d = Project::new(root).job(id).changes();
    let mut paths: Vec<_> = orquesta_core::file::list(&d)
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|p| orquesta_core::file::read_text(p).for_view())
        .filter_map(|t| serde_json::from_str(&t).discard(Discard::NotTheShape))
        .collect()
}

/// What each recorded run changed, oldest first: its step, the run and how many files it touched.
pub(crate) fn recorded(root: &Path, id: &JobId) -> Vec<(String, String, usize)> {
    saved(root, id)
        .into_iter()
        .map(|s| (s.step, s.run, s.files.len()))
        .collect()
}

/// The commits to compare for `repo`: for a step, from before its first run to after its last; for the
/// whole job (`step` is `None`), from before the first recorded step to after the last. `None` if the
/// record has nothing for it.
pub fn points(root: &Path, id: &JobId, repo: &str, step: Option<&str>) -> Option<Points> {
    let mut found = saved(root, id)
        .into_iter()
        .filter(|s| step.is_none_or(|x| s.step == x))
        .filter_map(|s| s.points.get(repo).cloned());
    let first = found.next()?;
    let after = found
        .next_back()
        .map_or_else(|| first.after.clone(), |p| p.after);
    Some(Points {
        before: first.before,
        after,
    })
}

/// Fills in the lines each file gained and lost over the whole job, from the job's record. Files the
/// record knows nothing about stay without numbers.
pub fn with_counts(root: &Path, id: &JobId, repos: &mut [Repo]) {
    for r in repos {
        let Some(p) = points(root, id, &r.repo, None) else {
            continue;
        };
        let counts = record::counts(root, id, &r.repo, &p);
        for f in &mut r.files {
            if let Some(c) = counts
                .iter()
                .find(|c| c.file == relative_to_repo(&r.repo, &f.file))
            {
                f.added = c.added;
                f.removed = c.removed;
                f.new = c.new;
            }
        }
    }
}

/// The job's state per repo, ready for the CLI and the UI. `.` goes first and then the repos by
/// name; the messages follow the plan's order.
pub fn state(root: &Path, id: &JobId) -> R<Vec<Repo>> {
    let t = job::load(root, id)?;
    let mut files: BTreeMap<(String, String), File> = BTreeMap::new();
    let mut seen = Vec::new();
    for g in saved(root, id) {
        if !seen.contains(&g.step) {
            seen.push(g.step.clone());
        }
        for a in g.files {
            let key = (a.repo.clone(), a.file.clone());
            let x = files.entry(key).or_insert_with(|| File {
                file: a.file,
                steps: Vec::new(),
                deleted: a.deleted,
                pending: false,
                added: None,
                removed: None,
                new: false,
            });
            if !x.steps.contains(&g.step) {
                x.steps.push(g.step.clone());
            }
            x.deleted = a.deleted;
        }
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let order = step_order(root, id, &seen);
    let mut repos_in: BTreeMap<String, Vec<File>> = BTreeMap::new();
    for ((repo, _), a) in files {
        repos_in.entry(repo).or_default().push(a);
    }
    let mut out = Vec::new();
    for (repo, mut list) in repos_in {
        list.sort_by(|a, b| a.file.cmp(&b.file));
        mark_pending(root, &repo, &mut list);
        let steps: Vec<String> = order
            .iter()
            .filter(|p| list.iter().any(|a| a.steps.contains(p)))
            .cloned()
            .collect();
        let title = title(&t.task);
        let mut messages = Vec::new();
        for step in &steps {
            let by_agent = step_messages(root, id, step)
                .and_then(|m| m.get(&repo).cloned())
                .filter(|m| !m.trim().is_empty());
            let (text, by_agent) = match by_agent {
                Some(m) => (m, true),
                None => {
                    let files: Vec<&str> = list
                        .iter()
                        .filter(|a| a.steps.contains(step))
                        .map(|a| a.file.as_str())
                        .collect();
                    (format!("{title}\n\n- {step}: {}", files.join(", ")), false)
                }
            };
            messages.push(Message {
                step: step.clone(),
                text,
                by_agent,
            });
        }
        out.push(Repo {
            repo,
            files: list,
            messages,
        });
    }
    out.sort_by(|a, b| match (a.repo.as_str(), b.repo.as_str()) {
        (".", ".") => std::cmp::Ordering::Equal,
        (".", _) => std::cmp::Ordering::Less,
        (_, ".") => std::cmp::Ordering::Greater,
        (a, b) => a.cmp(b),
    });
    Ok(out)
}

/// Marks as pending item what is not committed in the repo.
fn mark_pending(root: &Path, repo: &str, list: &mut [File]) {
    let dirty = dirty(&repo_path(root, repo));
    for a in list {
        // Without a readable repo it cannot be asserted that the file is committed.
        a.pending = dirty
            .as_ref()
            .is_none_or(|s| s.contains(&relative_to_repo(repo, &a.file)));
    }
}

/// An uncommitted file that another job that is still open changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Foreign {
    pub file: String,
    pub task: String,
    pub approved: bool,
}

/// The uncommitted files that other open jobs changed. What they say is not anyone's yet: a new
/// author that finds them cannot take them as work done.
pub fn foreign(root: &Path, id: &JobId) -> Vec<Foreign> {
    foreign_except(root, Some(id))
}

/// The other open jobs of this folder that hold the tree: they left uncommitted changes that nobody
/// approved yet. A second writer launched now would mix its changes with theirs (A.5). `except` is the
/// job about to run; `None` for one that does not exist yet.
pub fn tree_holders(root: &Path, except: Option<&JobId>) -> Vec<String> {
    let mut out: Vec<String> = foreign_except(root, except)
        .into_iter()
        .filter(|f| !f.approved)
        .map(|f| f.task)
        .collect();
    out.dedup();
    out
}

fn foreign_except(root: &Path, id: Option<&JobId>) -> Vec<Foreign> {
    let mut out = Vec::new();
    // ponytail: a name that is not a valid id is skipped (before, loading it gave an error).
    let mut ids: Vec<JobId> = orquesta_core::file::list(Project::new(root).jobs())
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| JobId::new(n).discard(Discard::NotTheShape))
        })
        .filter(|other| Some(other) != id)
        .collect();
    ids.sort();
    for other in ids {
        let Some(t) = job::load(root, &other).discard(Discard::View) else {
            continue;
        };
        if t.archived || t.stage() == orquesta_domain::job::Stage::Closed {
            continue;
        }
        for repo in state(root, &other)
            .discard(Discard::View)
            .unwrap_or_default()
        {
            for a in repo.files {
                if a.pending && !a.deleted {
                    out.push(Foreign {
                        file: a.file,
                        task: other.to_string(),
                        approved: t.stage() == orquesta_domain::job::Stage::Approved,
                    });
                }
            }
        }
    }
    out
}

fn title(task: &str) -> String {
    task.lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(72)
        .collect()
}

fn step_order(root: &Path, id: &JobId, seen: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(Some(text)) =
        crate::store::plan(&Project::new(root).job(id), crate::store::Plan::Draft)
            .discard(Discard::View)
        && let Some(c) = crate::combination::read(root, &text).discard(Discard::View)
    {
        for step in c.steps() {
            if seen.contains(&step.name) && !out.contains(&step.name) {
                out.push(step.name.clone());
            }
        }
    }
    for step in seen {
        if !out.contains(step) {
            out.push(step.clone());
        }
    }
    out
}

fn step_messages(root: &Path, id: &JobId, step: &str) -> Option<BTreeMap<String, String>> {
    let t = Project::new(root).job(id);
    agent::read_yaml(&t.commit(), format!("{step}.yaml"), agent::CAP).for_view()
}

pub(crate) fn repo_path(root: &Path, repo: &str) -> std::path::PathBuf {
    if repo == "." {
        root.to_path_buf()
    } else {
        root.join(repo)
    }
}

fn relative_to_repo(repo: &str, file: &str) -> String {
    if repo == "." {
        file.to_string()
    } else {
        file.strip_prefix(&format!("{repo}/"))
            .unwrap_or(file)
            .to_string()
    }
}

/// The paths that `git status --porcelain` sees dirty in that repo. `None` if the repo cannot be
/// read or is no longer the toplevel of that path: then it cannot be asserted that it is clean.
fn dirty(base: &Path) -> Option<BTreeSet<String>> {
    let top = git::toplevel(base).discard(Discard::SafeSide)?;
    if Path::new(&top).canonicalize().discard(Discard::SafeSide)?
        != base.canonicalize().discard(Discard::SafeSide)?
    {
        return None;
    }
    let output = git::porcelain_status(base).discard(Discard::SafeSide)?;
    let mut out = BTreeSet::new();
    let mut parts = output.split(|b| *b == 0).filter(|p| !p.is_empty());
    while let Some(p) = parts.next() {
        let line = String::from_utf8_lossy(p);
        if line.len() < 4 {
            continue;
        }
        let b = line.as_bytes();
        // Why: the first three bytes are the ASCII status and the space, so `3` is a char boundary even
        // in a lossy string.
        out.insert(line[3..].to_string());
        if matches!(b[0], b'R' | b'C') || matches!(b[1], b'R' | b'C') {
            let _ = parts.next();
        }
    }
    Some(out)
}
