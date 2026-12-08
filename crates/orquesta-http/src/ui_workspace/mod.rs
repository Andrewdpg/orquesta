//! The local UI server: a minimal HTTP server for one person on their machine. It builds the views of
//! `ui/` and serves the writes of `ui_workspace`; the logic of each response lives in the modules
//! `actions`, `files`, `projects`, `jobs` and `workspace`. No new dependencies: the scope is loopback
//! and the router is a table of segments.

mod actions;
mod ask;
mod auth;
mod chains;
mod docker;
mod files;
mod intents;
mod jobs;
mod projects;
mod providers;
mod router;
mod server;
mod templates;
mod workspace;

pub use auth::installation_token;
pub use server::Local;
pub use workspace::{NewOpenedWorkspace, OpenedWorkspace, WorkspaceWithOperations};

use self::workspace::workspace_with_actions;
use crate::error::Error;
use crate::error::R;
use crate::server::Server;
use orquesta_core::{Discard, Discardable, Locale};
use orquesta_env::catalog;
use orquesta_presentation::view;
use serde::Serialize;
use std::path::Path;

const INDEX: &str = include_str!("../../../orquesta/ui/dist/index.html");

/// What the server does with the one-use link when it starts on loopback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Prints it and opens it in the browser (`orquesta ui`).
    Open,
    /// Only prints it (`orquesta ui --no-open`).
    Print,
    /// None: the background server has no terminal, and its log does not keep credentials.
    Nothing,
}

/// Starts the installation's server. With `workspace`, it also opens it; if the server is already
/// running, it asks that one through its socket instead of starting another.
pub fn serve(
    workspace: Option<&Path>,
    listen: &str,
    input: Entry,
    read_only: bool,
    require_token: bool,
    language: orquesta_core::Locale,
) -> R<()> {
    server::serve(workspace, listen, input, read_only, require_token, language)
}

#[derive(Debug)]
struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Came through the owner's Unix socket: the file system authenticates it (`0700` directory),
    /// not a token or a cookie (review 11, F4).
    via_socket: bool,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The query string of the target (empty if there is none).
    fn query(&self) -> &str {
        self.target.split_once('?').map_or("", |(_, q)| q)
    }

    /// The language the caller asks for in `Accept-Language` (English by default).
    pub(crate) fn locale(&self) -> Locale {
        self.header("accept-language")
            .and_then(Locale::from_accept_language)
            .unwrap_or(Locale::En)
    }
}

/// The one-use link that enters workspace `wid`.
/// The one-use link when there is no workspace to open yet: the same route, without `w`.
fn bare_entry_link(url: &str, link: &str) -> String {
    format!("{url}login?n={link}")
}

fn entry_link(server: &Server, link: &str, wid: &str) -> String {
    format!("http://127.0.0.1:{}/login?n={link}&w={wid}", server.port)
}

/// The first paint already carries the workspace and the actions token. Without boot, the app does the
/// normal fetch; without a token, the UI warns to reload and the writes stay closed. It shows
/// workspace `wid` or, without one, the first in the catalog.
fn page(server: &Server, token: &str, wid: Option<&str>, locale: Locale) -> String {
    // In remote mode the page is served without authentication: it carries no workspace data; the UI
    // asks `/api/workspaces` for them with the token that the person pastes.
    let data = if server.require_token {
        None
    } else {
        let wid = wid.map(str::to_string).or_else(|| {
            catalog::list_open()
                .discard(Discard::View)
                .and_then(|a| a.into_iter().next())
                .map(|a| a.id)
        });
        wid.and_then(|w| workspace_with_actions(server, &w, locale).discard(Discard::View))
    };
    let boot = match data {
        Some(v) => {
            let json = serde_json::to_string(&v)
                .discard(Discard::View)
                .unwrap_or_else(|| "null".into())
                .replace('<', "\\u003c");
            let literal = serde_json::to_string(&json)
                .discard(Discard::View)
                .unwrap_or_else(|| "\"null\"".into());
            format!("window.__ORQUESTA_BOOT__={literal};")
        }
        None => String::new(),
    };
    let token = serde_json::to_string(token)
        .discard(Discard::Accessory)
        .unwrap_or_else(|| "\"\"".into());
    let script = format!(
        "<script>{boot}window.__ORQUESTA_ACTIONS__={token};window.__ORQUESTA_READ_ONLY__={};</script>",
        server.read_only
    );
    INDEX.replacen(
        "<script type=\"module\"",
        &format!("{script}<script type=\"module\""),
        1,
    )
}

