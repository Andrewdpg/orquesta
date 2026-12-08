use super::shapes::{Diagrams, Format};
use crate::Error;
use crate::error::R;
use crate::ids::valid_slug;
use std::collections::BTreeMap;

/// Reads the `diagrams` section and lets the rest through, so it works the same with
/// `.orquesta/diagrams.yaml` as with a whole template.
pub fn read_diagrams(text: &str) -> R<Diagrams> {
    #[derive(serde::Deserialize)]
    struct File {
        diagrams: BTreeMap<String, Format>,
    }
    let a: File = serde_saphyr::from_str(text).map_err(|source| Error::MalformedDiagrams {
        source: Box::new(source),
    })?;
    // An empty list is valid: it is what freezes a project without diagrams. What cannot be met
    // (a section that asks for a diagram without formats) is rejected by `read`.
    for (f, d) in &a.diagrams {
        // The name serves as the temporary file's extension and as the code block's label.
        if !valid_slug(f) {
            return Err(Error::InvalidDiagramFormat { format: f.clone() });
        }
        if !d.validate.contains("{file}") {
            return Err(Error::ValidatorWithoutFile { format: f.clone() });
        }
    }
    Ok(Diagrams(a.diagrams))
}

/// The formats of a catalog template; one without a `diagrams` section contributes none.
pub fn from_template(text: &str) -> R<Diagrams> {
    #[derive(serde::Deserialize)]
    struct Keys {
        diagrams: Option<serde::de::IgnoredAny>,
    }
    let c: Keys = serde_saphyr::from_str(text).map_err(|source| Error::MalformedTemplate {
        source: Box::new(source),
    })?;
    if c.diagrams.is_none() {
        Ok(Diagrams(BTreeMap::new()))
    } else {
        read_diagrams(text)
    }
}
