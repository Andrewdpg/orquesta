//! The combination of a job: which steps run, with which role, what each one writes, what stays
//! frozen and what is checked. An agent or a person proposes it, a person approves it, and orquesta
//! enforces it.

mod paths;
mod raw;
mod step;
#[cfg(test)]
mod tests;
mod types;
mod validation;

pub use paths::ResolvePaths;
pub(crate) use paths::without_dot;
pub use step::Step;
pub use types::{
    AgentDecl, Combination, DeclaredShape, INSTRUMENT_DIR, Manifest, Measurement, RawCombination,
    RawStep, Session, StepData, StepKind, StepView, read_manifest,
};
#[cfg(test)]
pub(crate) use validation::from_raw_for_test;
pub use validation::read;

/// A combination read with an empty catalog and a resolver that does not touch the disk. Only for
/// domain tests that do not look at the context.
#[cfg(test)]
pub(crate) fn read_for_test(root: &std::path::Path, text: &str) -> crate::R<Combination> {
    struct WithoutDisk<'a>(&'a std::path::Path);
    impl ResolvePaths for WithoutDisk<'_> {
        fn root(&self) -> &std::path::Path {
            self.0
        }
        fn canonical(&self, path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
            Ok(path.to_path_buf())
        }
    }
    read(
        text,
        &crate::roles::RoleCatalog::default(),
        &WithoutDisk(root),
    )
}
