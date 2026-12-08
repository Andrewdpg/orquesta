//! Where a project's own templates live and how they are listed: the layer under `intents`, `chains` and
//! `templates`, so none of them needs the others to find a file.

use crate::R;
use orquesta_core::file::agent;
use std::path::{Path, PathBuf};

/// The kind of template. It names the folder and the loader that validates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Intent,
    Journey,
}

impl Kind {
    pub(crate) fn folder(self) -> &'static str {
        match self {
            Kind::Intent => "intents",
            Kind::Journey => "chains",
        }
    }

    /// Where the file goes, relative to the project.
    pub(crate) fn relative(self, name: &str) -> PathBuf {
        Path::new(orquesta_core::paths::DIR)
            .join(self.folder())
            .join(format!("{name}.yaml"))
    }
}

/// The text of the project's own template `name`, to edit it, or `None` if there is none or it is a
/// link or not a plain file (it is read without following links, like the lists do). An invalid one has
/// a text too: it is exactly the one a person opens to fix.
pub fn own_source(root: &Path, kind: Kind, name: &str) -> R<Option<String>> {
    if !orquesta_domain::ids::valid_slug(name) {
        return Ok(None);
    }
    match agent::read_text(root, kind.relative(name), agent::CAP).if_exists() {
        Ok(text) => Ok(text),
        Err(orquesta_core::Error::Io { source, .. }) if agent::rejection(&source).is_some() => {
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

/// The `*.yaml` files of a template folder as (name, path), by name; empty if the folder is not there.
/// The one lister of the two kinds: a name may not be a valid slug, and each loader says so.
pub(crate) fn own_files(dir: &Path) -> R<Vec<(String, PathBuf)>> {
    let mut found: Vec<(String, PathBuf)> = orquesta_core::file::list(dir)
        .if_exists()?
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "yaml"))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), p)))
        .collect();
    found.sort();
    Ok(found)
}
