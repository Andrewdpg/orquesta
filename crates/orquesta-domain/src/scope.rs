//! The scope of a job: which project paths it works on (`inside`), which it must not touch
//! (`outside`) and which it may only read (`context`). It is part of the job contract: the plan is
//! validated against it and every step's prompt carries it. An empty scope means no limit.

use crate::CombinationError;
use crate::combination::Combination;
use crate::error::R;
use orquesta_core::paths::{self, is_output};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Scope {
    /// Project-relative prefixes the job works on. Empty: everything not excluded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inside: Vec<String>,
    /// Project-relative prefixes the job must not touch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<String>,
    /// Project-relative prefixes to read for context, never to write.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<String>,
    /// Grows with every change: a run records the one it ran under, so a later change shows which
    /// finished steps are now affected.
    #[serde(default)]
    pub revision: u32,
}

/// `path` is `prefix` or lives under it, by whole components (`src/a` covers `src/a/b`, not `src/ab`).
fn under(path: &Path, prefix: &str) -> bool {
    path.starts_with(prefix)
}

/// One path of a scope: relative, inside the project, no `..`, no `.git`; `./` and a trailing `/`
/// are dropped.
fn clean(raw: &str) -> R<String> {
    let p: std::path::PathBuf = Path::new(raw.trim())
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();
    let bad = p.as_os_str().is_empty()
        || p.is_absolute()
        || p.components()
            .any(|c| c == Component::ParentDir || c.as_os_str() == ".git");
    if bad {
        return Err(CombinationError::InvalidScopePath {
            path: raw.to_string(),
        }
        .into());
    }
    Ok(p.to_string_lossy().into_owned())
}

fn clean_all(values: &[String]) -> R<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for v in values.iter().filter(|v| !v.trim().is_empty()) {
        let c = clean(v)?;
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(out)
}

/// A step writes where orquesta puts its own output (`.orquesta-*`) or in its state directory
/// (`.orquesta/`): the scope never limits that.
// Why: this used to match the bare `.orquesta` prefix, which also exempted the state directory; that
// directory is orquesta's own, so the exemption stays, spelled out instead of a missing dash.
fn is_operator_dir(path: &str) -> bool {
    is_output(path) || Path::new(path).starts_with(paths::DIR)
}

impl Scope {
    /// Never set: nothing to save on disk.
    pub fn is_pristine(&self) -> bool {
        self.is_empty() && self.revision == 0
    }

    pub fn is_empty(&self) -> bool {
        self.inside.is_empty() && self.outside.is_empty() && self.context.is_empty()
    }

    /// The scope with these paths, validated. `revision` grows only if something changed.
    pub fn changed(&self, inside: &[String], outside: &[String], context: &[String]) -> R<Self> {
        let next = Self {
            inside: clean_all(inside)?,
            outside: clean_all(outside)?,
            context: clean_all(context)?,
            revision: self.revision,
        };
        Ok(if next == *self {
            next
        } else {
            Self {
                revision: self.revision + 1,
                ..next
            }
        })
    }

    /// Whether a step may write `path`. `outside` and `context` block; with `inside`, only what is
    /// under it (and orquesta's own directories) is allowed. A path under `inside` wins over a
    /// broader `context`.
    pub fn allows_write(&self, path: &str) -> bool {
        let p = Path::new(path);
        if is_operator_dir(path) {
            return true;
        }
        let in_inside = self.inside.iter().any(|i| under(p, i));
        if self.outside.iter().any(|o| under(p, o)) {
            return false;
        }
        if self.context.iter().any(|c| under(p, c)) && !in_inside {
            return false;
        }
        self.inside.is_empty() || in_inside
    }
}

