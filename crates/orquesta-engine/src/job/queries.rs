//! The disk reads of a job for the views. It is the only side that reads `.orquesta/` to show a job:
//! the HTTP and the presentation ask here and do not touch the disk. It returns data from the engine or
//! the domain, never `orquesta-presentation` types.

use orquesta_core::JobId;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use orquesta_core::paths::{ORIGINAL, OUTPUT, Project, STEP_APPROVED};
use orquesta_domain::combination::Combination;
use orquesta_domain::research;
use serde::de::DeserializeOwned;

use super::Provenance;

pub use super::assemble::approved_structure;
pub use super::control::read_run_interruption;
pub use super::growth::{History, HistoryOutcome, Pending, history, read_pending};
pub use super::logs::{last_touches, log_harness, runs, step_cost};
pub use super::plan::add_actions;
pub use super::read::{approved_plan, load};

/// What the agent did according to its log: events, tools, touched files and its path. The engine
/// reads them (it can look at the disk: `touches` and `trace` resolve paths against the root);
/// presentation asks for them here and does not depend on `orquesta-env`.
pub use orquesta_env::harness::{progress, touches, trace};

/// The project's model policy (`.orquesta/policy.yaml`), to audit a plan in the view.
pub fn model_policy(root: &Path) -> orquesta_domain::models::Policy {
    orquesta_env::models::read(root)
}

use crate::store::Plan;
use orquesta_core::{Discard, Discardable};

fn dir_of(root: &Path, id: &JobId) -> PathBuf {
    Project::new(root).job(id).dir()
}

/// The combination that runs. The approved one takes precedence; if there is none yet, the proposal is
/// what a person has to read (`proposal` is the job's stage). It also returns the name of the file that
/// was read, so the viewer can open it, and the error of reading it.
pub fn current_combination(
    root: &Path,
    id: &JobId,
    proposal: bool,
) -> (Option<Combination>, Option<&'static str>, Option<String>) {
    let Some(e) = crate::store::read(&Project::new(root).job(id)).discard(Discard::View) else {
        return (None, None, None);
    };
    let order = if proposal {
        [Plan::Draft, Plan::Approved]
    } else {
        [Plan::Approved, Plan::Draft]
    };
    for p in order {
        let Some(text) = e.plans.get(p) else {
            continue;
        };
        return match crate::combination::read(root, text) {
            Ok(c) => (Some(c), Some(p.name()), None),
            Err(err) => (None, Some(p.name()), Some(err.to_string())),
        };
    }
    (None, None, None)
}

/// A combination already named by [`current_combination`], read again for the detail.
pub fn combination_from_file(root: &Path, id: &JobId, name: &str) -> Option<Combination> {
    let text = crate::store::plan(&Project::new(root).job(id), Plan::by_name(name)?)
        .discard(Discard::View)??;
    crate::combination::read(root, &text).discard(Discard::View)
}

/// Whether the job already has a plan (draft). An unreadable state counts as yes: whoever follows it
/// will see the error.
pub fn has_plan(root: &Path, id: &JobId) -> bool {
    crate::store::plan(&Project::new(root).job(id), Plan::Draft)
        .discard(Discard::SafeSide)
        .is_none_or(|p| p.is_some())
}

/// The text of a job's plan by its usual name (`combination.yaml`, `combination.proposed.yaml` or
/// `combination.approved.yaml`), if there is one. It is how the CLI shows it to the person to edit it.
pub fn plan_text(root: &Path, id: &JobId, name: &str) -> crate::R<Option<String>> {
    match Plan::by_name(name) {
        Some(p) => Ok(crate::store::plan(&Project::new(root).job(id), p)?),
        None => Ok(None),
    }
}

/// The execution DAG's state, as deserialized by whoever shows it. `None` if it does not exist or
/// cannot be read.
pub fn dag_state<T: DeserializeOwned>(root: &Path, id: &JobId) -> Option<T> {
    let dag = crate::store::read(&Project::new(root).job(id))
        .discard(Discard::View)?
        .progress
        .dag;
    if dag == crate::job::DagState::default() {
        return None;
    }
    serde_json::to_value(dag)
        .and_then(serde_json::from_value)
        .discard(Discard::View)
}

/// The plan's recorded provenance (`provenance` in `state.json`). `None` if there is none or it cannot be read.
pub fn provenance(root: &Path, id: &JobId) -> Option<Provenance> {
    crate::store::read(&Project::new(root).job(id))
        .discard(Discard::View)?
        .provenance
}

