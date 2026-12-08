//! The sole owner of an installation (review 11, F3): `server.lock`, a flock in `ORQUESTA_HOME` that
//! only allows one server at a time, and `server.json`, which says who it is. A second server over
//! the same home does not start: two in-memory operation registries would not see each other.
//!
//! The CLI still writes the state on its own, with the store's and the project's flocks.

pub mod error;

use crate::R;
use error::Error;
use orquesta_core::Discardable;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The URL under which an owner is recorded inside a CLI (`--local`): it does not listen on TCP.
pub const LOCAL_URL: &str = "local";

/// Who the owner is: whoever could not be the owner reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub pid: u32,
    pub url: String,
    /// The Unix socket through which this machine's clients (the CLI) talk. No token: the filesystem
    /// authenticates it, because it lives in a `0700` directory (review 11, F4).
    #[serde(default)]
    pub socket: PathBuf,
}

/// While it lives, this process is the only server of the installation.
pub struct Owner {
    /// The proof that state writes require: it holds the flock of `server.lock`.
    proof: std::sync::Arc<orquesta_core::Owner>,
    instance: PathBuf,
    socket: PathBuf,
}

impl Owner {
    /// Takes the installation for the server that listens on `url`.
    pub fn take(url: &str) -> R<Self> {
        Self::take_in(&orquesta_core::state::base().ok_or(Error::NoHome)?, url)
    }

    fn take_in(home: &Path, url: &str) -> R<Self> {
        let instance = home.join("server.json");
        let Some(proof) = orquesta_core::Owner::take(home)? else {
            let other: Option<Instance> = orquesta_core::file::read_json(&instance).if_exists()?;
            return Err(match other {
                Some(i) => Error::AlreadyRunning {
                    pid: i.pid,
                    url: i.url,
                },
                None => Error::AlreadyRunningNoData,
            }
            .into());
        };
        // With the flock taken, a socket left behind belongs to a dead owner.
        let socket = socket_path(home)?;
        orquesta_core::file::delete_if_exists(&socket)?;
        let data = Instance {
            pid: std::process::id(),
            url: url.to_string(),
            socket: socket.clone(),
        };
        let text =
            serde_json::to_string(&data).map_err(|source| Error::NotSerializable { source })?;
        orquesta_core::file::write_atomic(&instance, &text)?;
        Ok(Self {
            proof: std::sync::Arc::new(proof),
            instance,
            socket,
        })
    }

    /// The proof that this process is the owner: state writes require it.
    pub fn proof(&self) -> std::sync::Arc<orquesta_core::Owner> {
        std::sync::Arc::clone(&self.proof)
    }

    /// Where this owner's Unix socket must listen. The transport opens it.
    pub fn socket(&self) -> &Path {
        &self.socket
    }
}

/// The longest path a Unix socket accepts (`sun_path`, 108 bytes including the final zero).
const MAX_SOCKET: usize = 100;

/// Where the owner's socket listens: `run/server.sock` in its home, in a `0700` directory. If that
/// path does not fit in `sun_path` (a very deep home, like the ones in the tests), in `$XDG_RUNTIME_DIR`
/// (or the temporary directory), with a name derived from the home: two installations do not overwrite
/// each other. `server.json` stores the chosen path, and that is how clients find it.
fn socket_path(home: &Path) -> R<PathBuf> {
    let run = home.join("run");
    let socket = run.join("server.sock");
    if socket.as_os_str().len() <= MAX_SOCKET {
        create_private(&run)?;
        return Ok(socket);
    }
    let dir = orquesta_env::home::runtime().join(format!(
        "orquesta-{:016x}",
        orquesta_core::fnv_bytes(home.as_os_str().as_encoded_bytes())
    ));
    create_private(&dir)?;
    Ok(dir.join("server.sock"))
}

/// The owner that `server.json` names, if any. It does not prove it is still alive: connecting to its
/// socket (or the flock, when trying to take it) does that.
pub fn instance() -> Option<Instance> {
    let home = orquesta_core::state::base()?;
    orquesta_core::file::read_json(&home.join("server.json"))
        .if_exists()
        .discard(orquesta_core::Discard::SafeSide)
        .flatten()
}

/// A directory only for the user: `0700` even if it already existed with other permissions.
fn create_private(dir: &Path) -> R<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    orquesta_core::io(
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir),
        dir,
    )?;
    orquesta_core::io(
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)),
        dir,
    )?;
    Ok(())
}

