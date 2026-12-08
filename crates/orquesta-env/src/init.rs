//! `orquesta init claude`: the Claude Code configuration for when whoever launches orquesta is an
//! agent on the host. The guarantees come from the 2026-10-17 test.

use crate::Error;
use orquesta_core::{Discard, Discardable};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The ones an agent may launch outside the sandbox. `approve`, `reject`, `close`, `open`, `providers`
/// and `init` are left out: without the exemption they fail with `EROFS`, so only a person runs them.
const EXEMPT: [&str; 13] = [
    "new",
    "review",
    "fix",
    "continue",
    "propose",
    "run",
    "status",
    "pending",
    "activity",
    "workspace",
    "roles",
    "verdict",
    "shape",
];

/// The real path even if it does not exist yet: the nearest ancestor that does exist is resolved. A
/// rule with a symlink's path does not cover the real one, and `.orquesta/` may not exist yet.
pub fn real(p: &Path) -> Result<PathBuf, Error> {
    let absolute = std::path::absolute(p).map_err(|source| Error::PathUnresolvable {
        path: p.to_path_buf(),
        source,
    })?;
    let mut base = absolute.as_path();
    let mut rest = vec![];
    loop {
        if let Some(r) = base.canonicalize().discard(Discard::Accessory) {
            return Ok(rest.iter().rev().fold(r, |r, c| r.join(c)));
        }
        let (Some(parent), Some(name)) = (base.parent(), base.file_name()) else {
            return Err(Error::PathUnresolved {
                path: absolute.clone(),
            });
        };
        rest.push(name);
        base = parent;
    }
}

/// `project`, `protected` (configuration and credential store) and `binary`, already resolved with [`real`].
pub fn configuration(project: &Path, protected: &[PathBuf], binary: &Path) -> Value {
    let state = orquesta_core::paths::Project::new(project).orquesta();
    let b = binary.display();
    // Edit under `bypassPermissions` does not go through the sandbox, only these rules.
    // `//` is an absolute path.
    let mut deny = vec![format!("Edit(/{}/**)", state.display())];
    deny.extend(
        protected
            .iter()
            .map(|p| format!("Edit(/{}/**)", p.display())),
    );
    deny.push(format!("Edit(/{b})"));
    let mut without_write = vec![state.clone()];
    without_write.extend(protected.iter().cloned());
    without_write.push(binary.to_path_buf());
    json!({
        "permissions": { "deny": deny },
        "sandbox": {
            "enabled": true,
            // Without bubblewrap or socat, Claude refuses to start instead of running without the sandbox.
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            "filesystem": { "denyWrite": without_write },
            // With the absolute path: Claude splits compound commands and exempts only the part that matches.
            "excludedCommands": EXEMPT.map(|s| format!("{b} {s}*")),
        }
    })
}

/// The project's `.claude/` is mounted in orquesta's containers: there it would block its own agents.
pub fn allowed_target(project: &Path, target: &Path) -> Result<(), Error> {
    let dir = project.join(".claude");
    let target = real(target)?;
    if target.starts_with(&dir) {
        return Err(Error::TargetInClaude { target });
    }
    Ok(())
}
