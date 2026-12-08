//! The stable identity of a project (review 11, F1).
//!
//! Before, the project was identified by its path in four places (the agent's volume, the network and
//! the service containers, the container labels, the links): moving or renaming the folder broke them.
//! Now the id lives in `.orquesta/project.yaml`, which goes in the repo:
//!
//! ```yaml
//! schema: 3
//! id: 3f2a…
//! name: Payments API   # optional; if missing, the folder's name
//! ```
//!
//! For a project that already existed, the id created is the same path hash that was used before: the
//! names of volumes, networks and containers do not change and there is nothing to migrate. From then
//! on, the id follows the folder. An app registry (`$XDG_DATA_HOME/orquesta/projects.json`) remembers
//! where each id was seen: if the folder was moved, it is updated; if there are **two** live folders
//! with the same id (a copy or a second clone), it is a conflict that the person resolves with
//! `orquesta project copy`, which gives the copy a new id.
//!
//! A git worktree is the exception: it is a subproject of its main repo, never "the real one", so a
//! worktree that inherited the main project's id (a committed `project.yaml`), or whose id another
//! live folder has, is given its own id when it is first ensured, with no question asked. Its relation
//! to the main repo and its branch are not stored: git is their source ([`crate::git::worktree`]).

use crate::error::{Error, R};
use orquesta_core::{Discard, Discardable, fnv_bytes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const FILE: &str = "project.yaml";
const SCHEMA: u32 = 3;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    schema: u32,
    id: String,
    /// Of the project, not of the workspace: the manifest's `name` is that workspace's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

fn path(root: &Path) -> PathBuf {
    orquesta_core::paths::Project::new(root)
        .orquesta()
        .join(FILE)
}

fn canonical(root: &Path) -> PathBuf {
    root.canonicalize()
        .discard(Discard::Accessory)
        .unwrap_or_else(|| root.to_path_buf())
}

/// The id the project had before `project.yaml`: the hash of its canonical path.
fn id_by_path(root: &Path) -> String {
    format!(
        "{:016x}",
        fnv_bytes(canonical(root).to_string_lossy().as_bytes())
    )
}

fn valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn read(root: &Path) -> R<Option<String>> {
    Ok(declaration(root)?.map(|d| d.id))
}

fn declaration(root: &Path) -> R<Option<Declaration>> {
    let p = path(root);
    let Some(text) = orquesta_core::file::read_text(&p).if_exists()? else {
        return Ok(None);
    };
    let d: Declaration =
        serde_saphyr::from_str(&text).map_err(|source| Error::MalformedConfig {
            path: p.clone(),
            source: Box::new(source),
        })?;
    if !valid(&d.id) {
        return Err(Error::InvalidProjectId { path: p, id: d.id });
    }
    Ok(Some(d))
}

/// The project's name for the person: the one in `project.yaml` or, if it has none, its folder's.
pub fn name(root: &Path) -> String {
    declaration(root)
        .discard(Discard::View)
        .flatten()
        .and_then(|d| d.name)
        .unwrap_or_else(|| {
            canonical(root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

/// The project's id, used to name what is its own (volume, network, containers). If it does not have
/// a `project.yaml` yet, the id of its path, which is the one it will be given when created: the
/// name does not change.
pub fn key(root: &Path) -> String {
    read(root)
        .discard(Discard::SafeSide)
        .flatten()
        .unwrap_or_else(|| id_by_path(root))
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Registry {
    #[serde(default)]
    projects: BTreeMap<String, PathBuf>,
}

fn registry_file() -> R<PathBuf> {
    Ok(crate::trust::base()?.join("projects.json"))
}

fn write_registry(p: &Path, r: &Registry) -> R<()> {
    if let Some(d) = p.parent() {
        orquesta_core::io(std::fs::create_dir_all(d), d)?;
    }
    let text = serde_json::to_string_pretty(r).map_err(|source| orquesta_core::Error::Json {
        path: p.to_path_buf(),
        source,
    })?;
    Ok(orquesta_core::file::write_atomic(p, &text)?)
}

/// Writes the id, keeping the `name` the declaration already had.
fn write_declaration(root: &Path, id: &str) -> R<()> {
    let p = path(root);
    if let Some(d) = p.parent() {
        orquesta_core::io(std::fs::create_dir_all(d), d)?;
    }
    let mut text = format!("schema: {SCHEMA}\nid: {id}\n");
    if let Some(n) = declaration(root)
        .discard(Discard::SafeSide)
        .flatten()
        .and_then(|d| d.name)
    {
        // A JSON string is valid YAML: this way the name needs no quoting rules of its own.
        text.push_str(&format!("name: {}\n", serde_json::Value::String(n)));
    }
    Ok(orquesta_core::file::write_atomic(&p, &text)?)
}

/// Whether the project already has its `.orquesta/project.yaml`: `ensure` writes it when it does not.
pub fn has_declaration(root: &Path) -> bool {
    path(root).is_file()
}

/// Ensures the project has its id and that the registry knows where it is. Returns the id.
pub fn ensure(root: &Path) -> R<String> {
    ensure_in(&registry_file()?, root)
}

fn ensure_in(registry: &Path, root: &Path) -> R<String> {
    let root = canonical(root);
    // A broken `.git` is not a worktree here: a run reports it on its own (`mounted_git_dirs`).
    let main = crate::git::worktree(&root)
        .discard(Discard::SafeSide)
        .flatten()
        .map(|w| w.main);
    let id = match read(&root)? {
        Some(id) if main.as_deref().is_some_and(|m| still_is(m, &id)) => {
            return split_copy_in(registry, &root);
        }
        Some(id) => id,
        None => {
            let id = id_by_path(&root);
            write_declaration(&root, &id)?;
            id
        }
    };
    match crate::trust::with_lock(registry, || register(registry, root.clone(), id)) {
        Err(Error::ProjectCopied { .. }) if main.is_some() => split_copy_in(registry, &root),
        r => r,
    }
}

fn register(registry: &Path, root: PathBuf, id: String) -> R<String> {
    let mut r: Registry = orquesta_core::file::read_json(registry)
        .if_exists()?
        .unwrap_or_default();
    match r.projects.get(&id) {
        Some(view) if *view == root => return Ok(id),
        // Another live folder with the same id: a copy. It is not guessed which one is "the real one".
        Some(view) if read(view).discard(Discard::SafeSide).flatten().as_deref() == Some(&id) => {
            return Err(Error::ProjectCopied {
                id,
                root,
                other: view.clone(),
            });
        }
        // The folder seen before no longer has this id (it was moved or deleted): this one is the new one.
        _ => {}
    }
    r.projects.insert(id.clone(), root);
    write_registry(registry, &r)?;
    Ok(id)
}

fn registry() -> Option<Registry> {
    orquesta_core::file::read_json(&registry_file().discard(Discard::SafeSide)?)
        .if_exists()
        .discard(Discard::SafeSide)
        .flatten()
}

fn still_is(p: &Path, id: &str) -> bool {
    read(p).discard(Discard::SafeSide).flatten().as_deref() == Some(id)
}

/// Where the project `id` is today, according to the registry, if that folder still has that id. It
/// is the only way to go from the id that travels in the API to a folder: never the caller's context.
pub fn path_of(id: &str) -> Option<PathBuf> {
    let p = registry()?.projects.remove(id)?;
    still_is(&p, id).then_some(p)
}

/// The id of the project at `root` if the registry knows it there: a project of this installation.
pub fn registered_id(root: &Path) -> Option<String> {
    let root = canonical(root);
    read(&root)
        .discard(Discard::View)
        .flatten()
        .filter(|id| path_of(id).as_deref() == Some(root.as_path()))
}

/// The registered projects whose folder still has their id: the ones the installation knows.
pub fn registered() -> Vec<(String, PathBuf)> {
    registry()
        .unwrap_or_default()
        .projects
        .into_iter()
        .filter(|(id, p)| still_is(p, id))
        .collect()
}

/// Gives this folder a new id: this is what the person does when a copy clashes with the original.
/// The copy's state, volume and services start from scratch.
pub fn split_copy(root: &Path) -> R<String> {
    split_copy_in(&registry_file()?, root)
}

fn split_copy_in(registry: &Path, root: &Path) -> R<String> {
    let root = canonical(root);
    let bytes = orquesta_core::file::random_bytes(8)?;
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    write_declaration(&root, &id)?;
    crate::trust::with_lock(registry, || {
        let mut r: Registry = orquesta_core::file::read_json(registry)
            .if_exists()?
            .unwrap_or_default();
        r.projects.insert(id.clone(), root);
        write_registry(registry, &r)?;
        Ok(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_comes_from_path_hash_and_follows_dir_when_moved() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("projects.json");
        let base = tempfile::tempdir().unwrap();
        let a = base.path().join("a");
        std::fs::create_dir_all(&a).unwrap();
        let before = key(&a);
        let id = ensure_in(&reg, &a).unwrap();
        assert_eq!(id, before, "an existing project keeps its id");
        assert!(path(&a).is_file());
        let b = base.path().join("b");
        std::fs::rename(&a, &b).unwrap();
        assert_eq!(ensure_in(&reg, &b).unwrap(), id, "moving keeps the id");
        assert_eq!(key(&b), id);
    }

    #[test]
    fn name_is_declared_or_dir_name_and_split_keeps_it() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("projects.json");
        let base = tempfile::tempdir().unwrap();
        let a = base.path().join("payments");
        std::fs::create_dir_all(&a).unwrap();
        ensure_in(&reg, &a).unwrap();
        assert_eq!(name(&a), "payments");
        let id = key(&a);
        std::fs::write(
            path(&a),
            format!("schema: 3\nid: {id}\nname: payments API\n"),
        )
        .unwrap();
        assert_eq!(name(&a), "payments API");
        split_copy_in(&reg, &a).unwrap();
        assert_eq!(name(&a), "payments API");
    }

    #[test]
    fn live_copy_with_same_id_is_conflict_until_split() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("projects.json");
        let base = tempfile::tempdir().unwrap();
        let a = base.path().join("a");
        std::fs::create_dir_all(&a).unwrap();
        let id = ensure_in(&reg, &a).unwrap();
        let b = base.path().join("b");
        std::fs::create_dir_all(b.join(".orquesta")).unwrap();
        std::fs::copy(path(&a), path(&b)).unwrap();
        assert!(matches!(
            ensure_in(&reg, &b),
            Err(Error::ProjectCopied { .. })
        ));
        let new = split_copy_in(&reg, &b).unwrap();
        assert_ne!(new, id);
        assert_eq!(ensure_in(&reg, &b).unwrap(), new);
        assert_eq!(ensure_in(&reg, &a).unwrap(), id);
    }

    /// A repo at `main` with a committed `project.yaml` and a worktree of it at `wt`.
    fn main_with_worktree(reg: &Path, main: &Path, wt: &Path) -> String {
        std::fs::create_dir_all(main).unwrap();
        let g = |dir: &Path, args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .current_dir(dir)
                    .args(["-c", "user.email=a@b", "-c", "user.name=a"])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        g(main, &["init", "-q"]);
        let id = ensure_in(reg, main).unwrap();
        g(main, &["add", ".orquesta/project.yaml"]);
        g(main, &["commit", "-q", "-m", "x"]);
        g(main, &["worktree", "add", "-q", &wt.display().to_string()]);
        assert!(path(wt).is_file(), "the worktree inherits the committed id");
        id
    }

    #[test]
    fn worktree_that_inherited_the_main_id_gets_its_own() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("projects.json");
        let base = tempfile::tempdir().unwrap();
        let base = base.path().canonicalize().unwrap();
        let (main, wt) = (base.join("main"), base.join("wt"));
        let id = main_with_worktree(&reg, &main, &wt);
        let own = ensure_in(&reg, &wt).unwrap();
        assert_ne!(own, id);
        assert_eq!(ensure_in(&reg, &wt).unwrap(), own, "stable once split");
        assert_eq!(
            ensure_in(&reg, &main).unwrap(),
            id,
            "the main project keeps its id"
        );
    }

    #[test]
    fn worktree_opened_before_its_main_repo_still_splits() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("projects.json");
        let base = tempfile::tempdir().unwrap();
        let base = base.path().canonicalize().unwrap();
        let (main, wt) = (base.join("main"), base.join("wt"));
        let id = main_with_worktree(&reg, &main, &wt);
        std::fs::remove_file(&reg).unwrap();
        assert_ne!(ensure_in(&reg, &wt).unwrap(), id);
        assert_eq!(ensure_in(&reg, &main).unwrap(), id);
    }
}
