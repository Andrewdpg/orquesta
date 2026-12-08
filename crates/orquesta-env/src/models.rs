//! Reads `.orquesta/policy.yaml`. The policy and its pure rules belong to the domain.

use crate::Error;
use orquesta_domain::harness::Harness;
use orquesta_domain::models::{MODEL_ROLES, Policy, RoleModel};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    models: Option<Models>,
    /// The section the container uses for the subagents. It is not interpreted here, but it is accepted
    /// so that one same file can have both policies without one invalidating the other.
    #[serde(default)]
    #[serde(rename = "subagents")]
    _subagents: Option<serde::de::IgnoredAny>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Models {
    #[serde(default)]
    by_default: Option<String>,
    #[serde(default)]
    allowed: Vec<String>,
    #[serde(default)]
    require_confirmation: Vec<String>,
    #[serde(default)]
    allow_mixing: bool,
    #[serde(default)]
    by_role: BTreeMap<String, RawRole>,
}

/// `revision: modelo` o `revision: {arnes: agy, modelo: x}`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawRole {
    Model(String),
    With {
        #[serde(default)]
        harness: Option<Harness>,
        model: String,
    },
}

pub fn read(root: &Path) -> Policy {
    let path = orquesta_core::paths::Project::new(root).policy();
    let file = path.exists().then(|| {
        format!(
            "{}/{}",
            orquesta_core::paths::DIR,
            orquesta_core::paths::POLICY
        )
    });
    let text = match orquesta_core::file::read_text(&path).if_exists() {
        Ok(Some(t)) => t,
        Ok(None) => return Policy::default(),
        Err(e) => {
            return Policy {
                file,
                error: Some(e.to_string()),
                ..Default::default()
            };
        }
    };
    parse(file, &path, &text)
}

fn parse(file: Option<String>, path: &Path, text: &str) -> Policy {
    let raw: Raw = match serde_saphyr::from_str(text) {
        Ok(c) => c,
        Err(e) => {
            return Policy {
                file,
                error: Some(format!("{}: {e}", path.display())),
                ..Default::default()
            };
        }
    };
    let Some(m) = raw.models else {
        return Policy {
            file,
            ..Default::default()
        };
    };
    let mut p = Policy {
        file,
        by_default: m
            .by_default
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        allowed: clean(m.allowed),
        require_confirmation: clean(m.require_confirmation),
        allow_mixing: m.allow_mixing,
        by_role: BTreeMap::new(),
        error: None,
    };
    for (role, raw) in m.by_role {
        let (harness, model) = match raw {
            RawRole::Model(model) => (None, model),
            RawRole::With { harness, model } => (harness, model),
        };
        let model = model.trim().to_string();
        if !MODEL_ROLES.contains(&role.as_str()) {
            p.error = Some(format!(
                "`models.by_role.{role}` is not a role: use {}",
                MODEL_ROLES.join(" or ")
            ));
        } else if model.is_empty() || model.chars().count() > 200 {
            p.error = Some(format!("`models.by_role.{role}` needs a valid model"));
        } else {
            p.by_role.insert(role, RoleModel { harness, model });
        }
    }
    if p.by_default
        .as_ref()
        .is_some_and(|s| s.chars().count() > 200)
    {
        p.error = Some("`models.by_default` is too long".into());
    }
    if p.allowed.iter().any(|m| m.chars().count() > 200)
        || p.require_confirmation
            .iter()
            .any(|m| m.chars().count() > 200)
    {
        p.error = Some("a policy model is too long".into());
    }
    p
}

/// What the person edits in the policy: the `models` section. The rest of the file (`subagents`, comments
/// outside that section) stays as it was.
pub struct Edit {
    pub by_default: Option<String>,
    pub allowed: Vec<String>,
    pub require_confirmation: Vec<String>,
    pub allow_mixing: bool,
    pub by_role: BTreeMap<String, RoleModel>,
}

