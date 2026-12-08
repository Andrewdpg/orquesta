//! The state of a UI server: its operations, its token and the view caches.
//!
//! Each server has its own and is passed by reference to the handlers. Two servers in the same
//! process do not share operations or token, and no global variables or serial tests are needed.

use orquesta_presentation::view;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(crate) type JobCache = Mutex<HashMap<String, (u128, view::JobDetail)>>;
/// The latest view of each workspace, by its id, with the disk signature it was built with.
pub(crate) type WorkspaceCache = Mutex<HashMap<String, (u128, view::Workspace)>>;

/// Not tied to any folder: it serves the installation's catalog workspaces (`orquesta_env::catalog`)
/// and the projects by their stable id.
pub(crate) struct Server {
    pub(crate) port: u16,
    pub(crate) read_only: bool,
    /// The installation's token: remote mode asks for it, and the clients that know it use it
    /// (`orquesta ui --show-token`). It never travels in the page.
    pub(crate) token: String,
    /// A token born with this process. On loopback it is the one the page embeds: whoever reads it
    /// (any local process that connects) does not get the installation's credential.
    pub(crate) session_token_value: String,
    pub(crate) require_token: bool,
    pub(crate) allowed_roots: Vec<PathBuf>,
    /// This server's operations and threads: the registry lives in `orquesta-owner`, the owner process.
    pub(crate) ops: Arc<orquesta_owner::operation::Registry>,
    pub(crate) job_cache: JobCache,
    pub(crate) workspace_cache: WorkspaceCache,
    /// The provider logins in progress, one per harness.
    pub(crate) connections: Mutex<HashMap<String, orquesta_env::connection::Connection>>,
    /// The one-use links and the browser sessions (loopback).
    pub(crate) sessions: crate::session::Sessions,
}

/// The session cookie that the UI tests speak with.
#[cfg(test)]
pub(crate) const TEST_SESSION: &str = "sesion-de-test";

impl Server {
    #[cfg(test)]
    pub(crate) fn new(port: u16, read_only: bool, token: String) -> Self {
        let session = orquesta_env::token::generate_token().expect("/dev/urandom en los tests");
        let owner = std::sync::Arc::new(orquesta_core::Owner::for_test());
        let s = Self::with_mode(port, read_only, token, session, false, Vec::new(), owner);
        // The UI tests speak as the browser already authenticated (see `ui_workspace::tests`).
        s.sessions.open(TEST_SESSION);
        s
    }

    pub(crate) fn with_mode(
        port: u16,
        read_only: bool,
        token: String,
        session_token_value: String,
        require_token: bool,
        allowed_roots: Vec<PathBuf>,
        owner: Arc<orquesta_core::Owner>,
    ) -> Self {
        Self {
            port,
            read_only,
            token,
            session_token_value,
            require_token,
            allowed_roots,
            ops: orquesta_owner::operation::Registry::new(owner),
            job_cache: Mutex::new(HashMap::new()),
            workspace_cache: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
            sessions: crate::session::Sessions::default(),
        }
    }
}