/// The plan files that the UI opens in the proposer's viewer: the one to read (the proposal if it
/// exists), the one that runs, and the previous approved one, if there is one.
pub struct PlanFiles {
    pub proposal: &'static str,
    pub current: &'static str,
    pub previous: Option<&'static str>,
}

pub fn plan_files(root: &Path, id: &JobId) -> PlanFiles {
    let plans = crate::store::read(&Project::new(root).job(id))
        .discard(Discard::View)
        .map(|e| e.plans)
        .unwrap_or_default();
    PlanFiles {
        proposal: if plans.get(Plan::Proposal).is_some() {
            Plan::Proposal.name()
        } else {
            Plan::Draft.name()
        },
        current: Plan::Draft.name(),
        previous: plans
            .get(Plan::Approved)
            .is_some()
            .then_some(Plan::Approved.name()),
    }
}

/// The text of a run's log. `None` if it cannot be read.
pub fn log(root: &Path, id: &JobId, name: &str) -> Option<String> {
    orquesta_core::file::read_text(Project::new(root).job(id).log(name)).for_view()
}

/// The exact prompt of a run. `None` if it does not exist or cannot be read.
pub fn prompt(root: &Path, id: &JobId, name: &str) -> Option<String> {
    orquesta_core::file::read_text(Project::new(root).job(id).prompt(name)).for_view()
}

/// When a run's log was last modified.
pub fn modified_log(root: &Path, id: &JobId, name: &str) -> Option<SystemTime> {
    fs::metadata(Project::new(root).job(id).log(name))
        .and_then(|m| m.modified())
        .discard(Discard::View)
}

/// The reason a run was interrupted, if it was left interrupted.
pub fn run_interruption(root: &Path, id: &JobId, name: &str) -> Option<String> {
    read_run_interruption(&Project::new(root).job(id), name)
}

/// The job's most recent log: the step (file name without extension), its text and when it was
/// modified. The outer `None` means the directory or the log could not be read; `Some(None)` means
/// there are no logs yet.
pub fn latest_log(root: &Path, id: &JobId) -> Option<Option<(String, String, SystemTime)>> {
    let dir = dir_of(root, id);
    let mut last: Option<(SystemTime, PathBuf)> = None;
    for e in orquesta_core::file::list(&dir).for_view()? {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
            continue;
        }
        let Some(t) = fs::metadata(&p)
            .and_then(|m| m.modified())
            .discard(Discard::View)
        else {
            continue;
        };
        if last.as_ref().is_none_or(|(before, _)| t > *before) {
            last = Some((t, p));
        }
    }
    let Some((modified, p)) = last else {
        return Some(None);
    };
    let step = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "paso".into());
    let text = orquesta_core::file::read_text(&p).for_view()?;
    Some(Some((step, text, modified)))
}

/// The approved research map. The job's copies are `aprobado-*` (what counts), `salida-*` (what the
/// step produced) and `original-*` (what was there before); the first one is chosen.
/// It is not one more artifact: the plan's graph needs the areas and their questions.
/// The map can stay at `<paso>/.orquesta-map/map.yaml` or in a subdirectory that the step chose,
/// such as `.orquesta-map/unido/map.yaml`. Before, only the first one was searched: that is why,
/// after approving, the detail kept saying "mapa pendiente".
pub fn map(root: &Path, id: &JobId) -> (Option<research::Map>, Option<String>, Option<String>) {
    let dir = dir_of(root, id);
    let mut candidates: Vec<(u8, String, PathBuf)> = Vec::new();
    if let Some(rd) = orquesta_core::file::list(&dir).for_view() {
        for e in rd {
            let name = e.file_name().to_string_lossy().into_owned();
            let priority = if name.starts_with(STEP_APPROVED) {
                0
            } else if name.starts_with(OUTPUT) {
                1
            } else if name.starts_with(ORIGINAL) {
                2
            } else {
                continue;
            };
            for p in maps_under(&e.path()) {
                let path = p
                    .strip_prefix(&dir)
                    .discard(Discard::NotTheShape)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                candidates.push((priority, path, p));
            }
        }
    }
    for p in maps_under(&dir) {
        let path = p
            .strip_prefix(&dir)
            .discard(Discard::NotTheShape)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        candidates.push((3, path, p));
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut primer_error = None;
    for (_, path, p) in candidates {
        let Some(text) = orquesta_core::file::read_text(&p).for_view() else {
            primer_error.get_or_insert(format!("no pude leer `{}`", p.display()));
            continue;
        };
        match research::read_map(&text) {
            Ok(m) => {
                return (Some(m), Some(path), None);
            }
            Err(e) => {
                primer_error.get_or_insert(format!("`{path}`: {e}"));
            }
        }
    }
    (None, None, primer_error)
}

fn maps_under(dir: &Path) -> Vec<PathBuf> {
    fn walk(base: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if depth > 3 {
            return;
        }
        let Some(rd) = orquesta_core::file::list(base).for_view() else {
            return;
        };
        for e in rd {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out, depth + 1);
            } else if p.file_name().and_then(|n| n.to_str()) == Some("map.yaml") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&dir.join(".orquesta-map"), &mut out, 0);
    out.sort();
    out
}

