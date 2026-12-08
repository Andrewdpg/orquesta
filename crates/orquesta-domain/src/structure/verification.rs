use super::shapes::{Diagrams, Entry, Field, Kind, Mode, Repeated, Structure};
use super::validation::{Fmt, id_from_name, pattern};
use orquesta_core::{Discard, Discardable};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Decision 1 of the design: an ID defines when it opens a heading, the first cell of a table row,
/// or the start of a list item followed by `:` or `—`. Everything else is a reference.
pub(super) fn defines_here(line: &str, pos: usize, largo: usize) -> bool {
    // The ID can be in bold, in italics or in code (`- **RQ-01 — …**`): emphasis does not change
    // where it is, so it is skipped on both sides.
    const EMPHASIS: [char; 3] = ['*', '_', '`'];
    let before = line[..pos].trim_end_matches(EMPHASIS);
    let mark = before.trim();
    let after = line[pos + largo..]
        .trim_start_matches(EMPHASIS)
        .trim_start();
    let separated = before.ends_with(char::is_whitespace);
    let header = separated && (1..=6).contains(&mark.len()) && mark.chars().all(|c| c == '#');
    let cell = mark == "|" && after.starts_with('|');
    let numbered = |m: &str| {
        m.strip_suffix('.')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    let item = separated
        && (mark == "-" || mark == "*" || numbered(mark))
        && (after.starts_with(':') || after.starts_with('—'));
    header || cell || item
}

fn near(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// `---\n…\n---\n` at the start: the frontmatter, if there is any, and the rest.
fn frontmatter(text: &str) -> (Option<&str>, &str) {
    match text
        .strip_prefix("---\n")
        .and_then(|r| r.split_once("\n---\n"))
    {
        Some((f, body)) => (Some(f), body),
        None => (None, text),
    }
}

/// The `## ` sections outside code blocks, each with its content up to the next `#` or `##`.
fn sections(body: &str) -> Vec<(&str, String)> {
    let mut out: Vec<(&str, String)> = Vec::new();
    let (mut code, mut inside) = (false, false);
    for l in body.lines() {
        if !code {
            if let Some(t) = l.strip_prefix("## ") {
                out.push((t.trim(), String::new()));
                inside = true;
                continue;
            }
            if l.starts_with("# ") {
                inside = false;
                continue;
            }
        }
        code ^= near(l);
        if let Some((_, c)) = out.last_mut().filter(|_| inside) {
            c.push_str(l);
            c.push('\n');
        }
    }
    out
}

/// The code blocks with their label (`mermaid` in "```mermaid") and their content.
fn blocks(text: &str) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    let mut current: Option<(&str, String)> = None;
    for l in text.lines() {
        match current.as_mut() {
            None => {
                if let Some(info) = l.trim_start().strip_prefix("```") {
                    current = Some((info.split_whitespace().next().unwrap_or(""), String::new()));
                }
            }
            Some(_) if near(l) => out.extend(current.take()),
            Some((_, c)) => {
                c.push_str(l);
                c.push('\n');
            }
        }
    }
    out
}

/// The targets of Markdown links to local files that are not Markdown: the candidates for a
/// diagram by reference. A link to another document is not one.
fn links(text: &str) -> Vec<&str> {
    text.split("](")
        .skip(1)
        .filter_map(|s| {
            let target = s
                .split(')')
                .next()?
                .split_whitespace()
                .next()?
                .split('#')
                .next()?;
            let other = target.is_empty() || target.contains(':') || target.ends_with(".md");
            (!other).then_some(target)
        })
        .collect()
}

/// `link` from `base`, both relative to the root, without leaving the project or entering the
/// operator's (`.orquesta`) or git's (decision 4).
fn resolve(base: &Path, link: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in base.join(link).components() {
        match c {
            Component::Normal(x) => out.push(x),
            Component::CurDir => {}
            Component::ParentDir if out.pop() => {}
            _ => return None,
        }
    }
    let mut comps = out.components();
    let operator = comps
        .next()
        .is_some_and(|c| c.as_os_str() == orquesta_core::paths::DIR);
    (!operator && !out.components().any(|c| c.as_os_str() == ".git")).then_some(out)
}

/// The deliverable already read: the text of each file, the folders and the names of their files.
/// The paths are relative to the root of the project.
#[derive(Debug, Default, Clone)]
pub struct DeliverableContent {
    pub files: BTreeMap<PathBuf, Result<String, Arc<std::io::Error>>>,
    pub dirs: BTreeSet<PathBuf>,
    pub names: BTreeMap<PathBuf, Vec<String>>,
}

impl DeliverableContent {
    fn is_file(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.contains(path)
    }

    fn read(&self, path: &Path) -> Result<String, Arc<std::io::Error>> {
        self.files.get(path).cloned().unwrap_or_else(|| {
            Err(Arc::new(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "could not be read",
            )))
        })
    }

    /// The names of the files in a folder, regardless of extension.
    fn file_names(&self, dir: &Path) -> Vec<String> {
        self.names.get(dir).cloned().unwrap_or_default()
    }
}

