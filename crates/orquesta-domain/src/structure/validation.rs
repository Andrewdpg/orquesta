use super::shapes::{Diagrams, Entry, Field, Kind, SectionDiagram, Structure};
use crate::Error;
use crate::error::{FieldReason, R};
use crate::ids::valid_slug;
use orquesta_core::{Discard, Discardable};
use serde::Deserialize;
use std::path::{Component, Path};

/// Parses the structure and validates its shape: each error names the prefix, the type, the section,
/// the field or the path that fails.
pub fn read(text: &str, diagrams: &Diagrams) -> R<Structure> {
    // If the author declared its validators it could write `true`, and the check would measure nothing.
    #[derive(Deserialize)]
    struct Keys {
        diagrams: Option<serde::de::IgnoredAny>,
    }
    let bad = |source| Error::MalformedStructure {
        source: Box::new(source),
    };
    if serde_saphyr::from_str::<Keys>(text)
        .map_err(bad)?
        .diagrams
        .is_some()
    {
        return Err(Error::StructureWithDiagrams);
    }
    let e: Structure = serde_saphyr::from_str(text).map_err(bad)?;
    for (p, x) in &e.prefixes {
        Fmt::parse(&x.format).map_err(|cause| Error::InvalidPrefix {
            prefix: p.clone(),
            cause: Box::new(cause),
        })?;
    }
    for (t, kind) in &e.types {
        validate_kind(&e, t, kind, diagrams)?;
    }
    if e.structure.is_empty() {
        return Err(Error::StructureWithoutEntries);
    }
    validate_entries(&e, &e.structure)?;
    Ok(e)
}

fn validate_kind(e: &Structure, t: &str, kind: &Kind, d: &Diagrams) -> R<()> {
    let is_declared = |p: &str| e.prefixes.contains_key(p);
    if let Some(p) = kind.defines.iter().find(|p| !is_declared(p)) {
        return Err(Error::KindDefinesUnknown {
            kind: t.to_string(),
            prefix: p.clone(),
        });
    }
    for (c, field) in &kind.fields {
        let reason = match (field, field.reference()) {
            (Field::Text(s), _) if s != "text" => FieldReason::Text(s.clone()),
            (_, Some(p)) if !is_declared(p) => FieldReason::MissingReference(p.to_string()),
            (Field::List(v), _) if v.is_empty() => FieldReason::EmptyList,
            _ => continue,
        };
        return Err(Error::InvalidField {
            kind: t.to_string(),
            field: c.clone(),
            reason,
        });
    }
    if kind.sections.is_empty() {
        return Err(Error::KindWithoutSections {
            kind: t.to_string(),
        });
    }
    for (i, s) in kind.sections.iter().enumerate() {
        if kind.sections[..i].iter().any(|x| x.title == s.title) {
            return Err(Error::RepeatedSection {
                kind: t.to_string(),
                section: s.title.clone(),
            });
        }
        if let Some(SectionDiagram::Fixed(f)) = &s.diagram
            && !d.0.contains_key(&f.format)
        {
            let declared: Vec<&str> = d.0.keys().map(String::as_str).collect();
            return Err(Error::UndeclaredFormat {
                kind: t.to_string(),
                section: s.title.clone(),
                format: f.format.clone(),
                declared: declared.iter().map(|v| v.to_string()).collect(),
            });
        }
        // Without any declared format, a required diagram could never be met: better to reject it
        // before the structure is approved.
        if s.requires() == Some(None) && d.0.is_empty() {
            return Err(Error::DiagramWithoutFormats {
                kind: t.to_string(),
                section: s.title.clone(),
            });
        }
    }
    if let Some(n) = &kind.name {
        let rest = pattern(e, kind).map(|(_, _, r)| r);
        if rest
            .is_none_or(|r| r.replacen("{slug}", "", 1).contains(['{', '}']) || !r.ends_with(".md"))
        {
            return Err(Error::InvalidKindName {
                kind: t.to_string(),
                name: n.clone(),
                defines: kind.defines.clone(),
            });
        }
    }
    Ok(())
}

