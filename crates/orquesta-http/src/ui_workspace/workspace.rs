//! The workspaces opened in the installation: listing them, opening them, closing them and building
//! the view of one. The server has none of its own: each request names its own by id
//! (`tareas/r11-12b2b-entidades.md`).

use super::{Answer, Request};
use crate::actions;
use crate::error::R;
use crate::server::Server;
use orquesta_core::{Discard, Discardable};
use orquesta_engine::workspace;
use orquesta_env::catalog;
use orquesta_presentation::view;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, ts_rs::TS)]
#[ts(rename = "Workspace")]
pub struct WorkspaceWithOperations {
    /// The workspace id in the catalog: its view and its new projects are requested with it.
    pub id: String,
    #[serde(flatten)]
    pub workspace: view::Workspace,
    pub operations: Vec<view::Operation>,
}

/// A row of `GET /api/workspaces`.
#[derive(Serialize, ts_rs::TS)]
pub struct OpenedWorkspace {
    pub id: String,
    pub root: String,
    /// The manifest name; empty if it cannot be read (`error` says so).
    pub name: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The response of `POST /api/workspaces`.
#[derive(Serialize, ts_rs::TS)]
pub struct NewOpenedWorkspace {
    pub id: String,
    /// The projects that could not be registered: the workspace opens anyway and the view marks them.
    pub notices: Vec<String>,
    /// The single-use link to enter the workspace. Only for whoever talks through the owner's socket
    /// (the person's CLI): over TCP there is already a session.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
}

/// The folder of the open workspace `wid`.
pub(super) fn root_of(wid: &str) -> R<PathBuf> {
    catalog::find(wid)?.map(|a| a.root).ok_or_else(|| {
        crate::error::server::Error::WorkspaceNotOpen {
            workspace: wid.to_string(),
        }
        .into()
    })
}

pub(super) fn workspace_with_actions(
    server: &Server,
    wid: &str,
    locale: orquesta_core::Locale,
) -> R<WorkspaceWithOperations> {
    Ok(WorkspaceWithOperations {
        id: wid.to_string(),
        workspace: cached(server, wid, &root_of(wid)?, locale)?,
        operations: actions::operations(server, locale),
    })
}

/// The cache holds one view per workspace and language: the titles and reasons it carries are text.
fn cache_key(wid: &str, locale: orquesta_core::Locale) -> String {
    format!("{wid}|{}", locale.tag())
}

fn cached(
    server: &Server,
    wid: &str,
    root: &Path,
    locale: orquesta_core::Locale,
) -> R<view::Workspace> {
    let signature = workspace::signature(root);
    let key = cache_key(wid, locale);
    if let Some(c) = server.workspace_cache.lock().discard(Discard::Accessory)
        && let Some((f, v)) = c.get(&key)
        && *f == signature
    {
        return Ok(v.clone());
    }
    let v = view::workspace::view(root, locale).map_err(|e| {
        crate::error::views::Error::EngineView {
            source: Box::new(e.into()),
        }
    })?;
    if let Some(mut c) = server.workspace_cache.lock().discard(Discard::Accessory) {
        c.insert(key, (signature, v.clone()));
    }
    Ok(v)
}

pub(super) fn list() -> Answer {
    match catalog::list_open() {
        Ok(a) => Answer::json(
            a.into_iter()
                .map(|a| {
                    let (name, error) = match workspace::read(&a.root) {
                        Ok(m) => (m.name, None),
                        Err(e) => (String::new(), Some(e.to_string())),
                    };
                    OpenedWorkspace {
                        id: a.id,
                        root: a.root.display().to_string(),
                        name,
                        error,
                    }
                })
                .collect::<Vec<_>>(),
        ),
        Err(e) => Answer::from(crate::error::Error::from(e)),
    }
}

/// Opens (or reopens) a workspace: adds it to the catalog and registers its projects, so a project
/// that was added to the manifest by hand becomes addressable.
pub(super) fn open(server: &Server, p: &Request) -> Answer {
    match open_in_catalog(server, p) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

fn open_in_catalog(server: &Server, p: &Request) -> R<NewOpenedWorkspace> {
    let body: crate::dto::OpenWorkspaceBody =
        super::body(&p.body, crate::error::actions::Body::Workspace)?;
    let path = PathBuf::from(body.path.trim());
    if server.require_token && !super::files::inside_roots(server, &path) {
        return Err(crate::error::server::Error::PathOutsideRoots {
            path: path.display().to_string(),
        }
        .into());
    }
    if !orquesta_core::paths::Project::new(&path)
        .workspace()
        .is_file()
    {
        return Err(crate::error::server::Error::NotAWorkspace {
            path: path.display().to_string(),
        }
        .into());
    }
    workspace::read(&path).map_err(orquesta_engine::Error::from)?;
    let opened = catalog::open(&path)?;
    let notices = orquesta_owner::owner::open_workspace(&opened.root);
    let login = if p.via_socket && !server.require_token {
        let link = server
            .sessions
            .new_link()
            .map_err(crate::error::auth::Error::Token)?;
        Some(super::entry_link(server, &link, &opened.id))
    } else {
        None
    };
    Ok(NewOpenedWorkspace {
        id: opened.id,
        notices,
        login,
    })
}

/// Proposes `workspace.yaml` from the git repos under a folder, or with `create` writes it. It never
/// replaces a manifest, and what it writes is the one file a person asked for.
pub(super) fn init(server: &Server, p: &Request) -> Answer {
    match init_manifest(server, p) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

fn init_manifest(server: &Server, p: &Request) -> R<crate::dto::InitializedWorkspace> {
    let body: crate::dto::InitWorkspaceBody =
        super::body(&p.body, crate::error::actions::Body::Workspace)?;
    let path = PathBuf::from(body.path.trim());
    if server.require_token && !super::files::inside_roots(server, &path) {
        return Err(crate::error::server::Error::PathOutsideRoots {
            path: path.display().to_string(),
        }
        .into());
    }
    let name = body.name.as_deref();
    let exists = !body.create
        && orquesta_core::paths::Project::new(&path)
            .workspace()
            .is_file();
    let manifest = if exists {
        workspace::read(&path).map_err(orquesta_engine::Error::from)?
    } else if body.create {
        workspace::init(&path, name)
            .map_err(orquesta_engine::Error::from)?
            .0
    } else {
        workspace::propose(&path, name).map_err(orquesta_engine::Error::from)?
    };
    Ok(crate::dto::InitializedWorkspace {
        text: workspace::to_text(&manifest).map_err(orquesta_engine::Error::from)?,
        projects: manifest
            .projects
            .iter()
            .map(|p| (p.id.clone(), p.name.clone(), p.root.clone()))
            .collect(),
        name: manifest.name,
        written: body.create,
        exists,
    })
}

/// Closing removes it from the catalog; it does not touch the manifest or the projects.
pub(super) fn close(server: &Server, wid: &str) -> Answer {
    match catalog::close(wid) {
        Ok(true) => {
            if let Some(mut c) = server.workspace_cache.lock().discard(Discard::Accessory) {
                for locale in orquesta_core::Locale::ALL {
                    c.remove(&cache_key(wid, locale));
                }
            }
            Answer::json(view::Ok { ok: true })
        }
        Ok(false) => Answer::from(crate::error::server::Error::WorkspaceNotOpen {
            workspace: wid.to_string(),
        }),
        Err(e) => Answer::from(crate::error::Error::from(e)),
    }
}
