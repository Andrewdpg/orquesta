//! The reading of the roles catalog from disk. The format and the catalog already read belong to the domain.

use crate::home::home;
use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::roles::{Role, RoleCatalog};
use std::fs;
use std::path::{Path, PathBuf};

pub fn read(path: &Path) -> Result<Role, Error> {
    Ok(read_domain(path)?)
}

fn read_domain(path: &Path) -> Result<Role, orquesta_domain::Error> {
    let text = orquesta_core::file::read_text(path).require()?;
    Role::from_text(&text, path)
}

/// The roles of a folder. That the folder does not exist is a catalog without roles; that it exists and
/// cannot be listed is an error. A broken file stays as an entry with its error.
fn from_dir(d: &Path) -> R<Vec<Result<Role, orquesta_domain::Error>>> {
    let mut paths: Vec<PathBuf> = orquesta_core::file::list(d)
        .if_exists()?
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    paths.sort();
    Ok(paths.iter().map(|p| read_domain(p)).collect())
}

pub fn global() -> R<PathBuf> {
    Ok(home()?.join(".config/orquesta/roles"))
}

pub fn from_project(root: &Path) -> PathBuf {
    orquesta_core::paths::Project::new(root).roles()
}

fn catalog_of(global: &Path, root: &Path) -> R<RoleCatalog> {
    let mut entries = from_dir(global)?;
    entries.extend(from_dir(&from_project(root))?);
    Ok(RoleCatalog::from_entries(entries))
}

/// The effective catalog: global and then project, which overrides by name. A broken file is reported
/// as an error instead of the whole catalog falling over.
pub fn catalog(root: &Path) -> R<RoleCatalog> {
    catalog_of(&global()?, root)
}

/// Agents the user already has: their own, the project's and those that their plugins bring.
// ponytail: OpenCode is missing (`~/.config/opencode/agent/`): its frontmatter has no `name` and `tools` is
// a map; add it when there are OpenCode agents to import.
pub fn available(root: &Path) -> R<Vec<Role>> {
    let home = home()?;
    let mut dirs = vec![home.join(".claude/agents"), root.join(".claude/agents")];
    let plugins = home.join(".claude/plugins/cache");
    // Plugins store each version in its folder: <marketplace>/<plugin>/<version>/agents/.
    // The available agents are suggestions to import: a folder that is not listed is skipped.
    let list = |d: &Path| {
        orquesta_core::file::list(d)
            .if_exists()
            .discard(Discard::Accessory)
            .flatten()
            .unwrap_or_default()
    };
    for m in list(&plugins) {
        for p in list(&m.path()) {
            let mut versions: Vec<PathBuf> = list(&p.path()).iter().map(|v| v.path()).collect();
            // ponytail: "the latest" by modification date; with unusual semantic versions it may not be the newest.
            versions.sort_by_key(|v| {
                fs::metadata(v)
                    .and_then(|m| m.modified())
                    .discard(Discard::Accessory)
            });
            if let Some(v) = versions.last() {
                dirs.push(v.join("agents"));
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    Ok(dirs
        .iter()
        .flat_map(|d| from_dir(d).discard(Discard::Accessory).unwrap_or_default())
        .filter_map(|r| r.discard(Discard::Accessory))
        .filter(|r| seen.insert(r.name.clone()))
        .collect())
}

/// Copies an available agent to the catalog with the incident that motivated it in the frontmatter: a role
/// enters only if a task was repeated and the same error had to be fixed. Returns where it ended up and
/// the fields that do not apply.
pub fn import(
    root: &Path,
    name: &str,
    to_project: bool,
    reason: &str,
) -> R<(PathBuf, Vec<String>)> {
    if reason.trim().is_empty() {
        return Err(Error::EmptyReason {
            name: name.to_string(),
        });
    }
    let role = available(root)?
        .into_iter()
        .find(|r| r.name == name)
        .ok_or_else(|| Error::AgentUnavailable {
            name: name.to_string(),
        })?;
    let target_dir = if to_project {
        from_project(root)
    } else {
        global()?
    };
    fs::create_dir_all(&target_dir).map_err(|source| Error::WriteAtPath {
        path: target_dir.clone(),
        source,
    })?;
    let target = target_dir.join(format!("{name}.md"));
    if target.exists() {
        return Err(Error::AgentAlreadyInCatalog {
            name: name.to_string(),
            target,
        });
    }
    if let Some(previous) = &role.reason {
        return Err(Error::AgentHasReason {
            path: role.path.clone(),
            previous: previous.clone(),
        });
    }
    let text = orquesta_core::file::read_text(&role.path).require()?;
    // `from_text` already validated that it starts with "---\n". A JSON string is a valid YAML scalar
    // between quotes, so `:`, quotes or line breaks in the reason do not break the frontmatter.
    let reason_yaml = serde_json::to_string(reason.trim()).expect("un texto siempre se serializa");
    let with_reason = format!("---\nreason: {reason_yaml}\n{}", &text[4..]);
    orquesta_core::file::write_atomic(&target, &with_reason).map_err(|e| {
        Error::Core(orquesta_core::Error::IoContext {
            context: format!("{} → {}", role.path.display(), target.display()),
            source: e.in_io(),
        })
    })?;
    Ok((target, role.ignored))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_reads_project_role_from_disk() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("project");
        let global = d.path().join("global");
        fs::create_dir_all(root.join(".orquesta/roles")).unwrap();
        fs::create_dir_all(&global).unwrap();
        fs::write(
            root.join(".orquesta/roles/qa.md"),
            "---\nname: qa\ndescription: d\n---\nYou are QA.\n",
        )
        .unwrap();
        let c = catalog_of(&global, &root).unwrap();
        assert!(c.contains("qa"));
        assert_eq!(c.names(), vec!["qa"]);
    }

    /// Runs `f` with `dir` without read permission (but with traversal permission) and restores it.
    fn without_read<T>(dir: &std::path::Path, f: impl FnOnce() -> T) -> T {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o300)).unwrap();
        let r = f();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        r
    }

    /// A roles folder that exists and cannot be listed is not an empty catalog (review 9, A3).
    #[test]
    fn unreadable_role_dir_is_error() {
        let d = tempfile::tempdir().unwrap();
        let roles = d.path().join(".orquesta/roles");
        fs::create_dir_all(&roles).unwrap();
        fs::write(
            roles.join("qa.md"),
            "---\nname: qa\ndescription: d\n---\nYou are QA.\n",
        )
        .unwrap();
        let r = without_read(&roles, || catalog(d.path()).map(|c| c.names().len()));
        assert!(r.is_err(), "it was read as {r:?}");
    }
}
