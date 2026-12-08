//! Saving the project's own templates (`.orquesta/intents/<name>.yaml`, `.orquesta/chains/<name>.yaml`)
//! from the page. A template is saved only if the loader of its kind, with the rules floor, accepts
//! it: what the list would call invalid is refused with that same reason, so no invalid file is
//! made from here. The write cannot leave the project's `.orquesta/<kind>/` folder or follow a link
//! (`orquesta_core::file::agent::write_text`): an agent can write in that tree too.

pub mod error;
pub(crate) mod files;
pub use error::Error;
pub use files::{Kind, own_source};

use crate::R;
use crate::{chains, intents};
use orquesta_core::file::agent;
use orquesta_core::{Discard, Discardable};
use std::path::{Path, PathBuf};

/// The most a template may weigh: they are a few dozen lines.
const MAX_BYTES: usize = 64 * 1024;

/// The name refused by `save` and `delete` before they touch anything, with the error of its kind.
fn check_name(kind: Kind, name: &str) -> R<()> {
    if orquesta_domain::ids::valid_slug(name) && name.len() <= 64 {
        return Ok(());
    }
    let name = name.to_string();
    Err(match kind {
        Kind::Intent => intents::Error::Name { name }.into(),
        Kind::Journey => chains::Error::Name { name }.into(),
    })
}

/// What a template says as plain data, whatever it is about: the page edits it without knowing the
/// format of the file. `None` if the text is not YAML at all.
pub fn definition(source: &str) -> Option<serde_json::Value> {
    serde_saphyr::from_str(source).discard(Discard::NotTheShape)
}

/// The fields that come first, so a rendered file reads like the ones written by hand; the rest follow
/// in alphabetical order.
const FIRST: [&str; 21] = [
    "label",
    "description",
    "requires",
    "fallback",
    "next",
    "options",
    "steps",
    "jobs",
    "name",
    "intent",
    "when",
    "unless",
    "role",
    "session",
    "task",
    "writes",
    "produces",
    "shape",
    "approves",
    "after",
    "depends_on",
];

struct Ordered<'a>(&'a serde_json::Value);

impl serde::Serialize for Ordered<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self.0 {
            serde_json::Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort_by_key(|k| {
                    (
                        FIRST.iter().position(|f| f == k).unwrap_or(FIRST.len()),
                        k.as_str(),
                    )
                });
                let mut out = s.serialize_map(Some(keys.len()))?;
                for k in keys {
                    out.serialize_entry(k, &Ordered(&map[k]))?;
                }
                out.end()
            }
            serde_json::Value::Array(items) => {
                let mut out = s.serialize_seq(Some(items.len()))?;
                for i in items {
                    out.serialize_element(&Ordered(i))?;
                }
                out.end()
            }
            other => serde::Serialize::serialize(other, s),
        }
    }
}

/// The file a template `definition` stands for, with its fields in a readable order. It does not check
/// the template: [`save`] does, with the loader of its kind.
pub fn render(definition: &serde_json::Value) -> R<String> {
    serde_saphyr::to_string(&Ordered(definition)).map_err(|e| {
        Error::NotRenderable {
            reason: e.to_string(),
        }
        .into()
    })
}

/// Saves `text` as the own template `name` and says where, relative to the project. Without
/// `overwrite`, an existing one is an error.
pub fn save(root: &Path, kind: Kind, name: &str, text: &str, overwrite: bool) -> R<PathBuf> {
    check_name(kind, name)?;
    if text.trim().is_empty() {
        return Err(Error::Empty.into());
    }
    if text.len() > MAX_BYTES {
        return Err(Error::TooLarge { max: MAX_BYTES }.into());
    }
    match kind {
        Kind::Intent => {
            let listed = intents::list_with(root, Some((name, text)))?;
            if let Some((_, Err(reason))) = listed.into_iter().find(|(n, _)| n == name) {
                return Err(reason.into());
            }
        }
        Kind::Journey => {
            if let Err(reason) = chains::check(root, name, text)? {
                return Err(reason.into());
            }
        }
    }
    let relative = kind.relative(name);
    if !agent::write_text(root, &relative, text, overwrite)? {
        return Err(Error::Exists {
            path: relative.display().to_string(),
        }
        .into());
    }
    Ok(relative)
}

