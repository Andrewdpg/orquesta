//! The UI token of this installation: `token-api` in its home (`ORQUESTA_HOME`, or
//! `$XDG_DATA_HOME/orquesta`, or `~/.local/share/orquesta`), with 600 permissions. It is created once
//! and read by the UI and the CLI.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Why the installation's token could not be obtained or saved.
#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "env.token")]
pub enum Error {
    /// The operator's directory cannot be resolved.
    #[error(transparent)]
    #[kind(wrap)]
    Home(#[from] crate::Error),

    #[error("cannot read /dev/urandom for the UI token: {source}")]
    #[es("no puedo leer /dev/urandom para el token de la UI: {source}")]
    #[kind(Internal)]
    Unreadable {
        #[source]
        source: std::io::Error,
    },

    #[error("cannot read the installation token at `{path}`: {source}")]
    #[es("no puedo leer el token de la instalación en `{path}`: {source}")]
    #[kind(Internal)]
    InstallationUnreadable {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot save the installation token at `{path}`: {source}")]
    #[es("no puedo guardar el token de la instalación en `{path}`: {source}")]
    #[kind(Internal)]
    InstallationNotSaved {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// The token is generated once per server. If `/dev/urandom` cannot be read, the server does not
/// start (or the page answers 500) instead of panicking on every connection.
pub fn generate_token() -> Result<String, Error> {
    let bytes = orquesta_core::file::random_bytes(32)
        .map_err(|e| Error::Unreadable { source: e.in_io() })?;
    Ok(hex(&bytes))
}

/// Where the token lives: in the installation's home, like the rest of its state (one server per
/// home, one token per home).
pub fn installation_token_path() -> Result<PathBuf, Error> {
    Ok(crate::trust::base()?.join("api-token"))
}

/// Gets or creates the installation's persistent token ([`installation_token_path`]), with 600
/// permissions.
pub fn installation_token() -> Result<String, Error> {
    token_in(installation_token_path()?)
}

fn token_in(path: PathBuf) -> Result<String, Error> {
    if path.is_file() {
        let content = orquesta_core::file::read_text(&path)
            .require()
            .map_err(|e| Error::InstallationUnreadable {
                path: path.clone(),
                source: e.in_io(),
            })?;
        let token = content.trim().to_string();
        if !token.is_empty() {
            // A token that cannot be left owner-only is not used (a symlink to someone else's file) (8s).
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|source| {
                Error::InstallationNotSaved {
                    path: path.clone(),
                    source,
                }
            })?;
            return Ok(token);
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::InstallationNotSaved {
            path: path.clone(),
            source,
        })?;
    }

    let token = generate_token()?;
    save_token(&path, &token)?;
    Ok(token)
}

/// Writes the token to `path` with owner-only permissions.
fn save_token(path: &Path, token: &str) -> Result<(), Error> {
    orquesta_core::file::write_private(path, token).map_err(|e| Error::InstallationNotSaved {
        path: path.to_path_buf(),
        source: e.in_io(),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use orquesta_core::{Discard, Discardable};

    #[test]
    fn token_keeps_owner_permissions_and_no_temps() {
        let dir = std::env::temp_dir().join(format!("orquesta-token-{}", std::process::id()));
        fs::remove_dir_all(&dir).ignore(Discard::Cleanup);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("api-token");
        // An empty file with open permissions: the token has to end up at 0600.
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        save_token(&path, "secret").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "secret");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["api-token"], "temporary files were left behind");
        fs::remove_dir_all(&dir).ignore(Discard::Cleanup);
    }

    /// If the token cannot be left with owner-only permissions (a symlink to someone else's file), it
    /// is not used: before, that file's contents were returned as the token (8s).
    #[test]
    fn token_that_cannot_be_kept_private_is_not_used() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("api-token");
        std::os::unix::fs::symlink("/etc/passwd", &path).unwrap();
        let r = token_in(path);
        assert!(
            orquesta_core::Discardable::discard(r.as_ref(), orquesta_core::Discard::NotTheShape)
                .is_none(),
            "used a token that could not be kept private"
        );
    }
}
