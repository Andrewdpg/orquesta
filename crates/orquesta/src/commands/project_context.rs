//! `orquesta project context`: the read-only context every job of the project gets.

use crate::error::{Output, R};
use orquesta_core::{Discard, Discardable};
use orquesta_engine::project_context;
use std::path::Path;

/// Lists the context, or changes it: what is added is validated like `--context`, and what is removed
/// is matched by the path as given or as it resolves.
pub fn run(root: &Path, add: &[String], remove: &[String]) -> R<Output> {
    let mut list = project_context::read(root)?;
    if !add.is_empty() || !remove.is_empty() {
        let gone: Vec<String> = remove
            .iter()
            .flat_map(|r| {
                std::iter::once(r.clone()).chain(
                    Path::new(r)
                        .canonicalize()
                        .discard(Discard::Accessory)
                        .map(|p| p.to_string_lossy().into_owned()),
                )
            })
            .collect();
        list.retain(|p| !gone.contains(p));
        list.extend(add.iter().cloned());
        list = project_context::set(root, &list)?;
    }
    for p in &list {
        println!("{p}");
    }
    Ok(Output::ok())
}
