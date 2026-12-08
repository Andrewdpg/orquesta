use crate::Error;
use crate::error::R;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// A code block of the format inside the section.
    Embedded,
    /// A markdown link from the section to a file in the project.
    Reference,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    pub mode: Mode,
    /// `{file}` is replaced by the diagram path, relative to the project root.
    pub validate: String,
}

/// A minimal structure with each field shape, for the prompt of the step that proposes it. Without
/// diagrams, because formats change per project. A test checks that it is read.
pub const EXAMPLE: &str = r#"name: example-design
description: "Who the deliverable is for and what it answers."
prefixes:
  FR: { format: "FR-{nn}", name: Functional requirement }
  DD: { format: "DD-{nn}", name: Design decision }
types:
  INDEX:
    sections:
      - { title: Nomenclature, guide: "Each prefix with its meaning and an example." }
  REQUIREMENTS:
    defines: [FR]
    sections:
      - { title: Functional requirements, guide: "One per FR, with a verifiable acceptance criterion." }
  DECISION:
    name: "DD-{nn}-{slug}.md"
    defines: [DD]
    fields:
      state: [proposed, approved, discarded]
      reason: text
      replaces: [DD]
    sections:
      - { title: Context, guide: "What forced the decision." }
      - { title: Decision, guide: "What was chosen and why, in full prose." }
structure:
  - { file: README.md, kind: INDEX }
  - { file: 01-requirements.md, kind: REQUIREMENTS }
  - { dir: decisions/, kind: DECISION, count: "1..*" }
"#;

/// The accepted diagram formats, from `.orquesta/diagrams.yaml` or from a catalog template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagrams(pub BTreeMap<String, Format>);

impl Diagrams {
    /// In the form that `read_diagrams` reads: this is how they are frozen when the structure is proposed.
    pub fn to_yaml(&self) -> R<String> {
        #[derive(Serialize)]
        struct File<'a> {
            diagrams: &'a BTreeMap<String, Format>,
        }
        serde_saphyr::to_string(&File { diagrams: &self.0 }).map_err(|source| {
            Error::DiagramsNotSerializable {
                source: Box::new(source),
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Structure {
    pub name: String,
    pub description: String,
    /// The catalog template the author started from, if they started from one.
    #[serde(default)]
    pub part_of: Option<String>,
    pub prefixes: BTreeMap<String, Prefix>,
    pub types: BTreeMap<String, Kind>,
    pub structure: Vec<Entry>,
    /// Warning only: a cap that halted would push people to cut prose (design, "line cap").
    #[serde(default)]
    pub line_cap: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prefix {
    /// `"RF-{nn}"`: one `n` per minimum digit.
    pub format: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    pub sections: Vec<Section>,
    #[serde(default)]
    pub defines: Vec<String>,
    /// File name pattern of a repeated kind: it starts with the ID (`"DD-{nn}-{slug}.md"`).
    #[serde(default)]
    pub name: Option<String>,
    /// They go as frontmatter; all are required.
    #[serde(default)]
    pub fields: BTreeMap<String, Field>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub title: String,
    pub guide: String,
    #[serde(default)]
    pub diagram: Option<SectionDiagram>,
}

impl Section {
    /// `None` if it does not require a diagram; `Some(None)` if any declared format is valid.
    pub(super) fn requires(&self) -> Option<Option<&str>> {
        match &self.diagram {
            Some(SectionDiagram::Simple(Requirement::Required)) => Some(None),
            Some(SectionDiagram::Fixed(f)) if f.required => Some(Some(&f.format)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Requirement {
    Required,
    Optional,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum SectionDiagram {
    Simple(Requirement),
    Fixed(FixedDiagram),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixedDiagram {
    pub required: bool,
    pub format: String,
}

/// `text`, a closed list of values, or a reference to a prefix (`[DD]`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Field {
    Text(String),
    List(Vec<String>),
}

impl Field {
    /// A list with a single element is a reference: a closed list of one value would choose nothing.
    pub(super) fn reference(&self) -> Option<&str> {
        match self {
            Field::List(v) if v.len() == 1 => Some(&v[0]),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawEntry")]
pub enum Entry {
    File {
        file: String,
        kind: String,
    },
    /// A folder types the class of files it contains and how many there are, and it may also hold
    /// fixed files and folders inside.
    Dir {
        dir: String,
        repeated: Option<Repeated>,
        structure: Vec<Entry>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repeated {
    pub kind: String,
    pub count: Count,
}

impl Entry {
    pub(super) fn path(&self) -> &str {
        match self {
            Entry::File { file, .. } => file,
            Entry::Dir { dir, .. } => dir,
        }
    }
}

// As it is written in the YAML. It is converted to `Entry` by hand, because an `untagged` enum hides
// the reason for the error: the message says that no variant matches.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    file: Option<String>,
    dir: Option<String>,
    kind: Option<String>,
    count: Option<Count>,
    #[serde(default)]
    structure: Vec<Entry>,
}

impl TryFrom<RawEntry> for Entry {
    type Error = Error;
    fn try_from(c: RawEntry) -> R<Self> {
        match (c.file, c.dir, c.kind) {
            (Some(a), None, Some(kind)) if c.count.is_none() && c.structure.is_empty() => {
                Ok(Entry::File { file: a, kind })
            }
            (Some(file), None, None) => Err(Error::FileWithoutKind { file }),
            (Some(file), None, _) => Err(Error::FileWithDirFields { file }),
            (None, Some(dir), kind) => {
                let repeated = match (kind, c.count) {
                    (Some(kind), Some(count)) => Some(Repeated { kind, count }),
                    (Some(kind), None) => {
                        return Err(Error::DirWithoutCount { dir, kind });
                    }
                    (None, Some(_)) => {
                        return Err(Error::DirWithoutKind { dir });
                    }
                    (None, None) if c.structure.is_empty() => {
                        return Err(Error::DirWithoutContent { dir });
                    }
                    (None, None) => None,
                };
                Ok(Entry::Dir {
                    dir,
                    repeated,
                    structure: c.structure,
                })
            }
            _ => Err(Error::EntryWithoutShape),
        }
    }
}

/// `"3"`, `"1..4"` o `"1..*"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Count {
    pub min: usize,
    pub max: Option<usize>,
}

impl TryFrom<String> for Count {
    type Error = Error;
    fn try_from(s: String) -> R<Self> {
        let bad = || Error::InvalidCount { count: s.clone() };
        let n = |x: &str| x.parse::<usize>().map_err(|_| bad());
        let (min, max) = match s.split_once("..") {
            None => (n(&s)?, Some(n(&s)?)),
            Some((a, "*")) => (n(a)?, None),
            Some((a, b)) => (n(a)?, Some(n(b)?)),
        };
        if max.is_some_and(|m| m < min || m == 0) {
            return Err(bad());
        }
        Ok(Count { min, max })
    }
}

impl Count {
    pub(super) fn allows(&self, n: usize) -> bool {
        n >= self.min && self.max.is_none_or(|m| n <= m)
    }
}

impl std::fmt::Display for Count {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.max {
            Some(m) if m == self.min => write!(f, "{m}"),
            Some(m) => write!(f, "{}..{m}", self.min),
            None => write!(f, "{}..*", self.min),
        }
    }
}
