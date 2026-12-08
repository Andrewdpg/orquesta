use crate::error::Error;
use crate::error::R;
use crate::server::Server;
use crate::ui;
use orquesta_presentation::view;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::projects::project;
use super::{Answer, Request};
use orquesta_core::{Discard, Discardable};

/// The content of a file of the job or of its area, to read the review or the deliverable without
/// opening the `.jsonl`. The path is validated in `ui::read_artifact`.
pub(super) fn project_artifact(pid: &str, job: &str, p: &Request) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let query = p.query();
    let Some(path) = ui::param(query, "path") else {
        return Answer::from(crate::error::actions::Error::MissingArtifactPath);
    };
    let from_area = ui::param(query, "area").as_deref() == Some("1");
    match ui::read_artifact(&root, job, &path, from_area) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

/// The diff of one file over the job, or over one step (`step`), read from the job's own record of what
/// every step changed. `repo` is `.` unless the file is in a nested repo. Nothing runs in the project.
pub(super) fn job_diff(pid: &str, job: &str, p: &Request) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let query = p.query();
    let Some(file) = ui::param(query, "file") else {
        return Answer::from(crate::error::actions::Error::MissingDiffFile);
    };
    let repo = ui::param(query, "repo").unwrap_or_else(|| ".".into());
    let step = ui::param(query, "step");
    let id = match orquesta_engine::job::verify_id(job) {
        Ok(id) => id,
        Err(e) => return Answer::from(Error::from(e)),
    };
    let points = orquesta_engine::changes::points(&root, &id, &repo, step.as_deref());
    let shown = match &points {
        Some(pts) => match orquesta_engine::record::file_diff(&root, &id, &repo, pts, &file) {
            Ok(d) => Some(d),
            Err(e) => return Answer::from(Error::from(e)),
        },
        None => None,
    };
    Answer::json(view::FileDiff {
        repo,
        file,
        step,
        available: shown.is_some(),
        truncated: shown.as_ref().is_some_and(|d| d.truncated),
        diff: shown.map(|d| d.diff).unwrap_or_default(),
    })
}

/// The models the local provider says it has. Claude reads them from its cached catalog and OpenCode
/// from `opencode models`; this way the UI does not hardcode names that the provider then rejects.
pub(super) fn available_models(p: &Request) -> Answer {
    let query = p.query();
    let harness = ui::param(query, "harness").unwrap_or_else(|| "claude".into());
    let Some(harness_enum) = harness
        .parse::<orquesta_domain::harness::Harness>()
        .discard(Discard::NotTheShape)
    else {
        return Answer::from(crate::error::server::Error::UnknownHarness { harness });
    };
    let m = orquesta_env::harness::models(harness_enum);
    Answer::json(view::ProviderModels {
        harness,
        models: m.models,
        source: m.source,
        error: m.error,
    })
}

/// Allowed roots for listing folders, depending on the mode:
/// - On loopback: the person's HOME and the folders of the open workspaces that are outside it.
/// - Remotely: the roots of the projects of the open workspaces and a configurable list.
fn allowed_roots(server: &Server) -> Vec<PathBuf> {
    let list_open = orquesta_env::catalog::list_open()
        .discard(Discard::SafeSide)
        .unwrap_or_default();
    let mut roots: Vec<PathBuf> = Vec::new();
    if server.require_token {
        for a in &list_open {
            let Some(ws) = orquesta_engine::workspace::read(&a.root).discard(Discard::SafeSide)
            else {
                continue;
            };
            for proj in &ws.projects {
                if let Some(c) = orquesta_engine::workspace::resolve(&a.root, &proj.root)
                    .discard(Discard::SafeSide)
                    .and_then(|p| p.canonicalize().discard(Discard::SafeSide))
                {
                    roots.push(c);
                }
            }
        }
    } else {
        if let Some(h) = orquesta_env::home::home().discard(Discard::SafeSide)
            && let Some(c) = h.canonicalize().discard(Discard::SafeSide)
        {
            roots.push(c);
        }
        for a in &list_open {
            if !roots.iter().any(|r| a.root.starts_with(r)) {
                roots.push(a.root.clone());
            }
        }
    }
    for r in &server.allowed_roots {
        if let Some(c) = r.canonicalize().discard(Discard::SafeSide) {
            roots.push(c);
        }
    }
    roots
}

/// Whether a path (which may not exist yet) falls within the allowed roots. The path segment that
/// exists is resolved without symlinks; what is missing cannot go up with `..`.
pub(super) fn inside_roots(server: &Server, path: &Path) -> bool {
    let mut existing = path;
    let mut rest = Vec::new();
    while !existing.exists() {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            return false;
        };
        rest.push(name);
        existing = parent;
    }
    if path
        .components()
        .rev()
        .take(rest.len())
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    let Some(base) = existing.canonicalize().discard(Discard::SafeSide) else {
        return false;
    };
    let real = rest.iter().rev().fold(base, |p, n| p.join(n));
    allowed_roots(server).iter().any(|r| real.starts_with(r))
}