/// The diagram the validator receives. `file` is relative to the root of the project: for an
/// embedded one, a temporary file already written with the block; for one by reference, the linked file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    pub format: String,
    pub file: PathBuf,
}

/// A diagram that the verification leaves for the edge to check: the domain does not write
/// temporary files nor launch validators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingDiagram {
    /// An embedded block: the edge writes it to a temporary file and calls the validator.
    Embedded {
        location: String,
        format: String,
        block: String,
    },
    /// A link to a file in the project: the edge checks that it exists and tries its formats.
    Reference {
        location: String,
        link: String,
        target: PathBuf,
        formats: Vec<String>,
    },
}

/// What the verification produces, in order: errors, notices and diagrams to validate. The edge
/// goes through them in this same order so that the messages come out as always.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Error(String),
    Notice(String),
    Diagram(PendingDiagram),
}

/// Checks the deliverable (relative to the root) against the approved structure. It does not touch
/// the disk: it receives the content already read and returns the errors, the notices and the
/// diagrams that the edge has to validate.
pub fn verify(
    content: &DeliverableContent,
    deliverable: &Path,
    e: &Structure,
    d: &Diagrams,
) -> Vec<Event> {
    let fmts = e
        .prefixes
        .iter()
        .filter_map(|(p, x)| {
            Some((
                p.as_str(),
                x.format.as_str(),
                Fmt::parse(&x.format).discard(Discard::NotTheShape)?,
            ))
        })
        .collect();
    let mut v = Verification {
        content,
        e,
        d,
        fmts,
        events: Vec::new(),
        defined: BTreeMap::new(),
        references: BTreeSet::new(),
    };
    let mut files = Vec::new();
    v.walk(deliverable, &e.structure, &mut files);
    for (path, kind) in files {
        v.file(&path, kind);
    }
    for (id, location) in &v.references {
        if !v.defined.contains_key(id) {
            v.events.push(Event::Error(format!(
                "`{id}`, in {location}, is not defined"
            )));
        }
    }
    for (id, to) in &v.defined {
        if to.len() > 1 {
            v.events.push(Event::Error(format!(
                "`{id}` is defined more than once: in {}",
                to.join(", ")
            )));
        }
    }
    v.events
}

struct Verification<'a> {
    content: &'a DeliverableContent,
    e: &'a Structure,
    d: &'a Diagrams,
    /// Prefix, format as written, and format as read.
    fmts: Vec<(&'a str, &'a str, Fmt<'a>)>,
    events: Vec<Event>,
    /// ID → the files that define it, one per definition.
    defined: BTreeMap<String, Vec<String>>,
    /// (ID, where it appears); in a set so that a hundred mentions of a broken ID give a single error.
    references: BTreeSet<(String, String)>,
}

impl<'a> Verification<'a> {
    fn error(&mut self, message: String) {
        self.events.push(Event::Error(message));
    }

    fn notice(&mut self, message: String) {
        self.events.push(Event::Notice(message));
    }