/// Replaces the `models` section of `.orquesta/policy.yaml` and returns the policy as it reads back.
/// What would not read back (an unknown role, an empty or very long model) is refused and the file is
/// left as it was.
pub fn write(root: &Path, edit: &Edit) -> Result<Policy, String> {
    let path = orquesta_core::paths::Project::new(root).policy();
    let old = orquesta_core::file::read_text(&path)
        .if_exists()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    // A JSON string or flow collection is valid YAML. Serializing these cannot fail; the error is
    // propagated anyway rather than dropped.
    let json = |v: &[String]| serde_json::to_string(v).map_err(|e| e.to_string());
    let mut section = String::from("models:\n");
    if let Some(d) = edit.by_default.as_deref().filter(|d| !d.trim().is_empty()) {
        section.push_str(&format!("  by_default: {}\n", serde_json::Value::from(d)));
    }
    section.push_str(&format!("  allowed: {}\n", json(&edit.allowed)?));
    section.push_str(&format!(
        "  require_confirmation: {}\n",
        json(&edit.require_confirmation)?
    ));
    section.push_str(&format!("  allow_mixing: {}\n", edit.allow_mixing));
    if !edit.by_role.is_empty() {
        section.push_str("  by_role:\n");
        for (role, r) in &edit.by_role {
            let harness = match r.harness {
                Some(h) => format!(
                    "harness: {}, ",
                    serde_json::to_string(&h).map_err(|e| e.to_string())?
                ),
                None => String::new(),
            };
            let model = serde_json::Value::from(r.model.as_str());
            section.push_str(&format!("    {role}: {{{harness}model: {model}}}\n"));
        }
    }
    // Drop the old `models:` block: from its line to the next top-level key.
    let mut kept = String::new();
    let mut skipping = false;
    for line in old.lines() {
        let top = line
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && c != '#');
        if top {
            skipping = line.starts_with("models:");
        }
        if !skipping {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    let text = format!("{kept}{section}");
    let rel = Some(format!(
        "{}/{}",
        orquesta_core::paths::DIR,
        orquesta_core::paths::POLICY
    ));
    let policy = parse(rel, &path, &text);
    if let Some(e) = policy.error {
        return Err(e);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    orquesta_core::file::write_atomic(&path, &text).map_err(|e| e.to_string())?;
    Ok(policy)
}

fn clean(v: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in v {
        let m = m.trim().to_string();
        if !m.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
            out.push(m);
        }
    }
    out
}

/// The project's subagent policy, in `.orquesta/policy.yaml`: the default model and the cap on how
/// many run at once. An unknown field is an error, so nothing is silently ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subagents {
    pub model: Option<String>,
    pub parallel: Option<usize>,
}

