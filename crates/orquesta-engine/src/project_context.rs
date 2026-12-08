//! The read-only context of a project: folders and files outside it that every job of the project may
//! read (a vault, the workspace's instructions, a verifier). The person keeps the list in the app's data
//! folder, not in the repo, because a path of this machine does not travel with the code.
//!
//! The list is applied where a step is assembled, so it reaches every job, planned or direct, and the
//! plan never has to carry it. Each path is validated like `--context`: it is resolved, canonical and
//! outside the project.

use crate::R;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use std::path::Path;

/// The paths of the project's context, as they were stored (already canonical); none if there is no list.
pub fn read(root: &Path) -> R<Vec<String>> {
    let path = Project::new(root).context_file();
    Ok(orquesta_core::file::read_text(&path)
        .if_exists()?
        .map(|text| {
            serde_saphyr::from_str::<Vec<String>>(&text).map_err(|source| {
                crate::Error::from(orquesta_env::error::Error::MalformedConfig {
                    path: path.clone(),
                    source: Box::new(source),
                })
            })
        })
        .transpose()?
        .unwrap_or_default())
}

/// Replaces the list. Every value is validated like `--context` (it exists, it is outside the project);
/// one that fails leaves the stored list as it was. Returns what was stored.
pub fn set(root: &Path, values: &[String]) -> R<Vec<String>> {
    let mut stored: Vec<String> = if values.is_empty() {
        Vec::new()
    } else {
        crate::job::normalize_context(root, Some(values))?
    };
    stored.sort();
    stored.dedup();
    let path = Project::new(root).context_file();
    if let Some(dir) = path.parent() {
        orquesta_core::io(std::fs::create_dir_all(dir), dir)?;
    }
    // A JSON string is a valid YAML one: no serializer to fail.
    let text: String = stored
        .iter()
        .map(|p| format!("- {}\n", serde_json::Value::String(p.clone())))
        .collect();
    orquesta_core::file::write_atomic(&path, &text)?;
    Ok(stored)
}

/// The context the open workspaces that declare this project give it (the union, if it is in several):
/// what is inside the project is left out, because the project already shows it.
pub fn from_workspaces(root: &Path) -> R<Vec<String>> {
    let own = std::fs::canonicalize(root)
        .discard(Discard::Accessory)
        .unwrap_or_else(|| root.to_path_buf());
    let mut out: Vec<String> = Vec::new();
    for ws in crate::workspace::declaring(root)? {
        let manifest = crate::workspace::read(&ws)?;
        for p in crate::workspace::context_paths(&ws, &manifest)? {
            let shown = p.to_string_lossy().into_owned();
            if !p.starts_with(&own) && !out.contains(&shown) {
                out.push(shown);
            }
        }
    }
    Ok(out)
}

/// What a step reads outside the project: its own `reads`, the project's context and the one its
/// workspaces give it, without repeats.
pub(crate) fn with_step(root: &Path, own: &[String]) -> R<Vec<String>> {
    let mut all: Vec<String> = own.to_vec();
    for p in read(root)?.into_iter().chain(from_workspaces(root)?) {
        if !all.contains(&p) {
            all.push(p);
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_list_is_validated_stored_and_added_to_each_step() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let file = outside.path().join("verify.py");
        fs::write(&file, "").unwrap();
        let file = file.canonicalize().unwrap().to_string_lossy().into_owned();

        assert_eq!(read(project.path()).unwrap(), Vec::<String>::new());
        let stored = set(project.path(), &[file.clone(), file.clone()]).unwrap();
        assert_eq!(stored, vec![file.clone()], "without repeats");
        assert_eq!(read(project.path()).unwrap(), stored);
        assert_eq!(
            with_step(project.path(), &["/own".into(), file.clone()]).unwrap(),
            vec!["/own".to_string(), file.clone()]
        );

        // Inside the project makes no sense, and a path that does not exist is refused; the list stays.
        let inside = project.path().join("docs");
        fs::create_dir_all(&inside).unwrap();
        assert!(set(project.path(), &[inside.to_string_lossy().into_owned()]).is_err());
        assert!(set(project.path(), &["/does/not/exist".into()]).is_err());
        assert_eq!(read(project.path()).unwrap(), stored);

        // An empty list clears it.
        assert!(set(project.path(), &[]).unwrap().is_empty());
        assert!(read(project.path()).unwrap().is_empty());
    }

    #[test]
    fn the_open_workspaces_that_declare_the_project_add_their_context() {
        let ws = tempfile::tempdir().unwrap();
        let project = ws.path().join("api");
        fs::create_dir_all(project.join("docs")).unwrap();
        fs::write(ws.path().join("AGENTS.md"), "x").unwrap();
        fs::write(
            ws.path().join("workspace.yaml"),
            "name: ACME\ncontext: [AGENTS.md, api/docs]\nprojects:\n  - {id: api, name: API, root: api}\n",
        )
        .unwrap();
        // Not open yet: it gives nothing.
        assert!(from_workspaces(&project).unwrap().is_empty());
        orquesta_env::catalog::open(ws.path()).unwrap();
        let agents = ws.path().join("AGENTS.md").canonicalize().unwrap();
        let agents = agents.to_string_lossy().into_owned();
        // What is inside the project is already visible: left out.
        assert_eq!(from_workspaces(&project).unwrap(), vec![agents.clone()]);
        assert_eq!(
            with_step(&project, &["/own".into()]).unwrap(),
            vec!["/own".to_string(), agents]
        );
        // A path that does not exist is an error that names it.
        fs::write(
            ws.path().join("workspace.yaml"),
            "name: ACME\ncontext: [gone.md]\nprojects:\n  - {id: api, name: API, root: api}\n",
        )
        .unwrap();
        let e = from_workspaces(&project).unwrap_err().to_string();
        assert!(e.contains("gone.md"), "{e}");
    }
}