    fn walk(&mut self, dir: &Path, entries: &'a [Entry], files: &mut Vec<(PathBuf, &'a str)>) {
        for to in entries {
            let r = dir.join(to.path());
            match to {
                Entry::File { kind, .. } if self.content.is_file(&r) => files.push((r, kind)),
                Entry::File { .. } => self.error(format!("missing file `{}`", r.display())),
                Entry::Dir { .. } if !self.content.is_dir(&r) => {
                    self.error(format!("missing folder `{}`", r.display()))
                }
                Entry::Dir {
                    repeated,
                    structure,
                    ..
                } => {
                    self.walk(&r, structure, files);
                    if let Some(rep) = repeated {
                        self.find_repeated(&r, rep, structure, files);
                    }
                }
            }
        }
    }

    /// The `.md` files in the folder that are not fixed entries are of the repeated type.
    fn find_repeated(
        &mut self,
        dir: &Path,
        rep: &'a Repeated,
        fixed: &[Entry],
        files: &mut Vec<(PathBuf, &'a str)>,
    ) {
        let mut names: Vec<String> = self
            .content
            .file_names(dir)
            .into_iter()
            .filter(|n| n.ends_with(".md"))
            .collect();
        names.sort();
        let pattern = pattern(self.e, &self.e.types[&rep.kind]);
        let mut n = 0;
        for name in names {
            let r = dir.join(&name);
            if fixed.iter().any(|f| dir.join(f.path()) == r) {
                continue;
            }
            if let Some((p, f, rest)) = &pattern
                && id_from_name(f, rest, &name).is_none()
            {
                self.error(format!(
                    "`{}`: the name does not meet `{p}`, the one for files of type `{}`",
                    r.display(),
                    rep.kind
                ));
                continue;
            }
            n += 1;
            files.push((r, &rep.kind));
        }
        if !rep.count.allows(n) {
            self.error(format!(
                "the folder `{}` has {n} files of type `{}` and {} are expected",
                dir.display(),
                rep.kind,
                rep.count
            ));
        }
    }

    fn file(&mut self, path: &Path, kind_name: &str) {
        let kind = &self.e.types[kind_name];
        let a = path.display().to_string();
        let text = match self.content.read(path) {
            Ok(t) => t,
            Err(err) => {
                self.error(format!("`{a}`: cannot be read: {err}"));
                return;
            }
        };
        if let Some(cap) = self.e.line_cap {
            let n = text.lines().count();
            if n > cap {
                self.notice(format!("`{a}` has {n} lines and the cap is {cap}: the reviewer should judge whether it is badly split"));
            }
        }
        let (front, body) = frontmatter(&text);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let own = pattern(self.e, kind).and_then(|(_, f, rest)| id_from_name(&f, rest, name));
        if let Some(id) = own {
            self.defined
                .entry(id.into())
                .or_default()
                .push(format!("`{a}`"));
        }
        if own.is_some() || !kind.fields.is_empty() {
            self.fields(&a, kind, front, own);
        }
        self.ids(&a, kind_name, body, own);
        self.sections(&a, path, kind, body);
    }

    fn fields(&mut self, a: &str, kind: &Kind, front: Option<&str>, own: Option<&str>) {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Value {
            One(String),
            Several(Vec<String>),
        }
        let show = |v: Option<&Value>| match v {
            None => "is missing".to_string(),
            Some(Value::One(s)) => format!("says `{s}`"),
            Some(Value::Several(l)) => format!("says `[{}]`", l.join(", ")),
        };
        let Some(front) = front else {
            let fields: Vec<&str> = own
                .map(|_| "id")
                .into_iter()
                .chain(kind.fields.keys().map(String::as_str))
                .collect();
            return self.error(format!(
                "`{a}`: missing the frontmatter (between `---` at the start) with {}",
                fields.join(", ")
            ));
        };
        let values: BTreeMap<String, Value> = match serde_saphyr::from_str(front) {
            Ok(v) => v,
            Err(err) => {
                return self.error(format!("`{a}`: malformed frontmatter: {err}"));
            }
        };
        if let Some(id) = own
            && !matches!(values.get("id"), Some(Value::One(v)) if v == id)
        {
            self.error(format!(
                "`{a}`, field `id`: must be `{id}`, the ID from the name, and {}",
                show(values.get("id"))
            ));
        }
        for (c, field) in &kind.fields {
            let location = format!("`{a}`, field `{c}`");
            let value = values.get(c);
            let expected = match (field, field.reference(), value) {
                (Field::Text(_), _, Some(Value::One(v))) if !v.trim().is_empty() => continue,
                (Field::List(l), None, Some(Value::One(v))) if l.contains(v) => continue,
                (_, Some(p), Some(Value::Several(ids))) => {
                    self.field_references(&location, p, ids);
                    continue;
                }
                (Field::Text(_), ..) => "non-empty text".to_string(),
                (Field::List(_), Some(p), _) => {
                    format!("a list of `{p}` IDs, which may be empty")
                }
                (Field::List(l), None, _) => format!("one of: {}", l.join(", ")),
            };
            self.error(format!(
                "{location}: {} and it should be {expected}",
                show(value)
            ));
        }
    }

    fn field_references(&mut self, location: &str, prefix: &str, ids: &[String]) {
        let Some((_, format, f)) = self.fmts.iter().find(|(p, ..)| *p == prefix) else {
            return;
        };
        for id in ids {
            if f.meets(id) {
                self.references.insert((id.clone(), location.to_string()));
            } else {
                self.events.push(Event::Error(format!(
                    "{location}: `{id}` is not a `{prefix}` ID (`{format}`)"
                )));
            }
        }
    }

    /// The IDs in the body. In code blocks there are only references: a table inside a diagram
    /// defines nothing.
    fn ids(&mut self, a: &str, kind_name: &str, body: &str, own: Option<&str>) {
        let defines = &self.e.types[kind_name].defines;
        let mut code = false;
        for line in body.lines() {
            if near(line) {
                code = !code;
                continue;
            }
            for (p, format, f) in &self.fmts {
                for (pos, id, meets) in f.find(line) {
                    if !meets {
                        self.events.push(Event::Error(format!(
                            "`{a}`: `{id}` does not meet the format `{format}` of `{p}`"
                        )));
                    } else if !code && defines_here(line, pos, id.len()) && Some(id) != own {
                        if !defines.iter().any(|d| d == p) {
                            self.events.push(Event::Error(format!("`{a}`: defines `{id}` and is of type `{kind_name}`, which does not define `{p}`")));
                        }
                        self.defined
                            .entry(id.into())
                            .or_default()
                            .push(format!("`{a}`"));
                    } else {
                        self.references.insert((id.into(), format!("`{a}`")));
                    }
                }
            }
        }
    }

    fn sections(&mut self, a: &str, path: &Path, kind: &Kind, body: &str) {
        let hay = sections(body);
        let mut previous: Option<(usize, &str)> = None;
        for s in &kind.sections {
            let Some(i) = hay.iter().position(|(t, _)| *t == s.title) else {
                self.error(format!("`{a}`: missing the section `## {}`", s.title));
                continue;
            };
            if let Some((j, t)) = previous
                && i < j
            {
                self.error(format!(
                    "`{a}`: the section `## {}` is out of order: it goes after `## {t}`",
                    s.title
                ));
            }
            previous = Some((i, &s.title));
            if without_comments(&hay[i].1).trim().is_empty() {
                self.error(format!("`{a}`, section `## {}`: is empty", s.title));
            } else if let Some(fixed) = s.requires() {
                self.diagram(a, path, &s.title, &hay[i].1, fixed);
            }
        }
    }

    /// An embedded block that fails is an error even if another one is good. A link may point to
    /// something that is not a diagram, so it is enough for a reference format to accept it.
    fn diagram(&mut self, a: &str, path: &Path, title: &str, content: &str, fixed: Option<&str>) {
        let d = self.d;
        let location = format!("`{a}`, section `## {title}`");
        let valid = |m: Mode| -> Vec<&str> {
            d.0.iter()
                .filter(|(f, x)| x.mode == m && fixed.is_none_or(|j| j == *f))
                .map(|(f, _)| f.as_str())
                .collect()
        };
        let (embedded, references) = (valid(Mode::Embedded), valid(Mode::Reference));
        let mut candidates = 0;
        for (format, block) in blocks(content)
            .into_iter()
            .filter(|(f, _)| embedded.contains(f))
        {
            candidates += 1;
            self.events.push(Event::Diagram(PendingDiagram::Embedded {
                location: location.clone(),
                format: format.into(),
                block,
            }));
        }
        let base = path.parent().unwrap_or(Path::new(""));
        for link in links(content)
            .into_iter()
            .filter(|_| !references.is_empty())
        {
            candidates += 1;
            let Some(target) = resolve(base, link) else {
                self.error(format!("{location}: the link `{link}` leaves the project or points to `.orquesta` or `.git`"));
                continue;
            };
            self.events.push(Event::Diagram(PendingDiagram::Reference {
                location: location.clone(),
                link: link.to_string(),
                target,
                formats: references.iter().map(|f| f.to_string()).collect(),
            }));
        }
        if candidates == 0 {
            let declared: Vec<&str> = embedded.into_iter().chain(references).collect();
            self.error(format!(
                "{location}: missing the diagram ({})",
                declared.join(", ")
            ));
        }
    }
}