/// A file in the job's directory: relative path with `/`, size and lowercase extension. Not filtered
/// by type; whoever shows it decides which list.
pub struct JobFile {
    pub path: String,
    pub bytes: u64,
    pub extension: String,
}

/// Where a step that only reads the project leaves its answer, in the project's tree.
pub const ANSWER_DIR: &str = ".orquesta-answer/";

/// The answer itself: the file the step is asked to write there.
pub const ANSWER_FILE: &str = ".orquesta-answer/answer.md";

/// The folders of the project where the job's steps write what a person reads afterwards: what the
/// research steps found (`.orquesta-research/` in the built-in intent) and the answer of a step that
/// answers a question. They live in the project's tree, not in the job's directory, which is why
/// `files` does not see them.
pub fn research_roots(root: &Path, id: &JobId) -> Vec<String> {
    let (Some(c), _, _) = current_combination(root, id, false) else {
        return Vec::new();
    };
    c.steps()
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                orquesta_domain::combination::StepKind::Researches { .. }
            ) || s
                .writes
                .as_deref()
                .and_then(|w| w.first())
                .map(String::as_str)
                == Some(ANSWER_DIR)
        })
        .filter_map(|s| s.writes.as_deref()?.first().cloned())
        .filter(|w| within_area(std::slice::from_ref(w), w))
        .collect()
}

/// Whether `path` is relative, without `..`, and inside one of `roots`.
fn within_area(roots: &[String], path: &str) -> bool {
    let p = Path::new(path);
    p.components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
        && roots.iter().any(|r| p.starts_with(r))
}

/// The regular files that the job's research steps wrote in the project, up to four levels deep.
/// A folder that is, or goes through, a symlink is not followed: an agent that can write there could
/// point it anywhere in the host.
pub fn area_files(root: &Path, id: &JobId) -> Vec<JobFile> {
    let mut out = Vec::new();
    for r in research_roots(root, id) {
        let Some(dir) =
            orquesta_env::container::without_links(root, Path::new(&r)).discard(Discard::View)
        else {
            continue;
        };
        walk_files(root, &dir, 0, &mut out);
    }
    out
}

/// The answer of a job that answers a question, when the step wrote it: the file in the project's tree,
/// listed with the same confinement as the other files of the area (no link is followed).
pub fn answer_path(root: &Path, id: &JobId) -> Option<String> {
    area_files(root, id)
        .into_iter()
        .map(|f| f.path)
        .find(|p| p == ANSWER_FILE)
}

/// What each researched area found, read from `<research folder>/<area>/findings.md` on every request
/// (the agents write it in the project's tree, outside the job). An area without a readable file in the
/// shape of the design shows nothing: the step's gate already refuses that shape, the view does not
/// repeat it. Same confinement as `area_files`: no link is followed.
pub fn area_findings(root: &Path, id: &JobId) -> Vec<(String, Vec<research::Finding>)> {
    let mut out = Vec::new();
    for r in research_roots(root, id) {
        let Some(dir) =
            orquesta_env::container::without_links(root, Path::new(&r)).discard(Discard::View)
        else {
            continue;
        };
        let mut areas: Vec<String> = orquesta_core::file::list(&dir)
            .for_view()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().discard(Discard::NotTheShape))
            .collect();
        areas.sort();
        for area in areas {
            let path = format!("{}/{area}/findings.md", r.trim_end_matches('/'));
            let Some(read) = read_confined(root, &path, FINDINGS_CAP).discard(Discard::View) else {
                continue;
            };
            if let Some(found) = research::read_findings(&read.text).discard(Discard::View) {
                out.push((area, found));
            }
        }
    }
    out
}

/// A findings file bigger than this is not something a person reads next to a row.
const FINDINGS_CAP: u64 = 1024 * 1024;

