//! `workspace init`: proposes a manifest from the git repos under a folder, on an explicit action. The
//! rest of the module never scans the disk; this is the one place that does, once, and only to propose.

use super::{DeclaredProject, Manifest, R};
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use std::path::{Path, PathBuf};

/// How deep under the folder a repo may be (`repos/api` is 2).
const DEPTH: usize = 2;

fn is_repo(dir: &Path) -> bool {
    // `.git` is a folder in a clone and a file in a worktree.
    dir.join(".git").exists()
}

fn visible_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = orquesta_core::file::list(dir)
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            // A symlink is not followed: it could lead anywhere.
            !name.starts_with('.')
                && name != "node_modules"
                && e.file_type()
                    .discard(Discard::SafeSide) // ignored: an entry that cannot be typed is not offered
                    .is_some_and(|t| t.is_dir() && !t.is_symlink())
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn find(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for child in visible_dirs(dir) {
        if is_repo(&child) {
            out.push(child);
        } else if depth < DEPTH {
            find(&child, depth + 1, out);
        }
    }
}

/// The manifest that `init` would write: one project per git repo found under `dir`, named after its
/// folder. A folder that is itself a repo and has none inside is its own single project.
pub fn propose(dir: &Path, name: Option<&str>) -> R<Manifest> {
    let base = super::base(dir);
    let mut repos = Vec::new();
    find(&base, 1, &mut repos);
    if repos.is_empty() && is_repo(&base) {
        repos.push(base.clone());
    }
    let mut used = std::collections::HashSet::new();
    let mut projects = Vec::new();
    for repo in repos {
        let relative = repo
            .strip_prefix(&base)
            .discard(Discard::NotTheShape) // `find` only yields paths under `base`
            .unwrap_or(&repo);
        let relative = if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        };
        let folder = repo
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let id = super::unique_id(
            &if relative == Path::new(".") {
                folder.clone()
            } else {
                relative.to_string_lossy().into_owned()
            },
            |id| used.contains(id),
        );
        used.insert(id.clone());
        projects.push(DeclaredProject {
            id,
            name: folder,
            root: relative.to_string_lossy().into_owned(),
            archived: false,
        });
    }
    if projects.is_empty() {
        return Err(super::Error::NoReposToDeclare {
            path: base.to_path_buf(),
        });
    }
    let name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .or_else(|| base.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "workspace".into());
    Ok(Manifest {
        context: Vec::new(),
        name,
        root: None,
        projects,
        releases: Vec::new(),
    })
}

/// The manifest as the file holds it.
pub fn to_text(manifest: &Manifest) -> R<String> {
    serde_saphyr::to_string(manifest).map_err(|source| super::Error::NotSerialized {
        source: Box::new(source),
    })
}

/// Writes `workspace.yaml` from the proposal. It never replaces one that exists.
pub fn init(dir: &Path, name: Option<&str>) -> R<(Manifest, PathBuf)> {
    let target = Project::new(dir).workspace();
    if target.exists() {
        return Err(super::Error::WorkspaceExists { path: target });
    }
    let manifest = propose(dir, name)?;
    orquesta_core::file::write_atomic(&target, &to_text(&manifest)?)?;
    Ok((manifest, target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn repo(p: &Path) {
        fs::create_dir_all(p.join(".git")).unwrap();
    }

    #[test]
    fn it_proposes_the_repos_under_the_folder_and_not_what_is_inside_them() {
        let d = tempfile::tempdir().unwrap();
        repo(&d.path().join("api"));
        repo(&d.path().join("repos/Web App"));
        repo(&d.path().join("api/vendored"));
        fs::create_dir_all(d.path().join("docs")).unwrap();
        fs::create_dir_all(d.path().join(".hidden/x")).unwrap();
        repo(&d.path().join(".hidden/x"));
        let m = propose(d.path(), Some("ACME")).unwrap();
        let ids: Vec<&str> = m.projects.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["api", "repos-web-app"]);
        assert_eq!(m.projects[1].root, "repos/Web App");
        assert_eq!(m.name, "ACME");
        assert!(
            propose(&d.path().join("docs"), None)
                .discard(Discard::NotTheShape)
                .is_none()
        );
    }

    #[test]
    fn init_writes_a_manifest_the_reader_accepts_and_never_replaces_one() {
        let d = tempfile::tempdir().unwrap();
        repo(&d.path().join("api"));
        let (_, target) = init(d.path(), None).unwrap();
        assert!(super::super::read(d.path()).is_ok());
        let before = fs::read_to_string(&target).unwrap();
        assert!(
            init(d.path(), Some("other"))
                .discard(Discard::NotTheShape)
                .is_none()
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), before);
    }
}
