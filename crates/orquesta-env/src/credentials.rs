//! The installation's credential store: `<home>/credentials/<harness>/`, where the home is
//! `ORQUESTA_HOME` (or `$XDG_DATA_HOME/orquesta`, or `~/.local/share/orquesta`); directory 0700 and
//! files 0600. orquesta does not read the machine's credentials (`~/.claude`, opencode's `auth.json`,
//! the keyring): each installation has its own, so the laptop and a server use different subscriptions.
//! An environment variable beats the store, for CI and for an agent that launches orquesta with its own
//! token.
//! No value is printed: not whole, not its length, not a prefix.

use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where a credential came from, so that `orquesta providers` says which one is in use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Origin {
    Environment,
    Store,
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Origin::Environment => "environment",
            Origin::Store => "store",
        })
    }
}

/// Where the operator's config lives. Credentials no longer live here: see [`store`].
pub fn dir() -> R<PathBuf> {
    Ok(crate::home::home()?.join(".config/orquesta"))
}

/// The root of this installation's credential store: inside its home (`ORQUESTA_HOME`), like the
/// rest of what belongs to the installation.
pub fn store() -> R<PathBuf> {
    Ok(orquesta_core::state::base()
        .ok_or(crate::Error::HomeUndefined)?
        .join("credentials"))
}

/// A harness's directory inside the store.
pub fn dir_of(harness: &str) -> R<PathBuf> {
    Ok(store()?.join(harness))
}

/// The value of the variable `variable`, or if it is not set, the contents of the file `path` in the store.
pub fn find(variable: &str, path: &Path) -> R<Option<(String, Origin)>> {
    find_with(std::env::var(variable).discard(Discard::Accessory), path)
}

fn find_with(environment: Option<String>, path: &Path) -> R<Option<(String, Origin)>> {
    if let Some(v) = environment.filter(|v| !v.is_empty()) {
        return Ok(Some((v, Origin::Environment)));
    }
    Ok(read(path)?.map(|v| (v, Origin::Store)))
}

/// Like ssh with its keys: if another user could read the credential file, it is no longer yours alone.
pub fn require_private(path: &Path, md: &fs::Metadata) -> R<()> {
    let mode = md.mode() & 0o777;
    if mode & 0o077 != 0 {
        return Err(Error::CredentialPermissions {
            path: path.to_path_buf(),
            mode,
        });
    }
    Ok(())
}

/// The contents of a store file, without spaces on the sides; `None` if it is missing or empty.
pub fn read(path: &Path) -> R<Option<String>> {
    let md = match fs::metadata(path) {
        Ok(md) => md,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Error::Core(orquesta_core::Error::Io {
                path: path.to_path_buf(),
                source,
            }));
        }
    };
    require_private(path, &md)?;
    let text = orquesta_core::file::read_text(path).require()?;
    Ok(Some(text.trim().to_string()).filter(|v| !v.is_empty()))
}

/// Creates the directory (and its parents) with 0700.
pub fn create_dir(dir: &Path) -> R<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|source| Error::WriteAtPath {
            path: dir.to_path_buf(),
            source,
        })
}

/// Saves a one-line value. It is written to a temporary file created 0600 and renamed: the token
/// never stays in a file with other permissions, nor half-written.
pub fn save(path: &Path, value: &str) -> R<()> {
    if value.is_empty() || value.contains(['\n', '\r']) {
        return Err(Error::InvalidCredentialValue {
            key: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        });
    }
    let dir = path.parent().ok_or_else(|| Error::NoDirectory {
        path: path.to_path_buf(),
    })?;
    create_dir(dir)?;
    orquesta_core::file::write_private(path, &format!("{value}\n")).map_err(Error::from)
}

/// Reads a line from the terminal without showing it. The read is done by an `sh` with a `trap`: if a
/// Ctrl-C arrives while pasting, the signal reaches the whole group and the `trap` turns the echo back on
/// before exiting, without adding dependencies. The value travels through the pipe, never as an argument.
const READ_NO_ECHO: &str = r#"trap 'stty echo </dev/tty' EXIT; trap 'exit 130' INT TERM; stty -echo </dev/tty; IFS= read -r t </dev/tty; printf '%s' "$t""#;

pub fn read_no_echo(question: &str) -> R<String> {
    use std::io::Write;
    #[expect(clippy::disallowed_methods, reason = "/dev/tty is not a state file")]
    let mut tty = fs::OpenOptions::new()
        .write(true)
        .open("/dev/tty")
        .map_err(|source| Error::Tty { source })?;
    tty.write_all(question.as_bytes())
        .map_err(|source| Error::Tty { source })?;
    let output = Command::new("sh")
        .args(["-c", READ_NO_ECHO])
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|source| Error::ShNotRunnable { source })?;
    tty.write_all(b"\n").ignore(Discard::Accessory); // ignored: a failure writing the line break does not change the result of the read
    if !output.status.success() {
        return Err(Error::TokenReadCut {
            state: output.status,
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn environment_beats_store() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("claude/token");
        save(&r, "from-store").unwrap();
        assert_eq!(
            find_with(None, &r).unwrap(),
            Some(("from-store".into(), Origin::Store))
        );
        assert_eq!(
            find_with(Some("from-env".into()), &r).unwrap(),
            Some(("from-env".into(), Origin::Environment))
        );
        // An empty variable is a variable that is not set: it does not cover the store.
        assert_eq!(
            find_with(Some(String::new()), &r).unwrap(),
            Some(("from-store".into(), Origin::Store))
        );
        assert_eq!(
            find_with(None, &d.path().join("does-not-exist")).unwrap(),
            None
        );
    }

    #[test]
    fn file_others_can_read_is_not_read() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("token");
        save(&r, "from-store").unwrap();
        fs::set_permissions(&r, fs::Permissions::from_mode(0o644)).unwrap();
        let e = find_with(None, &r).unwrap_err();
        assert!(
            e.to_string().contains(&r.display().to_string())
                && e.to_string().contains("644")
                && e.to_string().contains("chmod 600"),
            "{e}"
        );
        assert!(
            !e.to_string().contains("from-store"),
            "the error carries the value"
        );
        // If the variable is set, the file is not needed and is not looked at.
        assert!(find_with(Some("x".into()), &r).is_ok());
    }

    #[test]
    fn save_leaves_0700_dir_and_0600_file() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("orquesta/credentials/claude/token");
        save(&r, "old").unwrap();
        fs::set_permissions(&r, fs::Permissions::from_mode(0o644)).unwrap();
        save(&r, "new").unwrap();
        assert_eq!(fs::read_to_string(&r).unwrap(), "new\n");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&r), 0o600);
        assert_eq!(mode(r.parent().unwrap()), 0o700);
        assert!(save(&r, "").is_err(), "an empty value is not saved");
        assert!(
            save(&r, "a\nb").is_err(),
            "a value with newlines is not saved"
        );
    }
}