struct Answer {
    state: u16,
    kind: &'static str,
    body: Vec<u8>,
    /// Headers in addition to the usual ones (`Location`, `Set-Cookie`).
    headers: Vec<(&'static str, String)>,
    /// An error's body in each language (`body` is the English one): the router picks one with the
    /// request's `Accept-Language` (`in_language`). Empty when the answer is not an error.
    by_language: Vec<(Locale, Vec<u8>)>,
}

impl Answer {
    fn text(state: u16, body: impl Into<String>) -> Self {
        Self {
            state,
            kind: "text/plain; charset=utf-8",
            body: body.into().into_bytes(),
            headers: Vec::new(),
            by_language: Vec::new(),
        }
    }

    fn html(body: &str) -> Self {
        Self {
            state: 200,
            kind: "text/html; charset=utf-8",
            body: body.as_bytes().to_vec(),
            headers: Vec::new(),
            by_language: Vec::new(),
        }
    }

    fn json(v: impl Serialize) -> Self {
        Self::json_status(200, v)
    }

    fn json_status(state: u16, v: impl Serialize) -> Self {
        Self {
            state,
            kind: "application/json; charset=utf-8",
            body: serde_json::to_vec(&v)
                .discard(Discard::View)
                .unwrap_or_else(|| b"{}".to_vec()),
            headers: Vec::new(),
            by_language: Vec::new(),
        }
    }

    /// A redirect that also leaves the session cookie.
    fn redirect_with_cookie(target: &str, cookie: String) -> Self {
        Self {
            state: 303,
            kind: "text/plain; charset=utf-8",
            body: Vec::new(),
            headers: vec![("Location", target.to_string()), ("Set-Cookie", cookie)],
            by_language: Vec::new(),
        }
    }

    /// A typed error: the status, the `code` and the `kind` come from its class; the message in
    /// every language, so the request's language can choose later.
    fn from_error(e: &Error) -> Self {
        let k = e.kind();
        let by_language: Vec<(Locale, Vec<u8>)> = Locale::ALL
            .iter()
            .map(|l| {
                let view = view::Error::with_kind(e.message(*l), e.code(), k.name());
                (*l, Self::json_status(k.http_status(), view).body)
            })
            .collect();
        let mut answer = Self::json_status(k.http_status(), ());
        answer.body = by_language[0].1.clone();
        answer.by_language = by_language;
        answer
    }

    /// The same answer with an error's message in `locale` (any other answer is unchanged).
    fn in_language(mut self, locale: Locale) -> Self {
        if let Some((_, body)) = self.by_language.iter().find(|(l, _)| *l == locale) {
            self.body = body.clone();
        }
        self
    }
}

/// The only translation of an error into a response: the status comes from `Kind` and the body is
/// `{error, code, kind}`.
impl From<&Error> for Answer {
    fn from(e: &Error) -> Self {
        Answer::from_error(e)
    }
}

impl From<Error> for Answer {
    fn from(e: Error) -> Self {
        Answer::from(&e)
    }
}

macro_rules! module_answer {
    ($($t:ty),* $(,)?) => {
        $(
            impl From<$t> for Answer {
                fn from(e: $t) -> Self {
                    Answer::from(Error::from(e))
                }
            }
        )*
    };
}

module_answer!(
    crate::error::actions::Error,
    crate::error::auth::Error,
    crate::error::operations::Error,
    crate::error::server::Error,
    crate::error::views::Error,
);

/// Runs a handler written with `?` (every `Err` is already an `Answer`) and returns whichever it ends in.
fn answer(f: impl FnOnce() -> Result<Answer, Answer>) -> Answer {
    match f() {
        Ok(a) | Err(a) => a,
    }
}

/// Reads a typed JSON body. `body` names what was malformed (the head of the error message). Invalid JSON returns 400 with the serde error and the DTO is not
/// filled with default values. A field with the wrong type also returns 400.
fn body<T>(bytes: &[u8], body: crate::error::actions::Body) -> Result<T, Error>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_slice(bytes)
        .map_err(|source| crate::error::actions::Error::MalformedBody { body, source })
        .map_err(Into::into)
}

#[cfg(test)]
mod tests;
