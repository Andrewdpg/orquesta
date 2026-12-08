//! The real resolution of the context paths of a combination.

use orquesta_domain::combination::ResolvePaths;
use std::path::{Path, PathBuf};

pub struct RootResolver {
    root: PathBuf,
}

impl RootResolver {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }
}

impl ResolvePaths for RootResolver {
    fn root(&self) -> &Path {
        &self.root
    }

    fn canonical(&self, path: &Path) -> std::io::Result<PathBuf> {
        path.canonicalize()
    }
}
