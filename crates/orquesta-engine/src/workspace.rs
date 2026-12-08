//! The workspace: an explicit manifest of projects and releases. It does not scan the disk, except
//! `init`, which looks once for git repos to propose a manifest when a person asks for it.
//!
//! The engine is still per project; this module is the manifest registry. The view that joins the
//! projects lives in `orquesta-presentation` and reads the same models as `state`, `pending` and
//! `activity`, so the UI does not reimplement rules.

pub mod error;
pub use error::{Error, IdKind, R};
mod init;
pub use init::{init, propose, to_text};
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    pub projects: Vec<DeclaredProject>,
    /// Folders and files outside the projects that every job of every project of this workspace may read
    /// (the system's shared instructions, a vault, a verifier). Absolute, `~/…` or relative to this folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub releases: Vec<DeclaredRelease>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredProject {
    pub id: String,
    pub name: String,
    pub root: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredRelease {
    pub name: String,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub gates: Vec<DeclaredGate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredGate {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub done: bool,
}

/// The workspace manifest. The path is that of the directory that contains it.
pub fn read(root: &Path) -> R<Manifest> {
    let p = Project::new(root).workspace();
    let text = orquesta_core::file::read_text(&p).require()?;
    let m: Manifest = serde_saphyr::from_str(&text).map_err(|source| {
        crate::workspace::error::Error::MalformedWorkspace {
            path: p.clone(),
            source: Box::new(source),
        }
    })?;
    validate(&m)?;
    Ok(m)
}

fn validate(m: &Manifest) -> R<()> {
    if m.name.trim().is_empty() {
        return Err(crate::workspace::error::Error::WorkspaceWithoutName);
    }
    if m.projects.is_empty() {
        return Err(crate::workspace::error::Error::WorkspaceWithoutProjects);
    }
    let mut ids = HashSet::new();
    for p in &m.projects {
        verify_id(IdKind::Project, &p.id)?;
        if !ids.insert(p.id.as_str()) {
            return Err(crate::workspace::error::Error::RepeatedProject { id: p.id.clone() });
        }
        if p.name.trim().is_empty() {
            return Err(crate::workspace::error::Error::ProjectNeedsName { id: p.id.clone() });
        }
        if p.root.trim().is_empty() {
            return Err(crate::workspace::error::Error::ProjectNeedsRoot { id: p.id.clone() });
        }
    }
    let mut releases = HashSet::new();
    for r in &m.releases {
        if r.name.trim().is_empty() {
            return Err(crate::workspace::error::Error::ReleaseWithoutName);
        }
        if !releases.insert(r.name.as_str()) {
            return Err(crate::workspace::error::Error::RepeatedRelease {
                name: r.name.clone(),
            });
        }
        for p in &r.projects {
            if !ids.contains(p.as_str()) {
                return Err(crate::workspace::error::Error::ReleaseUnknownProject {
                    name: r.name.clone(),
                    project: p.clone(),
                });
            }
        }
        let mut gates = HashSet::new();
        for c in &r.gates {
            verify_id(IdKind::Gate, &c.id)?;
            if !gates.insert(c.id.as_str()) {
                return Err(crate::workspace::error::Error::ReleaseRepeatedGate {
                    name: r.name.clone(),
                    gate: c.id.clone(),
                });
            }
            if c.name.trim().is_empty() {
                return Err(crate::workspace::error::Error::GateWithoutName { id: c.id.clone() });
            }
        }
    }
    Ok(())
}

fn verify_id(kind: IdKind, id: &str) -> R<()> {
    if id.is_empty() {
        return Err(crate::workspace::error::Error::NoId { kind });
    }
    if !orquesta_domain::ids::valid_workspace_id(id) {
        return Err(crate::workspace::error::Error::IdWithCharacters {
            kind,
            id: id.to_string(),
        });
    }
    Ok(())
}

/// The workspace root, canonicalized if possible: that is how it is shown and how projects are resolved from it.
pub fn base(root: &Path) -> PathBuf {
    root.canonicalize()
        .discard(Discard::Accessory)
        .unwrap_or_else(|| root.to_path_buf())
}

/// Relative to the manifest's directory, absolute, or `~/…`.
pub fn resolve(root: &Path, declared: &str) -> R<PathBuf> {
    let s = declared.trim();
    if s.is_empty() {
        return Err(crate::workspace::error::Error::EmptyProjectPath);
    }
    let p = if s == "~" {
        orquesta_env::home::home()?
    } else if let Some(rest) = s.strip_prefix("~/") {
        orquesta_env::home::home()?.join(rest)
    } else {
        PathBuf::from(s)
    };
    let p = if p.is_absolute() {
        p
    } else {
        base(root).join(p)
    };
    Ok(fs::canonicalize(&p)
        .discard(Discard::Accessory)
        .unwrap_or(p))
}

/// The root of a declared project and whether it is a folder that exists. The view shows the path
/// even if it is missing, so existence travels separately instead of being an error.
pub fn resolve_with_existence(root: &Path, declared: &str) -> R<(PathBuf, bool)> {
    let path = resolve(root, declared)?;
    let exists = path.is_dir();
    Ok((path, exists))
}

/// If the root has a `workspace.yaml` but is not the root of any declared project, the job will not
/// appear in the workspace UI. It is a notice: an unreadable manifest does not prevent creating the job.
pub fn outside_project_notice(root: &Path) -> Option<String> {
    let m = read(root).discard(Discard::View)?;
    let own = fs::canonicalize(root)
        .discard(Discard::Accessory)
        .unwrap_or_else(|| root.to_path_buf());
    let declared = m.projects.iter().any(|p| {
        resolve(root, &p.root)
            .discard(Discard::View)
            .is_some_and(|r| r == own)
    });
    (!declared).then(|| {
        format!(
            "notice: `{}` is not a project declared in `{}`; the work does not belong to any project of the workspace and will not be shown in the workspace UI",
            root.display(),
            Project::new(root).workspace().display()
        )
    })
}

/// A readable id from the name (`Api Gateway` -> `api-gateway`, `project` if nothing is left) that is not
/// `taken`: a repeated one gets a `-2`, `-3`... suffix. One rule for `create_project` and `init`.
pub(crate) fn unique_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let slug = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-");
    let base = if slug.is_empty() {
        "project".to_string()
    } else {
        slug
    };
    let mut id = base.clone();
    for n in 2.. {
        if !taken(&id) {
            break;
        }
        id = format!("{base}-{n}");
    }
    id
}