/// The server's folder browser, to link an existing project. The local UI cannot open a native system
/// dialog; this lists directories and returns absolute paths.
///
/// It only allows browsing within the authorized roots. Any path outside them responds with 403.
///
/// A relative path, or none, starts from the first allowed root (the HOME on loopback).
pub(super) fn dirs(server: &Server, p: &Request) -> Answer {
    let Some(root) = allowed_roots(server).into_iter().next() else {
        return Answer::from(crate::error::server::Error::PathOutsideRoots {
            path: String::new(),
        });
    };
    let query = p.query();
    let current = match ui::param(query, "path") {
        Some(r) if !r.trim().is_empty() => {
            let r = if let Some(rest) = r.strip_prefix("~/") {
                match orquesta_env::home::home() {
                    Ok(h) => h.join(rest),
                    Err(e) => return Answer::from(Error::Environment(e)),
                }
            } else {
                PathBuf::from(&r)
            };
            if r.is_absolute() { r } else { root.join(r) }
        }
        _ => root.clone(),
    };
    let current = match current.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            return Answer::from(crate::error::server::Error::DirNotOpened {
                path: current.display().to_string(),
                source: e,
            });
        }
    };
    if !current.is_dir() {
        return Answer::from(crate::error::server::Error::NotADir {
            path: current.display().to_string(),
        });
    }

    let allowed = allowed_roots(server);
    if !allowed.iter().any(|r| current.starts_with(r)) {
        return Answer::from(crate::error::server::Error::PathOutsideRoots {
            path: current.display().to_string(),
        });
    }

    let mut entries = vec![];
    match orquesta_core::file::list(&current).require() {
        Ok(rd) => {
            for e in rd {
                let Some(kind) = e.file_type().discard(Discard::View) else {
                    continue;
                };
                if !kind.is_dir() {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let path = e.path();
                entries.push(view::ServerDir {
                    name,
                    path: path.display().to_string(),
                    git: path.join(".git").exists(),
                    orquesta: path.join(orquesta_core::paths::DIR).exists(),
                });
            }
            entries.sort_by_key(|a| a.name.to_lowercase());
        }
        Err(e) => {
            return Answer::from(crate::error::server::Error::DirNotRead {
                path: current.display().to_string(),
                source: e.in_io(),
            });
        }
    }
    let parent = current
        .parent()
        .filter(|p| p != &current)
        .map(|p| p.display().to_string());
    Answer::json(view::ServerDirs {
        path: current.display().to_string(),
        parent,
        dirs: entries,
    })
}

/// The project's path list for the `writes`/`produces` selectors. It does not read content: these are
/// files and folders visible to the plan, not a disk explorer.
pub(super) fn project_files(pid: &str) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    match project_paths(&root) {
        Ok((files, truncated)) => Answer::json(view::ProjectFiles { files, truncated }),
        Err(e) => Answer::from(e),
    }
}

pub(super) fn ignore_file(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | orquesta_core::paths::DIR
            | "node_modules"
            | "target"
            | "dist"
            | "build"
            | "vendor"
            | "__pycache__"
            | ".venv"
            | "venv"
            | ".next"
            | ".cache"
    ) || name.starts_with(".orquesta-")
}

pub(super) fn project_paths(root: &Path) -> R<(Vec<String>, bool)> {
    let mut set = BTreeSet::new();
    let mut truncated = false;
    if let Some(files) =
        orquesta_env::git::git_files(root, "el selector de archivos").discard(Discard::View)
    {
        for a in files {
            if a.split('/').any(ignore_file) {
                continue;
            }
            add_path(&mut set, &a);
        }
    } else {
        walk_paths(root, root, &mut set, 0);
    }
    let mut paths: Vec<String> = set.into_iter().collect();
    if paths.len() > 4000 {
        paths.truncate(4000);
        truncated = true;
    }
    Ok((paths, truncated))
}

pub(super) fn add_path(set: &mut BTreeSet<String>, path: &str) {
    if path.is_empty() {
        return;
    }
    set.insert(path.to_string());
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    let mut dir = String::new();
    for part in parts {
        if !dir.is_empty() {
            dir.push('/');
        }
        dir.push_str(part);
        set.insert(format!("{dir}/"));
    }
}

pub(super) fn walk_paths(root: &Path, dir: &Path, set: &mut BTreeSet<String>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Some(Some(entries)) = orquesta_core::file::list(dir)
        .if_exists()
        .discard(Discard::View)
    else {
        return;
    };
    for input in entries {
        let name = input.file_name();
        let name = name.to_string_lossy();
        if ignore_file(&name) {
            continue;
        }
        let Some(kind) = input.file_type().discard(Discard::View) else {
            continue;
        };
        let entry_path = input.path();
        let Some(rel) = entry_path.strip_prefix(root).discard(Discard::NotTheShape) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if kind.is_dir() {
            set.insert(format!("{rel}/"));
            walk_paths(root, &entry_path, set, depth + 1);
        } else if kind.is_file() {
            set.insert(rel);
        }
    }
}
