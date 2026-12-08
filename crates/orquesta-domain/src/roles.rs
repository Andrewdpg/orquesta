//! Catalog of roles: files in the Claude Code agent format (frontmatter with `name`, `description`,
//! `tools` and `model`, and the prompt in the body). The format and the catalog already read live
//! here; finding the files on disk is `orquesta-env`'s job.

use crate::Error;
use orquesta_core::{Discard, Discardable};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Frontmatter fields that are translated into `--agents`, plus `reason`, which belongs to orquesta
/// and does not reach Claude. The rest does not enter the container.
const KNOWN: &[&str] = &["name", "description", "tools", "model", "color", "reason"];

#[derive(Debug, Clone, PartialEq)]
pub struct Role {
    pub name: String,
    pub description: String,
    pub prompt: String,
    pub tools: Vec<String>,
    pub model: Option<String>,
    /// Fields it carried that are not applied (MCP, memory, hooks…): a notice is given on import.
    pub ignored: Vec<String>,
    /// The incident that justified creating the role. Those written by hand or imported earlier do
    /// not carry it.
    pub reason: Option<String>,
    pub path: PathBuf,
}

impl Role {
    /// Parses the text of a role. The path is only used in the messages and is stored as it is.
    pub fn from_text(text: &str, path: &Path) -> Result<Role, Error> {
        let rest = text
            .strip_prefix("---\n")
            .ok_or_else(|| Error::RoleWithoutFrontmatter {
                path: path.to_path_buf(),
            })?;
        let (fm, body) =
            rest.split_once("\n---")
                .ok_or_else(|| Error::RoleFrontmatterUnclosed {
                    path: path.to_path_buf(),
                })?;
        let fields: BTreeMap<String, Value> =
            serde_saphyr::from_str(fm).map_err(|source| Error::MalformedFrontmatterRole {
                path: path.to_path_buf(),
                source: Box::new(source),
            })?;
        let text_of = |k: &str| fields.get(k).and_then(Value::as_str).map(str::to_string);
        let name = text_of("name").ok_or_else(|| Error::RoleWithoutName {
            path: path.to_path_buf(),
        })?;
        if !valid_name(&name) {
            return Err(Error::InvalidRoleName {
                path: path.to_path_buf(),
                name,
            });
        }
        let description = text_of("description").ok_or_else(|| Error::RoleWithoutDescription {
            path: path.to_path_buf(),
        })?;
        // `tools` comes as "Read, Write" or as a list.
        let tools = match fields.get("tools") {
            Some(Value::String(s)) => s
                .split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect(),
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => vec![],
        };
        Ok(Role {
            name,
            description,
            prompt: body.trim_start_matches('\n').trim().to_string(),
            tools,
            model: text_of("model").filter(|m| m != "inherit"),
            ignored: fields
                .keys()
                .filter(|k| !KNOWN.contains(&k.as_str()))
                .cloned()
                .collect(),
            reason: text_of("reason"),
            path: path.to_path_buf(),
        })
    }
}

/// A name that works as a file name in a catalog (roles and templates).
pub(crate) fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The roles already read, with the error of each broken file in the place where it appeared. The
/// effective catalog is the global one and then the project's, which overwrites by name.
#[derive(Debug, Default)]
pub struct RoleCatalog {
    entries: Vec<Result<Role, Error>>,
}

impl RoleCatalog {
    pub fn from_entries(entries: Vec<Result<Role, Error>>) -> Self {
        let mut by_name: BTreeMap<String, Result<Role, Error>> = BTreeMap::new();
        let mut errors = Vec::new();
        for r in entries {
            match r {
                Ok(role) => {
                    by_name.insert(role.name.clone(), Ok(role));
                }
                Err(e) => errors.push(Err(e)),
            }
        }
        Self {
            entries: by_name.into_values().chain(errors).collect(),
        }
    }

    pub fn entries(&self) -> &[Result<Role, Error>] {
        &self.entries
    }

    pub fn roles(&self) -> impl Iterator<Item = &Role> {
        self.entries
            .iter()
            .filter_map(|r| r.as_ref().discard(Discard::NotTheShape))
    }

    pub fn names(&self) -> Vec<String> {
        self.roles().map(|r| r.name.clone()).collect()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.roles().any(|r| r.name == name)
    }
}

