use super::actions::{
    accept_preparation, action, archive_job, archive_project, change_module, control, create_plan,
    create_project, create_worktree, edit_dependencies, edit_map, edit_models, edit_plan,
    save_preparation, set_context, set_policy,
};
use super::ask;
use super::auth;
use super::chains;
use super::docker;
use super::files::{available_models, dirs, job_diff, project_artifact, project_files};
use super::intents;
use super::jobs::{job_detail, project_subagent};
use super::projects::{
    LinkAction, link_action, outside_links, project_policy, project_preparation,
};
use super::providers;
use super::templates;
use super::workspace;
use super::{Answer, Request, page};
use crate::server::Server;
use std::sync::Arc;

#[derive(Default)]
struct Params {
    wid: String,
    pid: String,
    id: String,
    name: String,
}

type Handler = fn(&Arc<Server>, &Request, &Params) -> Answer;

/// What a row requires before running its handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    /// A read without side effects.
    FileRead,
    /// A read that launches a process or is costly: it requires the token even for a GET, so a page
    /// from another site cannot trigger it with an `<img>`.
    ReadWithToken,
    /// A write: write mode, origin and token.
    Write,
}

pub(super) struct Row {
    pub(super) method: &'static str,
    pub(super) pattern: &'static str,
    pub(super) access: Access,
    handler: Handler,
}