/// The workspace manifest taken to change it. While it lives, no other process or thread reads it to
/// write it: reading, changing and saving `workspace.yaml` is a single section.
pub(crate) struct WorkspaceSection {
    root: PathBuf,
    _lock: fs::File,
}

impl WorkspaceSection {
    pub(crate) fn open(root: &Path) -> R<Self> {
        Ok(Self {
            root: root.to_path_buf(),
            _lock: orquesta_core::file::dir_lock(root)?,
        })
    }
}

/// Saves the workspace manifest of the section: there is no way to write it without holding it.
fn save_manifest(s: &WorkspaceSection, m: &Manifest) -> R<()> {
    let p = Project::new(&s.root).workspace();
    let text = serde_saphyr::to_string(m).map_err(|source| {
        crate::workspace::error::Error::WorkspaceNotSerialized {
            path: p.clone(),
            source: Box::new(source),
        }
    })?;
    Ok(orquesta_core::file::write_atomic(&p, &text)?)
}

/// Creates or registers a project and adds it to the manifest. Without `path`, the folder is created
/// inside the workspace with the generated id. With `path`, that folder is used; if it already exists,
/// it is registered without deleting anything. `.orquesta/` is created if missing.
/// Adds the project to the manifest. Returns its id in the workspace and its folder.
pub(crate) fn create_project(root: &Path, name: &str, path: Option<&str>) -> R<(String, PathBuf)> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::workspace::error::Error::ProjectNameEmpty);
    }
    let section = WorkspaceSection::open(root)?;
    let mut m = read(root)?;
    let id = unique_id(name, |id| m.projects.iter().any(|p| p.id == id));
    let target = match path.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => resolve(root, r)?,
        None => base(root).join(&id),
    };
    if target.exists() && !target.is_dir() {
        return Err(crate::workspace::error::Error::PathNotDir {
            path: target.clone(),
        });
    }
    fs::create_dir_all(&target).map_err(|source| crate::workspace::error::Error::CannotCreate {
        path: target.clone(),
        source,
    })?;
    let orquesta = Project::new(&target).orquesta();
    fs::create_dir_all(&orquesta).map_err(|source| {
        crate::workspace::error::Error::CannotCreate {
            path: orquesta.clone(),
            source,
        }
    })?;
    let absolute = fs::canonicalize(&target)
        .discard(Discard::Accessory)
        .unwrap_or(target);
    if m.projects.iter().any(|p| {
        resolve(root, &p.root)
            .discard(Discard::Accessory)
            .and_then(|x| x.canonicalize().discard(Discard::Accessory))
            .as_ref()
            == Some(&absolute)
    }) {
        return Err(crate::workspace::error::Error::DirAlreadyRegistered {
            path: absolute.clone(),
        });
    }
    let declared = absolute
        .strip_prefix(base(root))
        .map(|p| {
            if p.as_os_str().is_empty() {
                ".".to_string()
            } else {
                format!("./{}", p.display())
            }
        })
        .discard(Discard::View)
        .unwrap_or_else(|| absolute.display().to_string());
    m.projects.push(DeclaredProject {
        id: id.clone(),
        name: name.to_string(),
        root: declared,
        archived: false,
    });
    save_manifest(&section, &m)?;
    Ok((id, absolute))
}