/// Deletes the own template `name`; where it replaced a built-in one, the built-in comes back. An
/// intent that an own journey names is refused (it would leave that journey invalid). A link or a
/// file that is not plain is removed as it is, not followed.
pub fn delete(root: &Path, kind: Kind, name: &str) -> R<PathBuf> {
    check_name(kind, name)?;
    if kind == Kind::Intent {
        let mut users = Vec::new();
        for (n, chain) in chains::list(root)? {
            // A journey that is already invalid says nothing about what it uses.
            let uses = chain
                .discard(Discard::NotTheShape)
                .is_some_and(|c| c.jobs.iter().any(|j| j.intent == name));
            if uses {
                users.push(format!("`{n}`"));
            }
        }
        if !users.is_empty() {
            return Err(Error::InUse {
                name: name.to_string(),
                journeys: users.join(", "),
            }
            .into());
        }
    }
    let relative = kind.relative(name);
    if !agent::delete_file(root, &relative)? {
        return Err(Error::Missing {
            path: relative.display().to_string(),
        }
        .into());
    }
    Ok(relative)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const QUICK: &str = "label: Quick\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n  - {name: review, session: new, task: r, shape: review, writes: [.orquesta-review/review/]}\n";
    const AUTHOR_ONLY: &str = "label: Quick\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n";
    const JOURNEY: &str =
        "jobs:\n  - {name: first, intent: quick}\n  - {name: second, intent: build}\n";

    fn file(root: &Path, kind: Kind, name: &str) -> PathBuf {
        root.join(kind.relative(name))
    }

    #[test]
    fn a_valid_intent_is_saved_and_listed_as_own() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), Kind::Intent, "quick", QUICK, false).unwrap();
        assert_eq!(
            fs::read_to_string(file(d.path(), Kind::Intent, "quick")).unwrap(),
            QUICK
        );
        let found = intents::list(d.path()).unwrap();
        let quick = &found.iter().find(|(n, _)| n == "quick").unwrap().1;
        assert!(quick.as_ref().is_ok_and(|i| !i.built_in));
    }

    #[test]
    fn an_intent_the_rules_floor_rejects_is_refused_with_its_reason_and_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let e = save(d.path(), Kind::Intent, "quick", AUTHOR_ONLY, false).unwrap_err();
        assert!(e.to_string().contains("review"), "{e}");
        assert!(!file(d.path(), Kind::Intent, "quick").exists());
        // A text that is not YAML of the kind is refused too, also under a built-in's name.
        assert!(save(d.path(), Kind::Intent, "build", "steps: nope", true).is_err());
        assert!(!file(d.path(), Kind::Intent, "build").exists());
    }

    #[test]
    fn a_journey_is_checked_against_the_intents_it_names() {
        let d = tempfile::tempdir().unwrap();
        let e = save(d.path(), Kind::Journey, "path", JOURNEY, false).unwrap_err();
        assert!(e.to_string().contains("quick"), "{e}");
        save(d.path(), Kind::Intent, "quick", QUICK, false).unwrap();
        save(d.path(), Kind::Journey, "path", JOURNEY, false).unwrap();
        assert!(file(d.path(), Kind::Journey, "path").is_file());
    }

    #[test]
    fn saving_over_an_existing_one_needs_overwrite() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), Kind::Intent, "quick", QUICK, false).unwrap();
        let again = QUICK.replace("Quick", "Quicker");
        assert!(matches!(
            save(d.path(), Kind::Intent, "quick", &again, false),
            Err(crate::Error::Templates(Error::Exists { .. }))
        ));
        save(d.path(), Kind::Intent, "quick", &again, true).unwrap();
        assert!(
            fs::read_to_string(file(d.path(), Kind::Intent, "quick"))
                .unwrap()
                .contains("Quicker")
        );
    }

    #[test]
    fn a_name_that_is_not_a_slug_is_refused_before_anything_is_written() {
        let d = tempfile::tempdir().unwrap();
        for name in ["../escape", "Up", "a/b", "", &"x".repeat(65)] {
            assert!(
                save(d.path(), Kind::Intent, name, QUICK, true).is_err(),
                "{name}"
            );
        }
        assert!(save(d.path(), Kind::Intent, "ok", "  \n", true).is_err());
        assert!(!d.path().join(".orquesta").exists());
    }

    #[test]
    fn a_link_where_the_folder_goes_is_not_followed() {
        let (d, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir(d.path().join(".orquesta")).unwrap();
        std::os::unix::fs::symlink(outside.path(), d.path().join(".orquesta/intents")).unwrap();
        assert!(save(d.path(), Kind::Intent, "quick", QUICK, true).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_template_that_is_a_link_is_listed_as_unusable_and_its_target_is_not_read() {
        let (d, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(d.path().join(".orquesta/intents")).unwrap();
        let secret = outside.path().join("secret.yaml");
        fs::write(&secret, QUICK).unwrap();
        std::os::unix::fs::symlink(&secret, d.path().join(".orquesta/intents/quick.yaml")).unwrap();
        let found = intents::list(d.path()).unwrap();
        let quick = &found.iter().find(|(n, _)| n == "quick").unwrap().1;
        assert!(
            matches!(quick, Err(intents::Error::NotPlain { .. })),
            "{quick:?}"
        );
        assert!(
            found.iter().any(|(n, i)| n == "build" && i.is_ok()),
            "the others are not hidden"
        );
    }

    #[test]
    fn a_definition_renders_as_the_file_a_person_would_write_and_saves_like_one() {
        let d = tempfile::tempdir().unwrap();
        let from_file = definition(QUICK).unwrap();
        let text = render(&from_file).unwrap();
        // The same data, in the readable order: label before steps, name before the rest of a step.
        assert_eq!(definition(&text).unwrap(), from_file);
        assert!(text.find("label").unwrap() < text.find("steps").unwrap());
        assert!(
            text.contains("name: author") && text.contains("{task}"),
            "{text}"
        );
        let name_first = text.find("name: author").unwrap() < text.find("session").unwrap();
        assert!(name_first, "{text}");
        // A field the list does not know goes after the known ones, never before `name`.
        let extra =
            render(&definition("steps:\n  - {instrument: true, name: a}\n").unwrap()).unwrap();
        assert!(
            extra.find("name: a").unwrap() < extra.find("instrument").unwrap(),
            "{extra}"
        );
        save(d.path(), Kind::Intent, "quick", &text, false).unwrap();
        assert!(
            own_source(d.path(), Kind::Intent, "quick")
                .unwrap()
                .is_some()
        );
        // A definition the loader rejects is refused with its reason, as the text would be.
        let mut bad = from_file.clone();
        bad["steps"].as_array_mut().unwrap().pop();
        let e = save(
            d.path(),
            Kind::Intent,
            "other",
            &render(&bad).unwrap(),
            false,
        )
        .unwrap_err();
        assert!(e.to_string().contains("review"), "{e}");
    }

    #[test]
    fn the_source_of_an_invalid_own_template_can_be_read_but_not_through_a_link() {
        let (d, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert_eq!(own_source(d.path(), Kind::Intent, "none").unwrap(), None);
        fs::create_dir_all(d.path().join(".orquesta/intents")).unwrap();
        fs::write(file(d.path(), Kind::Intent, "bad"), AUTHOR_ONLY).unwrap();
        assert_eq!(
            own_source(d.path(), Kind::Intent, "bad")
                .unwrap()
                .as_deref(),
            Some(AUTHOR_ONLY)
        );
        let secret = outside.path().join("secret.yaml");
        fs::write(&secret, QUICK).unwrap();
        std::os::unix::fs::symlink(&secret, file(d.path(), Kind::Intent, "link")).unwrap();
        assert_eq!(own_source(d.path(), Kind::Intent, "link").unwrap(), None);
        assert_eq!(own_source(d.path(), Kind::Intent, "../x").unwrap(), None);
        assert!(definition(": : :\n  - [").is_none());
    }

    #[test]
    fn an_own_template_is_deleted_and_the_built_in_it_replaced_comes_back() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), Kind::Intent, "build", QUICK, true).unwrap();
        let label = |d: &Path| {
            let found = intents::list(d).unwrap();
            found
                .iter()
                .find(|(n, _)| n == "build")
                .unwrap()
                .1
                .as_ref()
                .unwrap()
                .label
                .clone()
        };
        assert_eq!(label(d.path()), "Quick");
        delete(d.path(), Kind::Intent, "build").unwrap();
        assert!(!file(d.path(), Kind::Intent, "build").exists());
        assert_eq!(label(d.path()), "Build");
        assert!(
            delete(d.path(), Kind::Intent, "build")
                .unwrap_err()
                .to_string()
                .contains("nothing to delete")
        );
    }

    #[test]
    fn an_intent_an_own_journey_names_is_not_deleted_but_a_journey_is() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), Kind::Intent, "quick", QUICK, false).unwrap();
        save(d.path(), Kind::Journey, "path", JOURNEY, false).unwrap();
        let e = delete(d.path(), Kind::Intent, "quick")
            .unwrap_err()
            .to_string();
        assert!(e.contains("`path`"), "{e}");
        assert!(file(d.path(), Kind::Intent, "quick").exists());
        delete(d.path(), Kind::Journey, "path").unwrap();
        delete(d.path(), Kind::Intent, "quick").unwrap();
        assert!(delete(d.path(), Kind::Intent, "../x").is_err());
    }
}
