//! The workspaces open in the installation (`tareas/r11-12b2b-entidades.md`).
//!
//! The project is the entity (stable id, [`crate::project`]); the workspace only groups
//! references to projects. The server is not tied to any folder: it serves the workspaces of this
//! catalog, as VS Code remembers the open folders. Opening or closing does not touch the workspace.
//!
//! The workspace id is derived from its canonical path: that is enough because it has no state in
//! `ORQUESTA_HOME`. If it is moved, it is opened again.

use crate::error::{Error, R};
use orquesta_core::fnv_bytes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Serialize, Deserialize)]
struct Catalog {
    #[serde(default)]
    workspaces: BTreeSet<PathBuf>,
}

/// An open workspace: its id (for the API) and its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWorkspace {
    pub id: String,
    pub root: PathBuf,
}

fn file() -> R<PathBuf> {
    Ok(crate::trust::base()?.join("workspaces.json"))
}

fn canonical(root: &Path) -> R<PathBuf> {
    root.canonicalize().map_err(|source| Error::Canonicalize {
        path: root.to_path_buf(),
        source,
    })
}

/// The id of an already canonical workspace.
fn id_of(root: &Path) -> String {
    format!("{:016x}", fnv_bytes(root.to_string_lossy().as_bytes()))
}

fn read(p: &Path) -> R<Catalog> {
    Ok(orquesta_core::file::read_json(p)
        .if_exists()?
        .unwrap_or_default())
}

fn write(p: &Path, c: &Catalog) -> R<()> {
    let text = serde_json::to_string_pretty(c).map_err(|source| orquesta_core::Error::Json {
        path: p.to_path_buf(),
        source,
    })?;
    Ok(orquesta_core::file::write_atomic(p, &text)?)
}

fn opened(root: PathBuf) -> OpenWorkspace {
    OpenWorkspace {
        id: id_of(&root),
        root,
    }
}

/// Opens the workspace of `root` (idempotent). Whoever calls it has already validated that it is one.
pub fn open(root: &Path) -> R<OpenWorkspace> {
    open_in(&file()?, root)
}

fn open_in(registry: &Path, root: &Path) -> R<OpenWorkspace> {
    let root = canonical(root)?;
    crate::trust::with_lock(registry, || {
        let mut c = read(registry)?;
        if c.workspaces.insert(root.clone()) {
            write(registry, &c)?;
        }
        Ok(opened(root))
    })
}

/// Closes the workspace `id`. Returns whether it was open.
pub fn close(id: &str) -> R<bool> {
    close_in(&file()?, id)
}

fn close_in(registry: &Path, id: &str) -> R<bool> {
    crate::trust::with_lock(registry, || {
        let mut c = read(registry)?;
        let before = c.workspaces.len();
        c.workspaces.retain(|r| id_of(r) != id);
        let closed = c.workspaces.len() != before;
        if closed {
            write(registry, &c)?;
        }
        Ok(closed)
    })
}

/// The open workspaces, in path order.
pub fn list_open() -> R<Vec<OpenWorkspace>> {
    list_open_in(&file()?)
}

fn list_open_in(registry: &Path) -> R<Vec<OpenWorkspace>> {
    Ok(read(registry)?.workspaces.into_iter().map(opened).collect())
}

/// The open workspace with id `id`, if there is one.
pub fn find(id: &str) -> R<Option<OpenWorkspace>> {
    Ok(list_open()?.into_iter().find(|a| a.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_is_idempotent_and_close_removes_only_that() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("workspaces.json");
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let wa = open_in(&reg, a.path()).unwrap();
        assert_eq!(open_in(&reg, a.path()).unwrap(), wa);
        let wb = open_in(&reg, b.path()).unwrap();
        assert_ne!(wa.id, wb.id);
        assert_eq!(list_open_in(&reg).unwrap().len(), 2);
        assert!(close_in(&reg, &wa.id).unwrap());
        assert!(!close_in(&reg, &wa.id).unwrap());
        assert_eq!(list_open_in(&reg).unwrap(), vec![wb]);
    }

    #[test]
    fn two_opens_in_parallel_do_not_clash() {
        let data = tempfile::tempdir().unwrap();
        let reg = data.path().join("workspaces.json");
        let dirs: Vec<_> = (0..8).map(|_| tempfile::tempdir().unwrap()).collect();
        std::thread::scope(|s| {
            for d in &dirs {
                let reg = &reg;
                s.spawn(move || open_in(reg, d.path()).unwrap());
            }
        });
        assert_eq!(list_open_in(&reg).unwrap().len(), 8);
    }
}