/// The stable id with which the API addresses the project at `path`, without writing anything, and
/// the other folder if the registry says that id lives there: then this one is an unseparated copy.
pub fn stable_id(path: &Path) -> (String, Option<PathBuf>) {
    let id = orquesta_env::project::key(path);
    let copy_of = orquesta_env::project::path_of(&id).filter(|other| *other != base(path));
    (id, copy_of)
}

/// When the project at `path` is a linked git worktree: its main project (the id if this installation
/// knows it, otherwise the main repo's path) and its branch (`None` when detached). For the view only.
pub fn worktree_of(path: &Path) -> Option<(String, Option<String>)> {
    let w = orquesta_env::git::worktree(path)
        .discard(Discard::View)
        .flatten()?;
    let of = orquesta_env::project::registered_id(&w.main)
        .unwrap_or_else(|| w.main.display().to_string());
    Some((of, w.branch))
}

/// The manifest's project that lives at `path`: what belongs to the workspace (archiving, the name
/// the workspace gave it) is still named by its local id.
pub fn declared_in<'m>(root: &Path, m: &'m Manifest, path: &Path) -> Option<&'m DeclaredProject> {
    let path = base(path);
    m.projects.iter().find(|p| {
        resolve(root, &p.root)
            .discard(Discard::Accessory)
            .is_some_and(|r| base(&r) == path)
    })
}

/// The open workspaces (the installation's catalog) whose manifest declares the project at `path`.
/// One whose manifest cannot be read declares nothing.
pub fn declaring(path: &Path) -> R<Vec<PathBuf>> {
    Ok(orquesta_env::catalog::list_open()?
        .into_iter()
        .map(|w| w.root)
        .filter(|ws| {
            read(ws)
                .discard(Discard::View)
                .is_some_and(|m| declared_in(ws, &m, path).is_some())
        })
        .collect())
}

/// What a workspace's `context` names, resolved: the paths that exist, canonical, in the manifest's order. A
/// path that does not exist is an error naming it, because a step would fail on it with less to go on.
pub fn context_paths(root: &Path, m: &Manifest) -> R<Vec<PathBuf>> {
    m.context
        .iter()
        .map(|c| {
            let p = resolve(root, c)?;
            fs::canonicalize(&p).map_err(|source| Error::ContextNotFound {
                context: c.clone(),
                workspace: Project::new(root).workspace(),
                source,
            })
        })
        .collect()
}

/// Archives a project: it disappears from navigation and the count, but its folder and its
/// `.orquesta/` stay intact. There is no destructive delete from the UI.
pub(crate) fn archive_project(root: &Path, id: &str) -> R<()> {
    let section = WorkspaceSection::open(root)?;
    let mut m = read(root)?;
    let p =
        m.projects.iter_mut().find(|p| p.id == id).ok_or_else(|| {
            crate::workspace::error::Error::ProjectNotFound { id: id.to_string() }
        })?;
    p.archived = true;
    save_manifest(&section, &m)
}

