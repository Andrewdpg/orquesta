//! The paths of a combination: those of the project that a step writes or freezes, and those of the
//! outside context that it reads.

use crate::CombinationError;
use crate::error::R;
use std::path::{Component, Path, PathBuf};

/// Resolves the context paths against the project root. The real implementation lives in
/// `orquesta-env`; the tests use an in-memory fake.
pub trait ResolvePaths {
    fn root(&self) -> &Path;
    fn canonical(&self, path: &Path) -> std::io::Result<PathBuf>;
}

pub(crate) fn without_dot(r: &str) -> std::path::PathBuf {
    Path::new(r)
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect()
}

/// A plan's context is resolved like that of `new`: it has to exist and be outside the project, and
/// it is stored canonicalized so that the mount does not depend on the current directory.
pub(super) fn normalize_context(paths: &dyn ResolvePaths, values: &[String]) -> R<Vec<String>> {
    let raw = paths.root();
    let root = paths
        .canonical(raw)
        .map_err(|source| orquesta_core::Error::Io {
            path: raw.to_path_buf(),
            source,
        })?;
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        let p = Path::new(v);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        };
        let canon = paths.canonical(&abs).map_err(|source| {
            CombinationError::NonCanonicalContext {
                value: v.clone(),
                source,
            }
            .wrap()
        })?;
        if canon.starts_with(&root) {
            return Err(CombinationError::ContextInside { path: v.clone() }.into());
        }
        out.push(canon.to_string_lossy().into_owned());
    }
    Ok(out)
}

/// Relative, inside the project, and outside what belongs to the operator (`.orquesta`) or to git.
pub(super) fn project_path(path: &str) -> R<()> {
    let p = Path::new(path);
    let mut comps = p
        .components()
        .filter(|c| *c != Component::CurDir)
        .peekable();
    let first = comps
        .peek()
        .map(|c| c.as_os_str().to_string_lossy().to_string());
    let bad = path.is_empty()
        || p.is_absolute()
        || first.as_deref() == Some(orquesta_core::paths::DIR)
        || p.components()
            .any(|c| c == Component::ParentDir || c.as_os_str() == ".git");
    if bad {
        Err(CombinationError::InvalidProjectPath {
            path: path.to_string(),
        }
        .into())
    } else {
        Ok(())
    }
}
