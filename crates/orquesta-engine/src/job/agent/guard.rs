use orquesta_core::JobId;
use orquesta_core::{Discard, Discardable};
use orquesta_env::container;
use std::path::Path;
use std::process::Child;

/// The launched agent. When dropped it cuts it if it is still alive: the process, its container and
/// the wait on the process go together, in one place.
pub(super) struct ChildGuard<'a> {
    pub(super) child: Child,
    root: &'a Path,
    id: &'a JobId,
    name: &'a str,
    /// False when the child already exited on its own or was already cut.
    pub(super) alive: bool,
}

impl<'a> ChildGuard<'a> {
    pub(super) fn new(child: Child, root: &'a Path, id: &'a JobId, name: &'a str) -> Self {
        Self {
            child,
            root,
            id,
            name,
            alive: true,
        }
    }

    pub(super) fn cut(&mut self) {
        if !self.alive {
            return;
        }
        self.alive = false;
        self.child.kill().ignore(Discard::Cleanup); // ignored: if it already finished, there is nothing to kill
        kill_step(self.root, self.id, self.name);
        self.child.wait().ignore(Discard::Cleanup); // ignored: it only reaps the process; the cut is already decided
    }
}

impl Drop for ChildGuard<'_> {
    fn drop(&mut self) {
        self.cut();
    }
}

/// Kills only the container of the step being cut, by its label.
fn kill_step(root: &Path, id: &str, name: &str) {
    container::stop(root, &[format!("label=orquesta.step={id}/{name}")]);
}
