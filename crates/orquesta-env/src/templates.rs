//! The reading and writing of the template catalog. The format and the text operations belong to the
//! domain.

use crate::home::home;
use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::templates::{Offered, Place, from_text, put, validate_name};
use std::fs;
use std::path::{Path, PathBuf};

fn dir(root: &Path, place: Place) -> R<PathBuf> {
    match place {
        Place::Project => Ok(orquesta_core::paths::Project::new(root).templates()),
        Place::Global => Ok(home()?.join(".config/orquesta/templates")),
    }
}

fn read(path: &Path, place: Place) -> Result<Offered, Error> {
    Ok(from_text(
        &orquesta_core::file::read_text(path).require()?,
        path,
        place,
    )?)
}

/// All of them, in the order of the offer: project before global and, in each place, confirmed before
/// unconfirmed. A broken file is reported as an error instead of breaking the whole catalog.
pub fn catalog(root: &Path) -> R<Vec<Result<Offered, Error>>> {
    let mut good = Vec::new();
    let mut errors = Vec::new();
    for place in [Place::Project, Place::Global] {
        let mut paths: Vec<PathBuf> = orquesta_core::file::list(dir(root, place)?)
            .if_exists()?
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "yaml"))
            .collect();
        paths.sort();
        for r in paths {
            match read(&r, place) {
                Ok(p) => good.push(p),
                Err(e) => errors.push(Err(e)),
            }
        }
    }
    good.sort_by(|a, b| (a.place, !a.confirmed, &a.name).cmp(&(b.place, !b.confirmed, &b.name)));
    Ok(good.into_iter().map(Ok).chain(errors).collect())
}

/// The ones the author receives: all of them. The unconfirmed ones go too, because otherwise the
/// catalog would not be useful until the second project; whoever offers them warns that they are not
/// confirmed.
pub fn offered(root: &Path) -> R<Vec<Offered>> {
    // A broken template is not offered; the catalog reports it as an error to whoever lists it.
    Ok(catalog(root)?
        .into_iter()
        .filter_map(|r| r.discard(Discard::View))
        .collect())
}

/// Validated before writing: what stays in the catalog has to be listable.
fn write(target: &Path, text: &str, place: Place) -> Result<(), Error> {
    from_text(text, target, place)?;
    orquesta_core::file::write_atomic(target, text).map_err(|e| Error::WriteFailed {
        path: target.to_path_buf(),
        source: e.in_io(),
    })
}

/// Copies a structure to the catalog as `<nombre>.yaml`, unconfirmed: a template becomes the default
/// option for its phase only when it has been used and approved in a second project.
pub fn extract(root: &Path, file: &Path, name: &str, to_project: bool) -> R<PathBuf> {
    validate_name(name)?;
    let place = if to_project {
        Place::Project
    } else {
        Place::Global
    };
    let dir = dir(root, place)?;
    let target = dir.join(format!("{name}.yaml"));
    if target.exists() {
        return Err(Error::TemplateAlreadyExists {
            name: name.to_string(),
            target,
        });
    }
    let text = orquesta_core::file::read_text(file).require()?;
    let text = put(&put(&text, "name", name), "confirmed", "false");
    fs::create_dir_all(&dir).map_err(|source| Error::WriteAtPath {
        path: dir.clone(),
        source,
    })?;
    write(&target, &text, place)?;
    Ok(target)
}

/// Marks a template of the catalog as confirmed, without touching the rest of the file.
pub fn confirm(root: &Path, name: &str, to_project: bool) -> R<PathBuf> {
    validate_name(name)?;
    let place = if to_project {
        Place::Project
    } else {
        Place::Global
    };
    let path = dir(root, place)?.join(format!("{name}.yaml"));
    let text = orquesta_core::file::read_text(&path)
        .require()
        .map_err(|e| match e {
            orquesta_core::Error::Io { source, .. } => Error::TemplateNotFound {
                name: name.to_string(),
                path: path.clone(),
                source,
            },
            other => Error::Core(other),
        })?;
    write(&path, &put(&text, "confirmed", "true"), place)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    /// A templates folder that exists but cannot be listed is not an empty catalog (review 9, A3).
    #[test]
    fn unreadable_template_dir_is_error() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join(".orquesta/templates");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o300)).unwrap();
        let r = catalog(d.path()).map(|c| c.len());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(r.is_err(), "was read as {r:?}");
    }
}
