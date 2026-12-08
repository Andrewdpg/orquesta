//! Catalog of deliverable structure templates: the format and the text operations. Finding and
//! writing the files on disk is `orquesta-env`'s job. Here only `name`, `phase` and `confirmed` are
//! read: validating the whole structure is `structure`'s job.

use crate::Error;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The order of the variants is that of the offer: the project takes precedence over the global one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Project,
    Global,
}

impl Place {
    pub fn text(self) -> &'static str {
        match self {
            Place::Project => "project",
            Place::Global => "global",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    pub name: String,
    /// Optional label from the catalog; it does not filter the offer.
    pub phase: Option<String>,
    pub path: PathBuf,
    pub place: Place,
    /// Used and approved in a second project (`orquesta templates confirm`).
    pub confirmed: bool,
}

use crate::roles::valid_name;

fn fields(text: &str, path: &Path) -> Result<BTreeMap<String, Value>, Error> {
    serde_saphyr::from_str(text).map_err(|source| Error::YamlTemplate {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

/// The name is the file's; if the YAML carries another one, it is rejected so that there are never
/// two answers. Without `confirmed` it counts as unconfirmed: it is the safe side for one written by hand.
pub fn from_text(text: &str, path: &Path, place: Place) -> Result<Offered, Error> {
    let c = fields(text, path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    match c.get("name") {
        None => {}
        Some(Value::String(n)) if *n == name => {}
        Some(other) => {
            return Err(Error::TemplateNameMismatch {
                path: path.to_path_buf(),
                name,
                found: other.to_string(),
            });
        }
    }
    let phase = match c.get("phase") {
        None => None,
        Some(Value::String(f)) => Some(f.clone()),
        Some(other) => {
            return Err(Error::TemplatePhaseNotText {
                path: path.to_path_buf(),
                found: other.to_string(),
            });
        }
    };
    let confirmed = match c.get("confirmed") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(other) => {
            return Err(Error::TemplateConfirmedNotBool {
                path: path.to_path_buf(),
                found: other.to_string(),
            });
        }
    };
    Ok(Offered {
        name,
        phase,
        path: path.to_path_buf(),
        place,
        confirmed,
    })
}

/// The template as the author receives it: without `diagrams`, since the author does not write the
/// validators (`structure::read` rejects that section), and without `phase` or `confirmed`, which
/// belong to the catalog and not to the structure.
pub fn for_author(text: &str) -> String {
    let mut outside = false;
    let mut s = String::new();
    for l in text.lines() {
        if !l.starts_with([' ', '\t']) && !l.is_empty() {
            outside = l.starts_with("diagrams:")
                || l.starts_with("confirmed:")
                || l.starts_with("phase:");
        }
        if !outside {
            s.push_str(l);
            s.push('\n');
        }
    }
    s
}

/// Sets `clave: valor` on the top-level line of that key, or appends it at the end. The text is
/// edited instead of reserialized so that comments, order and format stay as they were.
// ponytail: if the key had a multi-line value (`name: >`), its continuation lines stay behind and
// the YAML breaks; `write` reads it back and rejects it.
pub fn put(text: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}:");
    let mut inserted = false;
    let mut output: String = text
        .lines()
        .map(|l| {
            if !inserted && l.starts_with(&prefix) {
                inserted = true;
                format!("{prefix} {value}\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    if !inserted {
        output += &format!("{prefix} {value}\n");
    }
    output
}

/// Validates the name of a new template or one to be confirmed.
pub fn validate_name(name: &str) -> Result<(), Error> {
    if valid_name(name) {
        Ok(())
    } else {
        Err(Error::InvalidTemplateName {
            name: name.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_replaces_top_level_key_not_nested_ones() {
        let t = "a:\n  confirmed: false\nconfirmed: false\n";
        assert_eq!(
            put(t, "confirmed", "true"),
            "a:\n  confirmed: false\nconfirmed: true\n"
        );
        assert_eq!(
            put("phase: x", "confirmed", "false"),
            "phase: x\nconfirmed: false\n"
        );
    }

    #[test]
    fn author_receives_template_without_validators_or_state() {
        let t = "name: p\nphase: design\nconfirmed: true\ndiagrams:\n  mermaid: { mode: embedded, validate: x }\n\ntypes:\n  A:\n    diagrams: is not the section\n";
        assert_eq!(
            for_author(t),
            "name: p\ntypes:\n  A:\n    diagrams: is not the section\n"
        );
    }
}
