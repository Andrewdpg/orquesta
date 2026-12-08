//! The structure's I/O: reading the operator's formats and the template it starts from, and giving
//! the domain the content of the deliverable already read.

use crate::error::ValidationError;
use crate::{Error, R};
use orquesta_core::file::agent;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::structure::{
    DeliverableContent, Diagram, Diagrams, Event, PendingDiagram, Structure, from_template,
    read_diagrams,
};
use std::fs;
use std::path::Path;

/// The formats in `.orquesta/diagrams.yaml`, which belong to the operator; without the file, none.
pub fn operator(root: &Path) -> R<Diagrams> {
    let p = orquesta_core::paths::Project::new(root).diagrams();
    match orquesta_core::file::read_text(&p).if_exists() {
        Ok(Some(t)) => read_diagrams(&t).map_err(|cause| Error::PathWithCause {
            path: p.clone(),
            cause: Box::new(Error::Domain(cause)),
        }),
        Ok(None) => Ok(Diagrams(Default::default())),
        Err(e) => Err(e.into()),
    }
}

/// The formats with which the structure `text` is read and checked: the operator's and, if it declares
/// `part_of`, those of that template in the catalog, which is outside the reach of the agents. If they
/// clash, the operator takes precedence.
pub fn with_template(root: &Path, operator: &Diagrams, text: &str) -> R<Diagrams> {
    #[derive(serde::Deserialize)]
    struct Part {
        part_of: Option<String>,
    }
    let part: Part = serde_saphyr::from_str(text).map_err(|source| {
        orquesta_domain::Error::MalformedStructure {
            source: Box::new(source),
        }
    })?;
    let Some(n) = part.part_of else {
        return Ok(operator.clone());
    };
    // With a broken template in the catalog one cannot say that `n` does not exist: the template may be the cause.
    let mut rota = None;
    let mut found = None;
    for r in crate::templates::catalog(root)? {
        match r {
            Ok(p) if p.name == n => found = Some(p),
            Ok(_) => {}
            Err(e) => {
                rota.get_or_insert(e);
            }
        }
    }
    let p = match (found, rota) {
        (Some(p), _) => p,
        (None, Some(e)) => return Err(e),
        (None, None) => return Err(Error::UnknownPartOf { name: n }),
    };
    let t = orquesta_core::file::read_text(&p.path).require()?;
    let mut d = from_template(&t).map_err(|cause| Error::PathWithCause {
        path: p.path.clone(),
        cause: Box::new(Error::Domain(cause)),
    })?;
    d.0.extend(operator.0.clone());
    Ok(d)
}

// The embedded blocks are written inside the project because the validator runs in its container,
// which sees nothing else. It belongs to orquesta and deletes it when done.
// ponytail: one directory per project; two `verify` at once would overwrite each other.
// It goes per job if that happens.
const TEMPORARY: &str = orquesta_core::paths::TEMPORARY_DIAGRAMS;

/// Reads the deliverable from disk so the domain can verify it without touching the file system.
fn content(root: &Path, deliverable: &Path) -> DeliverableContent {
    // The deliverable was written by an agent: a symlink is neither a file nor a folder of the
    // deliverable (it is not followed or listed), and each file is read relative to the root without
    // following links in any path segment (review 11, C1).
    fn walk(root: &Path, rel: &Path, c: &mut DeliverableContent) {
        // What is not listed is not there: the domain's verification rejects it.
        let abs = root.join(rel);
        if fs::symlink_metadata(&abs)
            .discard(Discard::NotTheShape)
            .is_some_and(|m| m.file_type().is_symlink())
        {
            return;
        }
        let Some(Some(entries)) = orquesta_core::file::list(&abs)
            .if_exists()
            .discard(Discard::SafeSide)
        else {
            return;
        };
        let mut names = Vec::new();
        for input in entries {
            let r = rel.join(input.file_name());
            let Some(kind) = input.file_type().discard(Discard::SafeSide) else {
                continue;
            };
            if kind.is_dir() {
                c.dirs.insert(r.clone());
                walk(root, &r, c);
            } else if kind.is_file() {
                names.push(input.file_name().to_string_lossy().into_owned());
                c.files.insert(
                    r.clone(),
                    agent::read_text(root, &r, agent::CAP)
                        .require()
                        .map_err(|e| std::sync::Arc::new(e.in_io())),
                );
            }
        }
        c.names.insert(rel.to_path_buf(), names);
    }
    let mut c = DeliverableContent::default();
    walk(root, deliverable, &mut c);
    c
}