pub(super) const TABLE: &[Row] = &[
    row("GET", "", home_page, Access::FileRead),
    row("GET", "index.html", home_page, Access::FileRead),
    row("GET", "login", login, Access::FileRead),
    row(
        "GET",
        "favicon.ico",
        |_s, _p, _a| Answer::text(204, ""),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/workspaces",
        |_s, _p, _a| workspace::list(),
        Access::FileRead,
    ),
    row(
        "POST",
        "api/workspaces",
        |s, p, _a| workspace::open(s, p),
        Access::Write,
    ),
    row(
        "POST",
        "api/workspaces/init",
        |s, p, _a| workspace::init(s, p),
        Access::Write,
    ),
    row(
        "GET",
        "api/workspaces/{wid}",
        |s, p, a| match workspace::workspace_with_actions(s, &a.wid, p.locale()) {
            Ok(v) => Answer::json(v),
            Err(e) => Answer::from(e),
        },
        Access::FileRead,
    ),
    row(
        "DELETE",
        "api/workspaces/{wid}",
        |s, _p, a| workspace::close(s, &a.wid),
        Access::Write,
    ),
    row("GET", "api/dirs", |s, p, _a| dirs(s, p), Access::FileRead),
    row(
        "GET",
        "api/models",
        |_s, p, _a| available_models(p),
        Access::ReadWithToken,
    ),
    row(
        "GET",
        "api/projects/{pid}/preparation",
        |_s, _p, a| project_preparation(&a.pid),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/projects/{pid}/intents",
        |_s, p, a| intents::list(&a.pid, p.locale()),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/projects/{pid}/files",
        |_s, _p, a| project_files(&a.pid),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/projects/{pid}/jobs/{id}",
        |s, p, a| job_detail(s, &a.pid, &a.id, p),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/projects/{pid}/jobs/{id}/artifact",
        |_s, p, a| project_artifact(&a.pid, &a.id, p),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/projects/{pid}/jobs/{id}/diff",
        |_s, p, a| job_diff(&a.pid, &a.id, p),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/projects/{pid}/jobs/{id}/subagent/{name}",
        |_s, _p, a| project_subagent(&a.pid, &a.id, &a.name),
        Access::FileRead,
    ),
    row(
        "GET",
        "api/providers",
        |s, _p, _a| providers::list(s),
        Access::FileRead,
    ),
    row(
        "POST",
        "api/providers/{name}/connect",
        |s, p, a| providers::connect(s, p, &a.name),
        Access::Write,
    ),
    row(
        "POST",
        "api/providers/{name}/code",
        |s, p, a| providers::code(s, p, &a.name),
        Access::Write,
    ),
    row(
        "POST",
        "api/providers/{name}/disconnect",
        |s, _p, a| providers::disconnect(s, &a.name),
        Access::Write,
    ),
    row(
        "POST",
        "api/providers/{name}/test",
        |_s, _p, a| providers::probe(&a.name),
        Access::Write,
    ),
    row(
        "POST",
        "api/actions",
        |s, p, _a| action(s, p),
        Access::Write,
    ),
    row(
        "GET",
        "api/operations/{id}",
        |s, p, a| match crate::actions::operation(s, &a.id, p.locale()) {
            Some(o) => Answer::json(o),
            None => Answer::from(crate::error::Error::from(
                orquesta_owner::operation::Error::OperationNotFound {
                    operation: a.id.clone(),
                },
            )),
        },
        Access::FileRead,
    ),
    row(
        "POST",
        "api/operations/{id}/control",
        |s, p, a| control(s, p, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/jobs/{id}/models",
        |s, p, a| edit_models(s, p, &a.pid, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/jobs/{id}/map",
        |s, p, a| edit_map(s, p, &a.pid, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/jobs/{id}/dependencies",
        |s, p, a| edit_dependencies(s, p, &a.pid, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/jobs/{id}/plan",
        |s, p, a| edit_plan(s, p, &a.pid, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/jobs/{id}/module",
        |s, p, a| change_module(s, p, &a.pid, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/jobs/{id}/archive",
        |s, _p, a| archive_job(s, &a.pid, &a.id),
        Access::Write,
    ),
    row(
        "POST",
        "api/workspaces/{wid}/projects",
        |s, p, a| create_project(s, p, &a.wid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/worktrees",
        |s, p, a| create_worktree(s, p, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/ask",
        |s, p, a| ask::ask(s, p, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/templates",
        |_s, p, a| templates::save(p, &a.pid),
        Access::Write,
    ),
    row(
        "GET",
        "api/docker",
        |_s, _p, _a| docker::read(),
        Access::ReadWithToken,
    ),
    row(
        "POST",
        "api/docker/build",
        |_s, _p, _a| docker::build(),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/templates/delete",
        |_s, p, a| templates::delete(p, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/chains",
        |s, p, a| chains::create_chain(s, p, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/context",
        |s, p, a| set_context(s, p, &a.pid),
        Access::Write,
    ),
    row(
        "GET",
        "api/projects/{pid}/policy",
        |_s, _p, a| project_policy(&a.pid),
        Access::FileRead,
    ),
    row(
        "POST",
        "api/projects/{pid}/policy",
        |_s, p, a| set_policy(p, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/preparation",
        |s, p, a| save_preparation(s, p, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/preparation/accept",
        |s, _p, a| accept_preparation(s, &a.pid),
        Access::Write,
    ),
    row(
        "GET",
        "api/projects/{pid}/links",
        |_s, _p, a| outside_links(&a.pid),
        Access::FileRead,
    ),
    row(
        "POST",
        "api/projects/{pid}/links/allow",
        |s, p, a| link_action(s, p, &a.pid, LinkAction::Allow),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/links/replace",
        |s, p, a| link_action(s, p, &a.pid, LinkAction::Replace),
        Access::Write,
    ),
    row(
        "POST",
        "api/workspaces/{wid}/projects/{pid}/archive",
        |s, _p, a| archive_project(s, &a.wid, &a.pid),
        Access::Write,
    ),
    row(
        "POST",
        "api/projects/{pid}/plans",
        |s, p, a| create_plan(s, p, &a.pid),
        Access::Write,
    ),
];

const fn row(method: &'static str, pattern: &'static str, handler: Handler, access: Access) -> Row {
    Row {
        method,
        pattern,
        access,
        handler,
    }
}

/// The answer to a request; an error speaks the language of its `Accept-Language` (English by
/// default).
pub(super) fn handle(server: &Arc<Server>, p: &Request) -> Answer {
    dispatch(server, p).in_language(p.locale())
}

fn dispatch(server: &Arc<Server>, p: &Request) -> Answer {
    if !server.require_token && !auth::host_allowed(server, p) {
        return Answer::from(crate::error::auth::Error::HostNotAllowed);
    }
    let path = p.target.split('?').next().unwrap_or("/");
    let path = without_trailing_slash(path);
    let segments = segments(path);

    // `/api/*` always requires credentials: remotely, the token; on loopback, the session cookie that
    // the single-use link gives (or a token, for a client that knows it). Before, on loopback any
    // local process could read everything (review 11, C1.12).
    if segments.first() == Some(&"api") && !auth::authenticated(server, p) {
        return Answer::from(crate::error::auth::Error::Unauthenticated);
    }

    let mut methods: Vec<&'static str> = Vec::new();
    for row in TABLE {
        let Some(params) = matches_pattern(row.pattern, &segments) else {
            continue;
        };
        if row.method == p.method {
            match row.access {
                Access::FileRead => {}
                Access::ReadWithToken => {
                    if !auth::valid_token(server, p) {
                        return Answer::from(crate::error::auth::Error::MissingToken);
                    }
                }
                Access::Write => {
                    if let Some(e) = auth::write_permission(server, p) {
                        return Answer::from(e);
                    }
                }
            }
            return (row.handler)(server, p, &params);
        }
        if !methods.contains(&row.method) {
            methods.push(row.method);
        }
    }
    if methods.is_empty() {
        Answer::from(crate::error::auth::Error::NotFound)
    } else {
        Answer::from(crate::error::auth::Error::MethodNotAllowed {
            methods: methods.join(", "),
        })
    }
}

/// `/x/` is the same as `/x`: the trailing slash is what a client adds by accident. Empty segments
/// in the middle are not normalized and end in a 404.
fn without_trailing_slash(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() { "/" } else { trimmed }
}

fn segments(path: &str) -> Vec<&str> {
    path.strip_prefix('/').unwrap_or(path).split('/').collect()
}

fn matches_pattern(pattern: &str, segments: &[&str]) -> Option<Params> {
    let parts: Vec<&str> = pattern.split('/').collect();
    let mut params = Params::default();
    for (n, part) in parts.iter().enumerate() {
        let segment = segments.get(n)?;
        match *part {
            "{wid}" => params.wid = (*segment).to_string(),
            "{pid}" => params.pid = (*segment).to_string(),
            "{id}" => params.id = (*segment).to_string(),
            "{name}" => params.name = (*segment).to_string(),
            literal if literal == *segment => {}
            _ => return None,
        }
    }
    (parts.len() == segments.len()).then_some(params)
}

/// The page embeds the actions token only on loopback and only for a browser with a session; in
/// token mode it is empty. Without a session the page carries no data or token: it says how to get in.
fn home_page(s: &Arc<Server>, p: &Request, _a: &Params) -> Answer {
    if s.require_token {
        return Answer::html(&page(s, "", None, p.locale()));
    }
    if !s.sessions.is_valid(p.header("cookie")) {
        return Answer::html(NO_SESSION);
    }
    Answer::html(&page(
        s,
        auth::page_token(s),
        param_w(p).as_deref(),
        p.locale(),
    ))
}

/// The workspace the page requests (`?w=<id>`). Only an id with the catalog's shape: it goes to the
/// `Location` header of `login`.
fn param_w(p: &Request) -> Option<String> {
    let query = p.query();
    crate::ui::param(query, "w")
        .filter(|w| !w.is_empty() && w.len() <= 32 && w.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Shown before there is a session, so there is no language to ask for: both are on the page.
const NO_SESSION: &str = "<!doctype html><meta charset=utf-8><title>orquesta</title><p>This window has no session. Open orquesta with <code>orquesta ui</code>: the link it prints works once and leaves the session in this browser.</p><p lang=es>Esta ventana no tiene sesión. Abre orquesta con <code>orquesta ui</code>: el enlace que imprime entra una sola vez y deja la sesión en este navegador.</p>";

/// Redeems the single-use link for the session cookie and returns to the page.
fn login(s: &Arc<Server>, p: &Request, _a: &Params) -> Answer {
    let nonce = crate::ui::param(p.query(), "n").unwrap_or_default();
    match s.sessions.redeem(&nonce) {
        Ok(Some(session)) => {
            let target = param_w(p).map_or_else(|| "/".to_string(), |w| format!("/?w={w}"));
            Answer::redirect_with_cookie(&target, crate::session::Sessions::cookie(&session, false))
        }
        Ok(None) => Answer::html(NO_SESSION),
        Err(e) => Answer::from(crate::error::auth::Error::Token(e)),
    }
}