/// The JSON that `claude --agents` receives.
pub fn agents_json(roles: &[Role]) -> String {
    // The order is the one the previous JSON object produced with `BTreeMap`: alphabetical. So the
    // bytes that `claude --agents` receives are the same as before.
    #[derive(Serialize)]
    struct Agent<'a> {
        description: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<&'a str>,
        prompt: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        tools: Option<&'a Vec<String>>,
    }
    let mut m: BTreeMap<&str, Agent> = BTreeMap::new();
    for r in roles {
        m.insert(
            r.name.as_str(),
            Agent {
                description: &r.description,
                prompt: &r.prompt,
                tools: (!r.tools.is_empty()).then_some(&r.tools),
                model: r.model.as_deref(),
            },
        );
    }
    serde_json::to_string(&m).expect("un mapa de textos siempre se serializa")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(file: &str, text: &str) -> Result<Role, Error> {
        Role::from_text(text, &Path::new("/roles").join(file))
    }

    #[test]
    fn reads_claude_code_agent_format() {
        let r = from(
            "qa.md",
            "---\nname: qa\ndescription: \"Finds untested cases\"\ntools: Read, Grep\nmodel: inherit\ncolor: green\nmemory: project\n---\n\nYou are QA.\n",
        )
        .unwrap();
        assert_eq!(r.name, "qa");
        assert_eq!(r.tools, vec!["Read", "Grep"]);
        assert_eq!(r.model, None, "inherit is omitted");
        assert_eq!(r.prompt, "You are QA.");
        assert_eq!(r.ignored, vec!["memory"]);
        assert_eq!(r.reason, None);
    }

    #[test]
    fn reason_is_read_but_does_not_reach_claude() {
        let r = from(
            "qa.md",
            "---\nname: qa\ndescription: x\nreason: \"forgot: the edges\"\n---\nYou are QA.\n",
        )
        .unwrap();
        assert_eq!(r.reason.as_deref(), Some("forgot: the edges"));
        assert!(r.ignored.is_empty(), "{:?}", r.ignored);
        assert!(!agents_json(&[r]).contains("reason"));
    }

    #[test]
    fn rejects_roles_without_name_or_with_name_unusable_as_file() {
        assert!(
            from("a.md", "---\ndescription: x\n---\nhello\n")
                .discard(Discard::NotTheShape)
                .is_none()
        );
        assert!(
            from("b.md", "---\nname: ../x\ndescription: x\n---\nhello\n")
                .discard(Discard::NotTheShape)
                .is_none()
        );
        assert!(
            from("c.md", "no frontmatter\n")
                .discard(Discard::NotTheShape)
                .is_none()
        );
    }

    #[test]
    fn agents_json_has_shape_claude_expects() {
        let r = Role {
            name: "poet".into(),
            description: "Writes".into(),
            prompt: "You are a poet.".into(),
            tools: vec!["Write".into()],
            model: Some("haiku".into()),
            ignored: vec![],
            reason: Some("it kept forgetting to rhyme".into()),
            path: PathBuf::new(),
        };
        assert_eq!(
            agents_json(&[r]),
            r#"{"poet":{"description":"Writes","model":"haiku","prompt":"You are a poet.","tools":["Write"]}}"#
        );
    }

    #[test]
    fn catalog_overwrites_by_name_and_keeps_errors() {
        let role = |name: &str, path: &str| {
            Ok(Role::from_text(
                &format!("---\nname: {name}\ndescription: d\n---\nprompt\n"),
                Path::new(path),
            )
            .unwrap())
        };
        let c = RoleCatalog::from_entries(vec![
            role("qa", "/global/qa.md"),
            Err(Error::RoleWithoutName {
                path: PathBuf::from("/global/roto.md"),
            }),
            role("qa", "/proyecto/qa.md"),
        ]);
        assert_eq!(c.names(), vec!["qa"]);
        assert_eq!(c.roles().next().unwrap().path, Path::new("/proyecto/qa.md"));
        assert_eq!(
            c.entries()
                .iter()
                .filter(|e| e.as_ref().discard(Discard::NotTheShape).is_none())
                .count(),
            1
        );
    }
}