fn write(root: &Path, path: &Path, content: &str) -> Result<(), Error> {
    let p = root.join(path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)
            .map_err(|source| Error::Core(orquesta_core::Error::SourceIo { source }))?;
    }
    orquesta_core::file::write_atomic(&p, content)
        .map_err(|e| Error::Core(orquesta_core::Error::SourceIo { source: e.in_io() }))
}

/// Checks the deliverable (relative to `root`) against the approved structure. The domain decides the
/// rules; here the deliverable is read, the temporary files are written and deleted, and the validators run.
/// The deliverable's path relative to the root; if it is not under it, the path as is.
fn from_root<'a>(root: &Path, deliverable: &'a Path) -> &'a Path {
    deliverable
        .strip_prefix(root)
        .discard(Discard::NotTheShape)
        .unwrap_or(deliverable)
}

pub fn verify(
    root: &Path,
    deliverable: &Path,
    e: &Structure,
    d: &Diagrams,
    validate: &dyn Fn(&Diagram) -> Result<(), ValidationError>,
) -> Result<Vec<String>, Vec<String>> {
    let deliverable = from_root(root, deliverable);
    let content = content(root, deliverable);
    let events = orquesta_domain::structure::verify(&content, deliverable, e, d);
    let (mut errors, mut notices) = (Vec::new(), Vec::new());
    let mut temps = 0;
    for event in events {
        match event {
            Event::Error(m) => errors.push(m),
            Event::Notice(m) => notices.push(m),
            Event::Diagram(PendingDiagram::Embedded {
                location,
                format,
                block,
            }) => {
                temps += 1;
                let rel = Path::new(TEMPORARY).join(format!("{temps}.{format}"));
                match write(root, &rel, &block) {
                    Err(cause) => errors.push(
                        Error::DiagramNotWritten {
                            location,
                            format,
                            target: TEMPORARY.to_string(),
                            cause: Box::new(cause),
                        }
                        .to_string(),
                    ),
                    Ok(()) => {
                        if let Err(m) = validate(&Diagram {
                            format: format.clone(),
                            file: rel,
                        }) {
                            errors.push(format!(
                                "{location}: the {format} diagram does not pass its validator: {m}"
                            ));
                        }
                    }
                }
            }
            Event::Diagram(PendingDiagram::Reference {
                location,
                link,
                target,
                formats,
            }) => {
                if !root.join(&target).exists() {
                    errors.push(format!(
                        "{location}: the link `{link}` does not point to a project file"
                    ));
                    continue;
                }
                let mut failures = Vec::new();
                for format in &formats {
                    match validate(&Diagram {
                        format: format.clone(),
                        file: target.clone(),
                    }) {
                        Ok(()) => {
                            failures.clear();
                            break;
                        }
                        Err(m) => failures.push(format!("{format}: {m}")),
                    }
                }
                if !failures.is_empty() {
                    errors.push(format!(
                        "{location}: `{link}` does not pass any validator ({})",
                        failures.join("; ")
                    ));
                }
            }
        }
    }
    if temps > 0 {
        fs::remove_dir_all(root.join(TEMPORARY)).ignore(Discard::Cleanup); // ignored: cleanup of temporary files
    }
    if errors.is_empty() {
        Ok(notices)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests;
