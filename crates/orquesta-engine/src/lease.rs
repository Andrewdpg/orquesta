//! The project for a single one: probing the preparation or recreating a service asks for it by type
//! (review 11, C2.4 and C2.5). The owner guarantees that no job of the project runs: probing and
//! recreating are exclusive actions in its registry (12b-6). Here it is kept that nobody changes the
//! preparation meanwhile (`ProjectSection`).

use crate::R;
use crate::preparation::ProjectSection;
use crate::preparation::error::Error;
use std::path::Path;

/// The project for a single one: with nobody changing the preparation. `probe` and recreating a
/// service ask for it by type, and the project comes out of it.
pub struct ProjectLease {
    section: ProjectSection,
}

impl ProjectLease {
    pub fn take(root: &Path) -> R<Self> {
        let root = crate::preparation::real_root(root)?;
        let section = ProjectSection::attempt(&root)?.ok_or(Error::PreparationChanging)?;
        Ok(Self { section })
    }

    /// The root of the leased project.
    pub fn root(&self) -> &Path {
        self.section.root()
    }
}