/// The regular files of the job's directory, up to four levels deep.
pub fn files(root: &Path, id: &JobId) -> Vec<JobFile> {
    let dir = dir_of(root, id);
    let mut out = Vec::new();
    walk_files(&dir, &dir, 0, &mut out);
    out
}

fn walk_files(base: &Path, dir: &Path, prof: usize, out: &mut Vec<JobFile>) {
    if prof > 4 {
        return;
    }
    let Some(mut entries) = orquesta_core::file::list(dir).for_view() else {
        return;
    };
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let Some(md) = e.metadata().discard(Discard::View) else {
            continue;
        };
        if md.is_dir() {
            walk_files(base, &p, prof + 1, out);
            continue;
        }
        if !md.is_file() {
            continue;
        }
        let extension = p
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_lowercase();
        let Some(rel) = p.strip_prefix(base).discard(Discard::NotTheShape) else {
            continue;
        };
        out.push(JobFile {
            path: rel.to_string_lossy().replace('\\', "/"),
            bytes: md.len(),
            extension,
        });
    }
}

/// The text of a job artifact and its size in bytes.
pub struct ArtifactRead {
    pub text: String,
    pub bytes: u64,
}

/// Why an artifact could not be read. Whoever shows it decides the status and the text.
pub enum ArtifactError {
    JobNotOnDisk,
    PathNotFound { path: String },
    PathLeavesJob,
    PathNotFile { path: String },
    TooLarge { path: String, mb: u64 },
    NotText { path: String },
}

/// Reads a job artifact. The path cannot leave the job's directory or the project, neither through
/// `..` nor through symlinks, and cannot weigh more than `max` bytes. With `from_area` the path is
/// relative to the project and has to be inside the folders the job's research steps write.
pub fn read_artifact(
    root: &Path,
    id: &JobId,
    path: &str,
    max: u64,
    from_area: bool,
) -> Result<ArtifactRead, ArtifactError> {
    let job_dir = dir_of(root, id);
    if !job_dir.is_dir() {
        return Err(ArtifactError::JobNotOnDisk);
    }
    if from_area {
        if !within_area(&research_roots(root, id), path) {
            return Err(ArtifactError::PathNotFound {
                path: path.to_string(),
            });
        }
        return read_confined(root, path, max);
    }
    // The plans live in the state document: the UI keeps asking for them by their usual name.
    if let Some(p) = Plan::by_name(path) {
        let path_str = || path.to_string();
        let text = crate::store::plan(&Project::new(root).job(id), p)
            .discard(Discard::View)
            .flatten()
            .ok_or_else(|| ArtifactError::PathNotFound { path: path_str() })?;
        let bytes = text.len() as u64;
        if bytes > max {
            return Err(ArtifactError::TooLarge {
                path: path_str(),
                mb: max / 1_048_576,
            });
        }
        return Ok(ArtifactRead { text, bytes });
    }
    read_confined(&job_dir, path, max)
}

/// The text of `path` under `base`. The job has folders that a live agent writes (`questions/`,
/// `grow/`…): it is read relative to the folder, without following links and with the cap in the same
/// read. There is no window between checking and reading (review 11, C1.6).
fn read_confined(base: &Path, path: &str, max: u64) -> Result<ArtifactRead, ArtifactError> {
    use orquesta_core::file::agent::{self, Rejection};
    let path_str = || path.to_string();
    let bytes = match agent::read_bytes(base, path, max).if_exists() {
        Ok(Some(b)) => b,
        Ok(None) => return Err(ArtifactError::PathNotFound { path: path_str() }),
        Err(e) => {
            let io = e.in_io();
            return Err(match agent::rejection(&io) {
                Some(Rejection::Link | Rejection::LeavesBase) => ArtifactError::PathLeavesJob,
                Some(Rejection::NotRegular) => ArtifactError::PathNotFile { path: path_str() },
                Some(Rejection::ExceedsCap) => ArtifactError::TooLarge {
                    path: path_str(),
                    mb: max / 1_048_576,
                },
                None if io.kind() == std::io::ErrorKind::NotADirectory => {
                    ArtifactError::PathNotFound { path: path_str() }
                }
                None => ArtifactError::NotText { path: path_str() },
            });
        }
    };
    let n = bytes.len() as u64;
    let text = String::from_utf8(bytes).map_err(|_| ArtifactError::NotText { path: path_str() })?;
    Ok(ArtifactRead { text, bytes: n })
}