/// An `<!-- … -->` comment (the guide the template left) does not count as content.
fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("<!--") {
        out.push_str(&rest[..i]);
        rest = rest[i..].find("-->").map_or("", |f| &rest[i + f + 3..]);
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_run_on_in_memory_snapshot_without_touching_disk() {
        let e = crate::structure::read(
            "name: x\ndescription: d\nprefixes: {}\ntypes:\n  A:\n    sections:\n      - { title: T, guide: g }\nstructure:\n  - { file: a.md, kind: A }\n",
            &Diagrams(Default::default()),
        )
        .unwrap();
        let events = verify(
            &DeliverableContent::default(),
            Path::new("doc"),
            &e,
            &Diagrams(Default::default()),
        );
        assert!(
            events
                .iter()
                .any(|ev| matches!(ev, Event::Error(m) if m.contains("missing file")))
        );
    }

    #[test]
    fn id_in_bold_or_code_is_also_defined() {
        // This is how Haiku wrote it in the real test of the cycle: `- **RQ-01 — …**`.
        let defines = |l: &str| defines_here(l, l.find("RQ-01").unwrap(), "RQ-01".len());
        for l in [
            "- **RQ-01 — Multiplicar.**",
            "- `RQ-01`: x",
            "### **RQ-01** Title",
            "| **RQ-01** | x |",
            "1. _RQ-01_: x",
        ] {
            assert!(defines(l), "{l}");
        }
        for l in ["ver **RQ-01** — x", "- depends on **RQ-01**: x"] {
            assert!(!defines(l), "{l}");
        }
    }
}