#[cfg(test)]
fn unarchive_project(root: &Path, id: &str) -> R<()> {
    let section = WorkspaceSection::open(root)?;
    let mut m = read(root)?;
    let p =
        m.projects.iter_mut().find(|p| p.id == id).ok_or_else(|| {
            crate::workspace::error::Error::ProjectNotFound { id: id.to_string() }
        })?;
    p.archived = false;
    save_manifest(&section, &m)
}

/// Cheap signature to cache the UI's response: the manifest plus each project's `.orquesta/`.
/// A project that does not exist contributes nothing; the manifest still changes if it is fixed.
pub fn signature(root: &Path) -> u128 {
    let mut max = mtime(&Project::new(root).workspace());
    if let Some(m) = read(root).discard(Discard::View) {
        for p in m.projects {
            if let Some(r) = resolve(root, &p.root).discard(Discard::View) {
                max = max.max(project_signature(&r));
            }
        }
    }
    max
}

/// Signature of a project: the newest mtime of its `.orquesta/` (the configuration) and of its state
/// folder, which lives outside the project (one `stat` per file, without opening anything). It
/// includes the logs on purpose: a job's detail shows the progress they are read for.
pub fn project_signature(root: &Path) -> u128 {
    let state = orquesta_core::state::from_project(root).map_or(0, |d| max_mtime(&d));
    max_mtime(&Project::new(root).orquesta()).max(state)
}

fn mtime(p: &Path) -> u128 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .discard(Discard::View)
        .and_then(|t| t.duration_since(UNIX_EPOCH).discard(Discard::Accessory))
        .map_or(0, |d| d.as_nanos())
}

