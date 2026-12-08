//! The `docker build` context of the project's image.

use crate::Error;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// The `docker build` context of the project's image. It is never all of `.orquesta/`, which holds the
/// jobs (logs, prompts, outputs): all of that would travel to the daemon, and a `COPY . x` would put it
/// in the image (review 11, C1.9). It is `.orquesta/image/` if the project declares it (for what the
/// Dockerfile copies), and otherwise an empty folder that is deleted when done.
pub struct BuildContext {
    path: PathBuf,
    temporary: bool,
}

/// The folder the project's Dockerfile may copy in its build.
pub const IMAGE_CONTEXT: &str = "image";

impl BuildContext {
    pub fn of(root: &Path) -> Result<Self, Error> {
        let own = Project::new(root).orquesta().join(IMAGE_CONTEXT);
        if fs::symlink_metadata(&own)
            .discard(Discard::NotTheShape)
            .is_some_and(|m| m.is_dir())
        {
            return Ok(Self {
                path: own,
                temporary: false,
            });
        }
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("orquesta-build-{}-{n}", std::process::id()));
        fs::create_dir(&path).map_err(|source| Error::WriteAtPath {
            path: path.clone(),
            source,
        })?;
        Ok(Self {
            path,
            temporary: true,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// What the person accepts of the build context: one sorted line per entry (`f <path> <sha256>`,
/// `l <path> -> <target>`, `d <path>`), links never followed. `None` if the project has no
/// `.orquesta/image/`. A change of any byte changes the text, so it needs a new acceptance and
/// builds a new image.
pub fn manifest(root: &Path) -> Result<Option<String>, Error> {
    let own = Project::new(root).orquesta().join(IMAGE_CONTEXT);
    if !fs::symlink_metadata(&own)
        .discard(Discard::NotTheShape)
        .is_some_and(|m| m.is_dir())
    {
        return Ok(None);
    }
    let mut lines = Vec::new();
    walk(&own, Path::new(""), &mut lines)?;
    lines.sort();
    Ok(Some(lines.join("\n")))
}

fn walk(base: &Path, rel: &Path, lines: &mut Vec<String>) -> Result<(), Error> {
    for entry in orquesta_core::file::list(base.join(rel)).require()? {
        let rel = rel.join(entry.file_name());
        let path = base.join(&rel);
        let meta = fs::symlink_metadata(&path).map_err(|source| Error::Metadata {
            path: path.clone(),
            source,
        })?;
        let shown = rel.display();
        if meta.is_dir() {
            lines.push(format!("d {shown}"));
            walk(base, &rel, lines)?;
        } else if meta.file_type().is_symlink() {
            let target = fs::read_link(&path).map_err(|source| Error::Metadata {
                path: path.clone(),
                source,
            })?;
            lines.push(format!("l {shown} -> {}", target.display()));
        } else {
            let bytes = orquesta_core::file::read_bytes(&path).require()?;
            let hex: String = Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            lines.push(format!("f {shown} {hex}"));
        }
    }
    Ok(())
}

impl Drop for BuildContext {
    fn drop(&mut self) {
        if self.temporary {
            fs::remove_dir_all(&self.path).ignore(Discard::Cleanup); // ignored: an empty folder in /tmp
        }
    }
}