fn validate_entries(e: &Structure, entries: &[Entry]) -> R<()> {
    for to in entries {
        let path = to.path();
        let p = Path::new(path);
        if path.is_empty()
            || !p
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(Error::InvalidStructurePath {
                path: path.to_string(),
            });
        }
        let (kind, children) = match to {
            Entry::File { kind, .. } => (Some(kind), &[][..]),
            Entry::Dir {
                repeated,
                structure,
                ..
            } => (repeated.as_ref().map(|r| &r.kind), &structure[..]),
        };
        if let Some(t) = kind.filter(|t| !e.types.contains_key(*t)) {
            return Err(Error::UnknownEntryKind {
                path: path.to_string(),
                kind: t.to_string(),
            });
        }
        validate_entries(e, children)?;
    }
    Ok(())
}

/// `RF-{nn}` → the text before (`RF-`), the minimum digits (2) and the text after (empty).
pub(super) struct Fmt<'a> {
    before: &'a str,
    digits: usize,
    after: &'a str,
}

impl<'a> Fmt<'a> {
    pub(super) fn parse(format: &'a str) -> R<Self> {
        let bad = || Error::InvalidFormat {
            format: format.to_string(),
        };
        let (before, rest) = format.split_once('{').ok_or_else(bad)?;
        let (ns, after) = rest.split_once('}').ok_or_else(bad)?;
        if before.is_empty()
            || ns.is_empty()
            || !ns.chars().all(|c| c == 'n')
            || after.contains(['{', '}'])
        {
            return Err(bad());
        }
        Ok(Fmt {
            before,
            digits: ns.len(),
            after,
        })
    }

    /// The occurrences in `line`: position, ID, and whether it has the digits the format asks for.
    /// An ID stuck to another word (`XRF-01`, `RF-01a`) does not count.
    pub(super) fn find<'l>(&self, line: &'l str) -> Vec<(usize, &'l str, bool)> {
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        line.match_indices(self.before)
            .filter_map(|(i, _)| {
                let rest = &line[i + self.before.len()..];
                let d = rest.bytes().take_while(u8::is_ascii_digit).count();
                let end = d + self.after.len();
                let es = !word(line[..i].chars().next_back())
                    && d > 0
                    && rest[d..].starts_with(self.after)
                    && !word(rest[end..].chars().next());
                es.then(|| (i, &line[i..i + self.before.len() + end], d >= self.digits))
            })
            .collect()
    }

    pub(super) fn meets(&self, s: &str) -> bool {
        matches!(self.find(s)[..], [(0, id, true)] if id == s)
    }
}

/// The name pattern of a repeated type: the whole pattern, the format of the prefix it starts with,
/// and what follows the ID.
pub(super) fn pattern<'e>(e: &'e Structure, t: &'e Kind) -> Option<(&'e str, Fmt<'e>, &'e str)> {
    let name = t.name.as_deref()?;
    t.defines
        .iter()
        .filter_map(|p| e.prefixes.get(p))
        .find_map(|p| {
            Some((
                name,
                Fmt::parse(&p.format).discard(Discard::NotTheShape)?,
                name.strip_prefix(p.format.as_str())?,
            ))
        })
}

/// The ID that `file` carries if it meets the pattern (`rest` is what follows the ID in the pattern).
pub(super) fn id_from_name<'a>(f: &Fmt, rest: &str, file: &'a str) -> Option<&'a str> {
    let (0, id, true) = *f.find(file).first()? else {
        return None;
    };
    let tail = &file[id.len()..];
    let ok = match rest.split_once("{slug}") {
        None => tail == rest,
        Some((a, b)) => tail
            .strip_prefix(a)
            .and_then(|c| c.strip_suffix(b))
            .is_some_and(valid_slug),
    };
    ok.then_some(id)
}
