//! Where the host state lives (review 11, F1 and step 5).
//!
//! The state of the jobs is no longer in `<proyecto>/.orquesta/jobs/`, which is part of the tree
//! that the agents mount and which travels with the repo. It lives in the app's data folder:
//!
//! ```text
//! $ORQUESTA_HOME            (or $XDG_DATA_HOME/orquesta, or ~/.local/share/orquesta)
//!   proyectos/<id-proyecto>/trabajos/<id-trabajo>/…
//! ```
//!
//! The project id is that of `.orquesta/project.yaml` (see `orquesta_env::project`); without that
//! file, it is the hash of the canonical path, which is the id given when it is created. Until an
//! existing project is registered (done by `orquesta_env::project::ensure`), the hash applies.

use crate::{Discard, Discardable, fnv_bytes};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const PROJECT_FILE: &str = "project.yaml";

#[cfg(feature = "test-support")]
thread_local! {
    static THREAD_HOME: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Only for tests (feature `test-support`): this thread's home takes precedence over `ORQUESTA_HOME`.
/// Each integration test has its own, and what it reads in its process matches what the
/// `orquesta` processes it launches with that home write (review 11, F8).
#[cfg(feature = "test-support")]
pub fn set_thread_home(home: Option<PathBuf>) {
    THREAD_HOME.with(|c| *c.borrow_mut() = home);
}

/// The app's data folder, if it can be resolved.
pub fn base() -> Option<PathBuf> {
    #[cfg(feature = "test-support")]
    if let Some(c) = THREAD_HOME.with(|c| c.borrow().clone()) {
        return Some(c);
    }
    let absolute = |v: Option<std::ffi::OsString>| {
        v.map(PathBuf::from)
            .filter(|p| p.is_absolute() && !p.as_os_str().is_empty())
    };
    absolute(std::env::var_os("ORQUESTA_HOME"))
        .or_else(|| absolute(std::env::var_os("XDG_DATA_HOME")).map(|p| p.join("orquesta")))
        .or_else(|| absolute(std::env::var_os("HOME")).map(|p| p.join(".local/share/orquesta")))
}

fn canonical(root: &Path) -> PathBuf {
    root.canonicalize()
        .discard(Discard::Accessory)
        .unwrap_or_else(|| root.to_path_buf())
}

/// The id given to a project that does not have a `project.yaml` yet: the hash of its path.
pub fn id_by_path(root: &Path) -> String {
    format!(
        "{:016x}",
        fnv_bytes(canonical(root).to_string_lossy().as_bytes())
    )
}

#[derive(serde::Deserialize)]
struct Declaration {
    id: String,
}

fn declared_id(p: &Path) -> Option<String> {
    let text = crate::file::read_text(p).for_view()?;
    let d: Declaration = serde_saphyr::from_str(&text).discard(Discard::SafeSide)?;
    let id = d.id.trim().to_string();
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(id)
}

/// What was read from each `project.yaml`, with its mtime: building a path does not re-read the file.
type Cache = Mutex<HashMap<PathBuf, (Option<SystemTime>, String)>>;
static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();

/// The project id: that of `.orquesta/project.yaml`, or that of its path if it does not have one.
pub fn project_id(root: &Path) -> String {
    let p = root.join(crate::paths::DIR).join(PROJECT_FILE);
    let mtime = std::fs::metadata(&p)
        .and_then(|m| m.modified())
        .discard(Discard::NotTheShape);
    let cache = CACHE.get_or_init(Default::default);
    if let Some((m, id)) = crate::take(cache).get(&p)
        && *m == mtime
    {
        return id.clone();
    }
    let id = mtime
        .and(declared_id(&p))
        .unwrap_or_else(|| id_by_path(root));
    crate::take(cache).insert(p, (mtime, id.clone()));
    id
}

/// The state folder of a project in the app's data folder.
pub fn from_project(root: &Path) -> Option<PathBuf> {
    Some(base()?.join("projects").join(project_id(root)))
}

/// A state file or folder of the project (`jobs/`, `approvals.jsonl`, `preparation/`): in the
/// app's data folder. Without a data folder to resolve, inside `.orquesta/`.
pub fn from_project_or_local(root: &Path, name: &str) -> PathBuf {
    from_project(root).map_or_else(|| root.join(crate::paths::DIR).join(name), |d| d.join(name))
}

#[cfg(test)]
mod tests {
    /// Tests cannot write to the real data folder of whoever runs them: `.cargo/config.toml` sets
    /// `ORQUESTA_HOME` in `target/`. If this test fails, `cargo` was run from another folder (it
    /// looks for its config from the current directory): run it from the root of the repo.
    #[test]
    fn tests_have_their_own_state_folder() {
        let h = std::env::var_os("ORQUESTA_HOME")
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(
            h.contains("target") && h.contains("orquesta-home-tests"),
            "ORQUESTA_HOME de tests sin fijar: `{h}`"
        );
    }
}
