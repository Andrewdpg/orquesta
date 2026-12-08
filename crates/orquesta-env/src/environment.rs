//! The execution environment injected into the use cases: the project root,
//! the origin of the operation and configuration parameters (such as the inactivity cap).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::origin::Origin;
use orquesta_core::Owner;

/// Execution environment injected into the use cases. It carries the owner of the home: the cases write
/// the state, and without an owner nothing is written (12b-6).
#[derive(Debug, Clone)]
pub struct Environment {
    pub root: PathBuf,
    pub origin: Origin,
    pub idle: Option<Duration>,
    /// The tool cap per step; without this, that of [`crate::config::max_tools`].
    pub max_tools: Option<usize>,
    owner: Arc<Owner>,
}

impl Environment {
    /// Builds an environment with the given root, origin and owner.
    pub fn new(root: impl Into<PathBuf>, origin: Origin, owner: Arc<Owner>) -> Self {
        Self {
            root: root.into(),
            origin,
            idle: None,
            max_tools: None,
            owner,
        }
    }

    /// Builds an explicit environment for CLI execution.
    pub fn cli(root: impl Into<PathBuf>, owner: Arc<Owner>) -> Self {
        Self::new(root, Origin::cli(), owner)
    }

    /// Builds an explicit environment for UI execution with its operation.
    pub fn ui(root: impl Into<PathBuf>, operation: impl Into<String>, owner: Arc<Owner>) -> Self {
        Self::new(root, Origin::ui(operation), owner)
    }

    /// The owner of the home: asked for by the state writes.
    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// Sets the inactivity cap (mainly used in tests).
    pub fn with_idle(mut self, idle: Duration) -> Self {
        self.idle = Some(idle);
        self
    }

    /// Sets the tool cap per step (mainly used in tests).
    pub fn with_max_tools(mut self, cap: usize) -> Self {
        self.max_tools = Some(cap);
        self
    }
}
