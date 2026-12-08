//! The origin of an operation: whether it was launched from the web interface or from the command line.
use orquesta_core::{Discard, Discardable};

/// How the operation that the engine runs was launched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launcher {
    Ui { operation: String },
    Cli,
}

impl Launcher {
    /// The text written to disk or to the lock: `"ui"` or `"cli"`.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ui { .. } => "ui",
            Self::Cli => "cli",
        }
    }
}

/// Identifies who asked for the action: the UI with its operation id, or the CLI. It has no `Default`:
/// who launched something is always stated, never assumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub launcher: Launcher,
}

orquesta_core::without_default!(Origin);

impl Origin {
    /// Operation launched from the command line.
    pub fn cli() -> Self {
        Self {
            launcher: Launcher::Cli,
        }
    }

    /// Operation launched by the UI with an operation id.
    pub fn ui(operation: impl Into<String>) -> Self {
        Self {
            launcher: Launcher::Ui {
                operation: operation.into(),
            },
        }
    }

    /// Launcher text for persistence and messages (`"ui"` or `"cli"`).
    pub fn name(&self) -> &'static str {
        self.launcher.name()
    }

    /// Operation id if it was launched by the UI.
    pub fn operation(&self) -> Option<&str> {
        match &self.launcher {
            Launcher::Ui { operation } => Some(operation),
            Launcher::Cli => None,
        }
    }

    /// The label that this operation's containers carry, if any.
    pub fn label(&self) -> Option<String> {
        self.operation()
            .map(|op| format!("orquesta.operation={op}"))
    }
}

/// The system user (`USER`), if the environment has it. Whoever calls it decides the fallback.
pub fn user() -> Option<String> {
    std::env::var("USER").discard(Discard::Accessory)
}
