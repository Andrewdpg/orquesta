//! Reads a combination from the project's disk: it builds the role catalog and the path resolver
//! that the domain asks for. The rules and the type belong to `orquesta-domain`.

use crate::R;
use orquesta_domain::combination::Combination;
use std::path::Path;

pub fn read(root: &Path, text: &str) -> R<Combination> {
    let catalog = orquesta_env::roles::catalog(root)?;
    let paths = orquesta_env::combination::RootResolver::new(root);
    Ok(orquesta_domain::combination::read(text, &catalog, &paths)?)
}