impl Drop for Owner {
    fn drop(&mut self) {
        // Before releasing the flock: afterwards, the file could already belong to the next owner.
        orquesta_core::file::delete_if_exists(&self.instance)
            .ignore(orquesta_core::Discard::Cleanup); // ignored: an old server.json without a flock fools no one: the flock wins
        orquesta_core::file::delete_if_exists(&self.socket).ignore(orquesta_core::Discard::Cleanup); // ignored: the next owner deletes it when taking over
    }
}

/// On start, the jobs whose operation was left without an owner (a process that died) are recovered
/// as when they are taken: their agent is stopped if it is still running and they are marked
/// interrupted. It walks the projects that the installation knows (`projects.json`), not those of a
/// workspace: the owner is one per installation. What has a live owner, from the CLI or elsewhere, is
/// not touched.
pub fn recover_on_start(owner: &orquesta_core::Owner) -> Vec<String> {
    orquesta_env::project::registered()
        .into_iter()
        .flat_map(|(_, root)| orquesta_engine::job::recover_without_owner(owner, &root))
        .collect()
}

/// Opening a workspace leaves each of its projects addressable by its stable id from the first
/// request, and that needs the project's `.orquesta/project.yaml`. Opening is the one place that writes
/// into a repo without the person asking for an action on it, so each file it creates is a notice.
/// One that cannot be registered (an unsplit copy, a path that does not exist) does not prevent
/// opening: the view shows it with its error. It returns those notices.
pub fn open_workspace(workspace: &Path) -> Vec<String> {
    let m = match orquesta_engine::workspace::read(workspace) {
        Ok(m) => m,
        Err(e) => return vec![e.to_string()],
    };
    let mut notices = Vec::new();
    for p in m.projects.iter().filter(|p| !p.archived) {
        let done = orquesta_engine::workspace::resolve(workspace, &p.root)
            .map_err(|e| e.to_string())
            .and_then(|r| {
                if r.is_dir() {
                    let had = orquesta_env::project::has_declaration(&r);
                    let id = orquesta_env::project::ensure(&r).map_err(|e| e.to_string())?;
                    if !had {
                        notices.push(format!(
                            "{}: created `.orquesta/project.yaml` in {} (the project's id; commit it to keep the id in every clone, or exclude it yourself)",
                            p.id,
                            r.display()
                        ));
                    }
                    Ok(id)
                } else {
                    Err(format!("root `{}` does not exist", r.display()))
                }
            });
        if let Err(e) = done {
            notices.push(format!("{}: {e}", p.id));
        }
    }
    notices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_owner_does_not_start_and_names_first() {
        let home = tempfile::tempdir().unwrap();
        let d = Owner::take_in(home.path(), "http://127.0.0.1:1/").unwrap();
        match Owner::take_in(home.path(), "http://127.0.0.1:2/") {
            Err(crate::Error::Owner(Error::AlreadyRunning { pid, url })) => {
                assert_eq!(pid, std::process::id());
                assert_eq!(url, "http://127.0.0.1:1/");
            }
            other => panic!("{:?}", other.map(|_| ())),
        }
        let run = home.path().join("run");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&run).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(d.socket(), run.join("server.sock"));
        drop(d);
        assert!(!home.path().join("server.json").exists());
        Owner::take_in(home.path(), "http://127.0.0.1:2/").unwrap();
    }

    #[test]
    fn with_deep_home_socket_goes_to_run_dir() {
        let base = tempfile::tempdir().unwrap();
        let home = base.path().join("x".repeat(120));
        let d = Owner::take_in(&home, "http://127.0.0.1:1/").unwrap();
        assert!(
            d.socket().as_os_str().len() <= MAX_SOCKET,
            "{}",
            d.socket().display()
        );
        assert!(!d.socket().starts_with(&home));
        std::os::unix::net::UnixListener::bind(d.socket()).unwrap();
    }

    #[test]
    fn open_workspace_keeps_projects_addressable_warns_rest() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("pagos")).unwrap();
        orquesta_core::file::write_atomic(
            &d.path().join("workspace.yaml"),
            "name: W\nprojects:\n  - {id: pagos, name: P, root: pagos}\n  - {id: portal, name: Q, root: portal}\n",
        )
        .unwrap();
        let notices = open_workspace(d.path());
        assert_eq!(notices.len(), 2, "{notices:?}");
        assert!(
            notices[0].starts_with("pagos: created `.orquesta/project.yaml`"),
            "{notices:?}"
        );
        assert!(notices[1].starts_with("portal: root"), "{notices:?}");
        // The second time there is nothing new to say about `pagos`.
        assert_eq!(open_workspace(d.path()).len(), 1);
        let payments = d.path().join("pagos").canonicalize().unwrap();
        let id = orquesta_env::project::key(&payments);
        assert_eq!(orquesta_env::project::path_of(&id), Some(payments));
    }
}
