//! Reading and resolving the text of tasks and their `@file` references.

use std::path::{Path, PathBuf};

use crate::cases::error::Error;

/// Scope of reading a file referenced by `@`.
#[derive(Debug, Clone, Copy)]
pub enum ReadScope<'a> {
    /// Allows arbitrary paths (used by the CLI).
    Free,
    /// Restricts reading to the inside of the project root and checks limits (used by the UI).
    RestrictedToRoot(&'a Path),
}

/// Reads the content of a task; if it starts with `@`, reads the file according to the given scope.
pub fn read_task(scope: ReadScope<'_>, task: &str) -> crate::R<String> {
    let Some(path) = task.trim().strip_prefix('@') else {
        return Ok(task.to_string());
    };
    if path.trim().is_empty() {
        return Err(Error::TaskWithoutPath.into());
    }
    match scope {
        ReadScope::RestrictedToRoot(root) => {
            let base = orquesta_core::file::canonical(root)?;
            // The project is written by the agents: it is read relative to the root without following
            // symlinks, so `@docs/x.md -> ~/.ssh/id_rsa` does not leave the project (review 11, C1.14).
            use orquesta_core::file::agent::{self, Rejection};
            let p = base.join(path);
            let text = match agent::read_text(&base, path.trim(), agent::CAP).require() {
                Ok(t) => t,
                Err(e) => {
                    let source = e.in_io();
                    return Err(match agent::rejection(&source) {
                        Some(Rejection::Link | Rejection::LeavesBase) => {
                            Error::TaskOutsideProject.into()
                        }
                        _ => Error::CannotRead { path: p, source }.into(),
                    });
                }
            };
            super::validate_ui_length(&text)?;
            Ok(text)
        }
        ReadScope::Free => {
            let p = PathBuf::from(path);
            orquesta_core::file::read_text(&p)
                .require()
                .map_err(|e| Error::CannotRead {
                    path: p,
                    source: e.in_io(),
                })
                .map_err(Into::into)
        }
    }
}

/// A text as it arrived: the task of `new`, the request of `add_step` or the focus of `review`.
/// The UI sends the request and the case reads `@file` relative to the root; the CLI, which accepts
/// paths from anywhere and has its own error message, resolves it first and sends `Text`.
pub enum Task {
    Request(String),
    Text(String),
}

impl Task {
    pub fn resolve(self, root: &Path) -> crate::R<String> {
        match self {
            Self::Request(t) => read_task(ReadScope::RestrictedToRoot(root), &t),
            Self::Text(t) => Ok(t),
        }
    }

    /// Resolves the text and applies the rule of a task (`super::validate_task`), whether it comes from
    /// the CLI or the UI, written or read from `@file`.
    pub fn resolve_task(self, root: &Path) -> crate::R<String> {
        let text = self.resolve(root)?;
        super::validate_task(&text)?;
        Ok(text)
    }
}