pub fn subagents(root: &Path) -> Result<Option<Subagents>, Error> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Raw {
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        parallel: Option<usize>,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Policy {
        subagents: Option<Raw>,
        /// The model policy lives in the same file; it is not interpreted here.
        #[serde(default)]
        #[serde(rename = "models")]
        _models: Option<serde::de::IgnoredAny>,
    }
    let p = orquesta_core::paths::Project::new(root).policy();
    // A file that exists but cannot be read is not ignored: the cap would silently switch off.
    let Some(policy) = orquesta_core::file::read_yaml::<Policy>(&p).if_exists()? else {
        return Ok(None);
    };
    let Some(s) = policy.subagents else {
        return Ok(None);
    };
    if s.parallel == Some(0) {
        return Err(Error::InvalidParallel { path: p });
    }
    if s.model.is_none() && s.parallel.is_none() {
        return Ok(None);
    }
    Ok(Some(Subagents {
        model: s.model,
        parallel: s.parallel,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_policy_and_subagent_policy_coexist() {
        let d = tempfile::tempdir().unwrap();
        let o = d.path().join(".orquesta");
        fs::create_dir_all(&o).unwrap();
        fs::write(
            o.join("policy.yaml"),
            "models:\n  allowed: [sonnet]\nsubagents:\n  model: haiku\n  parallel: 2\n",
        )
        .unwrap();
        let s = subagents(d.path()).unwrap().unwrap();
        assert_eq!(s.model.as_deref(), Some("haiku"));
        assert_eq!(s.parallel, Some(2));
    }

    #[test]
    fn write_replaces_models_and_keeps_the_rest_of_the_file() {
        let d = tempfile::tempdir().unwrap();
        let o = d.path().join(".orquesta");
        std::fs::create_dir_all(&o).unwrap();
        std::fs::write(
            o.join("policy.yaml"),
            "subagents:\n  x: 1\nmodels:\n  allowed: [old]\n  allow_mixing: true\n",
        )
        .unwrap();
        let mut by_role = BTreeMap::new();
        by_role.insert(
            "review".to_string(),
            RoleModel {
                harness: Some(Harness::Agy),
                model: "fuerte".into(),
            },
        );
        let edit = Edit {
            by_default: Some("sonnet".into()),
            allowed: vec!["sonnet".into(), "fuerte".into()],
            require_confirmation: vec!["fuerte".into()],
            allow_mixing: false,
            by_role,
        };
        let p = write(d.path(), &edit).unwrap();
        assert_eq!(p.allowed, ["sonnet", "fuerte"]);
        assert!(!p.allow_mixing);
        let text = std::fs::read_to_string(o.join("policy.yaml")).unwrap();
        assert!(text.contains("subagents:\n  x: 1\n"));
        assert!(!text.contains("old"));
        assert_eq!(read(d.path()).for_role("review").unwrap().model, "fuerte");
        // What would not read back is refused and the file stays.
        let bad = Edit {
            by_role: BTreeMap::from([(
                "author".to_string(),
                RoleModel {
                    harness: None,
                    model: "x".into(),
                },
            )]),
            ..edit
        };
        assert!(write(d.path(), &bad).is_err());
        assert_eq!(
            std::fs::read_to_string(o.join("policy.yaml")).unwrap(),
            text
        );
    }

    #[test]
    fn per_role_accepts_model_or_harness_and_model_rejects_other_roles() {
        let d = tempfile::tempdir().unwrap();
        let o = d.path().join(".orquesta");
        std::fs::create_dir_all(&o).unwrap();
        std::fs::write(
            o.join("policy.yaml"),
            "models:\n  by_role:\n    review: {harness: agy, model: fuerte}\n    fix: barato\n",
        )
        .unwrap();
        let p = read(d.path());
        assert_eq!(p.error, None);
        assert_eq!(
            p.for_role("review"),
            Some(&RoleModel {
                harness: Some(Harness::Agy),
                model: "fuerte".into()
            })
        );
        assert_eq!(p.for_role("fix").map(|r| r.model.as_str()), Some("barato"));
        std::fs::write(
            o.join("policy.yaml"),
            "models:\n  by_role:\n    author: x\n",
        )
        .unwrap();
        assert!(read(d.path()).error.unwrap().contains("is not a role"));
    }
    use std::fs;

    #[test]
    fn file_shares_models_and_subagents() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::write(
            d.path().join(".orquesta/policy.yaml"),
            "subagents:\n  parallel: 2\nmodels:\n  by_default: sonnet\n  allowed: [sonnet]\n  require_confirmation: [opus]\n",
        )
        .unwrap();
        let p = read(d.path());
        assert!(p.error.is_none(), "{p:?}");
        assert_eq!(p.by_default.as_deref(), Some("sonnet"));
        assert_eq!(p.allowed, vec!["sonnet"]);
        assert!(p.require_confirmation.contains(&"opus".to_string()));
    }

    #[test]
    fn file_without_models_does_not_break_detail() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::write(
            d.path().join(".orquesta/policy.yaml"),
            "subagents:\n  parallel: 2\n",
        )
        .unwrap();
        let p = read(d.path());
        assert!(p.error.is_none(), "{p:?}");
        assert!(p.allowed.is_empty());
    }
}