/// `needle` occurs in `text` delimited by non-alphanumeric characters (or the ends of the text).
fn has_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, m)| {
        let before = text[..i].chars().next_back();
        let after = text[i + m.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

impl Scope {
    /// The `outside` path that one of `texts` mentions: the whole path, or its last segment when that
    /// has at least 4 characters, in both cases delimited as a word. The same idea as the adopt-scope
    /// offer, stricter because the engine acts on it without asking.
    // ponytail: plain substring matching, no semantics; a question about a module by a name that is
    // not in its path is not caught. Upgrade: let the proposer list the labels of each outside path.
    pub fn mentions_outside(&self, texts: &[&str]) -> Option<&str> {
        let texts: Vec<String> = texts.iter().map(|t| t.to_lowercase()).collect();
        self.outside.iter().map(String::as_str).find(|path| {
            let full = path.trim_end_matches('/').to_lowercase();
            let last = full.rsplit('/').next().unwrap_or_default();
            texts
                .iter()
                .any(|t| has_word(t, &full) || (last.chars().count() >= 4 && has_word(t, last)))
        })
    }
}

/// The first step's `writes` the scope does not allow, as an error naming the rule and the step.
pub fn check_plan(scope: &Scope, c: &Combination) -> R<()> {
    for s in c.steps() {
        for w in s.writes.as_deref().unwrap_or_default() {
            if !scope.allows_write(w.trim_end_matches('/')) {
                return Err(CombinationError::StepWritesOutsideScope {
                    step: s.name.clone(),
                    path: w.clone(),
                }
                .into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_paths_are_found_by_whole_path_or_by_a_long_last_segment() {
        let s = scope(&[], &["src/main/java/mobility", "web/ui"], &[]);
        assert_eq!(
            s.mentions_outside(&["Does `src/main/java/mobility` keep a cache?"]),
            Some("src/main/java/mobility")
        );
        assert_eq!(
            s.mentions_outside(&["", "what the Mobility module needs"]),
            Some("src/main/java/mobility")
        );
        assert_eq!(s.mentions_outside(&["mobilityx is not it"]), None);
        // `ui` is too short to match on its own, and also appears inside `build`.
        assert_eq!(s.mentions_outside(&["does the build use ui tests?"]), None);
        assert_eq!(s.mentions_outside(&["see web/ui"]), Some("web/ui"));
        assert_eq!(Scope::default().mentions_outside(&["anything"]), None);
    }

    fn scope(inside: &[&str], outside: &[&str], context: &[&str]) -> Scope {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        Scope::default()
            .changed(&v(inside), &v(outside), &v(context))
            .unwrap()
    }

    #[test]
    fn empty_scope_allows_everything() {
        assert!(Scope::default().allows_write("src/a.rs"));
    }

    #[test]
    fn inside_limits_by_component_and_keeps_operator_dirs() {
        let s = scope(&["src/becas"], &[], &[]);
        assert!(s.allows_write("src/becas/x.rs"));
        assert!(!s.allows_write("src/becas2/x.rs"));
        assert!(!s.allows_write("src/movilidad"));
        assert!(s.allows_write(".orquesta-review/step"));
    }

    #[test]
    fn outside_and_context_block_writes_but_inside_beats_context() {
        let s = scope(&["src/becas"], &["src/becas/legacy"], &["src"]);
        assert!(s.allows_write("src/becas/new.rs"));
        assert!(!s.allows_write("src/becas/legacy/old.rs"));
        assert!(!s.allows_write("src/other.rs"));
    }

    #[test]
    fn revision_grows_only_on_change() {
        let s = scope(&["a"], &[], &[]);
        assert_eq!(s.revision, 1);
        let same = s.changed(&["./a/".into()], &[], &[]).unwrap();
        assert_eq!(same.revision, 1);
        assert_eq!(s.changed(&["b".into()], &[], &[]).unwrap().revision, 2);
    }

    #[test]
    fn rejects_paths_that_escape_the_project() {
        for bad in ["/etc", "../x", "a/../b", ".git/hooks"] {
            let Err(_) = Scope::default().changed(&[bad.into()], &[], &[]) else {
                panic!("{bad} escapes the project and must be refused")
            };
        }
    }
}