fn max_mtime(dir: &Path) -> u128 {
    let mut max = mtime(dir);
    let Some(Some(rd)) = orquesta_core::file::list(dir)
        .if_exists()
        .discard(Discard::View)
    else {
        return max;
    };
    for e in rd {
        let p = e.path();
        let Some(md) = e.metadata().discard(Discard::View) else {
            continue;
        };
        if md.is_dir() {
            max = max.max(max_mtime(&p));
        } else {
            max = max.max(mtime(&p));
        }
    }
    max
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = orquesta_core::paths::WORKSPACE;

    #[test]
    fn resolves_relative_absolute_and_home_paths() {
        let d = tempfile::tempdir().unwrap();
        let rel = resolve(d.path(), "payments").unwrap();
        assert_eq!(rel, d.path().canonicalize().unwrap().join("payments"));
        let abs = d.path().join("abs");
        assert_eq!(resolve(d.path(), abs.to_str().unwrap()).unwrap(), abs);
        let home = orquesta_env::home::home().ok();
        if let Some(h) = home {
            assert_eq!(resolve(d.path(), "~/acme").unwrap(), h.join("acme"));
        }
    }

    #[test]
    fn warns_if_root_is_not_a_workspace_project() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let payments = root.join("payments");
        fs::create_dir_all(&payments).unwrap();
        fs::write(
            root.join(MANIFEST),
            "name: W\nprojects:\n  - {id: payments, name: Payments, root: payments}\n",
        )
        .unwrap();
        // The workspace root is not a declared project: the job would not be seen in the UI.
        let notice = outside_project_notice(&root).unwrap();
        assert!(
            notice.contains("will not be shown in the workspace UI"),
            "{notice}"
        );
        // A subdirectory without its own manifest does not warn: the workspace does not apply from there.
        assert!(outside_project_notice(&payments).is_none());
        // If the manifest declares the root itself with a non-trivial path, it does not warn either.
        let declared = format!(
            "name: W\nprojects:\n  - {{id: main, name: Main, root: '{}'}}\n",
            root.display()
        );
        fs::write(root.join(MANIFEST), declared).unwrap();
        assert!(outside_project_notice(&root).is_none());
        // And a relative one that resolves to the same root also counts.
        fs::write(
            payments.join(MANIFEST),
            "name: W\nprojects:\n  - {id: payments, name: Payments, root: ../payments}\n",
        )
        .unwrap();
        assert!(outside_project_notice(&payments).is_none());
    }

    #[test]
    fn rejects_repeated_ids_and_unknown_releases() {
        let repeated =
            "name: W\nprojects:\n  - {id: a, name: A, root: a}\n  - {id: a, name: B, root: b}\n";
        let m: Manifest = serde_saphyr::from_str(repeated).unwrap();
        assert!(
            validate(&m)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("repeated")
        );

        let unknown = "name: W\nprojects:\n  - {id: a, name: A, root: a}\nreleases:\n  - {name: R, projects: [b]}\n";
        let m: Manifest = serde_saphyr::from_str(unknown).unwrap();
        assert!(
            validate(&m)
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("unknown project")
        );
    }

    #[test]
    fn creates_projects_without_asking_for_id_and_does_not_break_manifest() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().join("base");
        fs::create_dir_all(&base).unwrap();
        fs::write(
            d.path().join(MANIFEST),
            "name: W\nprojects:\n  - {id: base, name: Base, root: ./base}\n",
        )
        .unwrap();
        let (id, _) = create_project(d.path(), "New Shop", None).unwrap();
        assert_eq!(id, "new-shop");
        assert!(d.path().join("new-shop/.orquesta").is_dir());
        let m = read(d.path()).unwrap();
        assert_eq!(m.projects.len(), 2);
        assert_eq!(m.projects[1].name, "New Shop");
        assert_eq!(m.projects[1].root, "./new-shop");
        archive_project(d.path(), &id).unwrap();
        let m = read(d.path()).unwrap();
        assert!(
            m.projects
                .iter()
                .find(|p| p.id == "new-shop")
                .unwrap()
                .archived
        );
        unarchive_project(d.path(), &id).unwrap();
        let m = read(d.path()).unwrap();
        assert!(
            !m.projects
                .iter()
                .find(|p| p.id == "new-shop")
                .unwrap()
                .archived
        );
        let (id2, _) = create_project(d.path(), "New Shop", None).unwrap();
        assert_eq!(id2, "new-shop-2");
        let external = tempfile::tempdir().unwrap();
        let (id3, _) = create_project(
            d.path(),
            "External",
            Some(external.path().to_str().unwrap()),
        )
        .unwrap();
        assert_eq!(id3, "external");
        assert!(external.path().join(".orquesta").is_dir());
    }

    #[test]
    fn creating_projects_at_once_loses_none() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("base")).unwrap();
        fs::write(
            d.path().join(MANIFEST),
            "name: W\nprojects:\n  - {id: base, name: Base, root: ./base}\n",
        )
        .unwrap();
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let root = d.path().to_path_buf();
                std::thread::spawn(move || {
                    for j in 0..4 {
                        create_project(&root, &format!("P{i}x{j}"), None).unwrap();
                    }
                })
            })
            .collect();
        for h in threads {
            h.join().unwrap();
        }
        assert_eq!(read(d.path()).unwrap().projects.len(), 33);
    }

    #[test]
    fn an_unknown_key_is_not_ignored() {
        let text = "name: W\nprojects:\n  - {id: a, name: A, root: a, extra: yes}\n";
        assert!(serde_saphyr::from_str::<Manifest>(text).is_err());
    }

    #[test]
    fn save_manifest_keeps_error_message_of_destination() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::new(d.path()).workspace();
        // A directory in the file's place makes the rename fail, not the write of the temporary file.
        fs::create_dir_all(&p).unwrap();
        let m = Manifest {
            context: Vec::new(),
            name: "ACME".into(),
            root: None,
            projects: Vec::new(),
            releases: Vec::new(),
        };
        let e = save_manifest(&WorkspaceSection::open(d.path()).unwrap(), &m).unwrap_err();
        assert!(e.to_string().starts_with(&p.display().to_string()), "{e}");
        assert!(
            fs::read_dir(p.parent().unwrap())
                .unwrap()
                .flatten()
                .all(|x| !x.file_name().to_string_lossy().ends_with(".tmp")),
            "a temporary file was left behind"
        );
    }
}
