//! The domain error: each variant says which data does not meet the rule and keeps the usual message.

pub mod combination;

use crate::dag;
use std::path::PathBuf;

// Why some variants carry a `PathBuf`: the domain parses role, template and question files it is
// handed as text; the path only says which file the message is about, the domain never opens it.

/// The result of the domain rules.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "domain")]
pub enum Error {
    #[error(transparent)]
    // harness
    // roles
    // templates
    // findings
    // divergence
    // research
    // decisions
    // structure: entries and counts
    // structure: formats
    // structure: validation
    // combination
    // dependencies and aggregate
    // A wrapper is not classified: it has the kind of what it wraps.
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),

    #[error("unknown harness `{name}`: claude, opencode or agy")]
    #[es("arnés desconocido `{name}`: claude, opencode o agy")]
    #[kind(Invalid)]
    UnknownHarness { name: String },

    // --- roles ---
    #[error("{path}: frontmatter is missing")]
    #[es("{path}: falta el frontmatter")]
    #[kind(Invalid)]
    RoleWithoutFrontmatter { path: PathBuf },
    #[error("{path}: frontmatter is not closed")]
    #[es("{path}: el frontmatter no se cierra")]
    #[kind(Invalid)]
    RoleFrontmatterUnclosed { path: PathBuf },
    #[error("{path}: malformed frontmatter: {source}")]
    #[es("{path}: frontmatter mal formado: {source}")]
    #[kind(Invalid)]
    MalformedFrontmatterRole {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("{path}: `name` is missing")]
    #[es("{path}: falta `name`")]
    #[kind(Invalid)]
    RoleWithoutName { path: PathBuf },
    #[error("{path}: invalid `name` `{name}`: only letters, digits, `-` and `_`")]
    #[es("{path}: `name` inválido `{name}`: solo letras, números, `-` y `_`")]
    #[kind(Invalid)]
    InvalidRoleName { path: PathBuf, name: String },
    #[error("{path}: `description` is missing")]
    #[es("{path}: falta `description`")]
    #[kind(Invalid)]
    RoleWithoutDescription { path: PathBuf },

    // --- templates ---
    #[error("{path}: malformed YAML: {source}")]
    #[es("{path}: YAML mal formado: {source}")]
    #[kind(Invalid)]
    YamlTemplate {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("{}: `name: {found}` does not match the file `{name}`", .path.display())]
    #[es("{}: `name: {found}` no coincide con el archivo `{name}`", .path.display())]
    #[kind(Invalid)]
    TemplateNameMismatch {
        path: PathBuf,
        name: String,
        found: String,
    },
    #[error("{}: `phase: {found}` must be text", .path.display())]
    #[es("{}: `phase: {found}` tiene que ser texto", .path.display())]
    #[kind(Invalid)]
    TemplatePhaseNotText { path: PathBuf, found: String },
    #[error("{}: `confirmed: {found}` must be true or false", .path.display())]
    #[es("{}: `confirmed: {found}` tiene que ser true o false", .path.display())]
    #[kind(Invalid)]
    TemplateConfirmedNotBool { path: PathBuf, found: String },
    #[error("invalid template name `{name}`: only letters, digits, `-` and `_`")]
    #[es("nombre de plantilla inválido `{name}`: solo letras, números, `-` y `_`")]
    #[kind(Invalid)]
    InvalidTemplateName { name: String },

    // --- findings ---
    #[error("the review is empty")]
    #[es("la revisión está vacía")]
    #[kind(Invalid)]
    EmptyReview,
    #[error("says `No findings.` but the section `## Claims reviewed` is missing")]
    #[es("dice `No findings.` pero falta la sección `## Claims reviewed`")]
    #[kind(Invalid)]
    ReviewWithoutClaims,
    #[error(
        "has no findings `## N. Title` and no `No findings.` line with the section `## Claims reviewed`"
    )]
    #[es(
        "no tiene hallazgos `## N. Title` ni la línea `No findings.` con la sección `## Claims reviewed`"
    )]
    #[kind(Invalid)]
    ReviewWithoutFindings,
    #[error("findings must be numbered from 1 without gaps: finding {expected} is `## {found}.`")]
    #[es("los hallazgos van numerados desde 1 sin saltos: el {expected}.º es `## {found}.`")]
    #[kind(Invalid)]
    UnorderedFindings { expected: usize, found: usize },
    #[error("finding {number} is missing {lack}", lack = .lack.join(", "))]
    #[es("al hallazgo {number} le falta {lack}", lack = .lack.join(", "))]
    #[kind(Invalid)]
    IncompleteFinding { number: usize, lack: Vec<String> },
    #[error("answers to findings {numbers} are missing", numbers = .numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    #[es("falta responder los hallazgos {numbers}", numbers = .numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    #[kind(Invalid)]
    MissingAnswers { numbers: Vec<usize> },
    #[error("you answered findings {numbers} more than once", numbers = .numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    #[es("respondiste más de una vez los hallazgos {numbers}", numbers = .numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    #[kind(Invalid)]
    RepeatedAnswers { numbers: Vec<usize> },
    #[error("the review has {total} findings and you answered {numbers}", numbers = .numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    #[es("la revisión tiene {total} hallazgos y respondiste los {numbers}", numbers = .numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))]
    #[kind(Invalid)]
    AnswersOutside { total: usize, numbers: Vec<usize> },

    // --- divergence ---
    #[error("section `{section}` is missing")]
    #[es("falta la sección `{section}`")]
    #[kind(Invalid)]
    DivergenceWithoutSection { section: &'static str },
    #[error("section `{section}` is empty")]
    #[es("la sección `{section}` está vacía")]
    #[kind(Invalid)]
    DivergenceEmptySection { section: &'static str },
    #[error("pair `{a} / {b}` is not two proposals from this step")]
    #[es("el par `{a} / {b}` no es de dos propuestas de este paso")]
    #[kind(Invalid)]
    DivergenceForeignPair { a: String, b: String },
    #[error("pair `{pair}` is missing **Difference.**")]
    #[es("al par `{pair}` le falta **Difference.**")]
    #[kind(Invalid)]
    DivergenceWithoutDifference { pair: String },
    #[error("the verdict of pair `{pair}` is `{verdict}`: it must be `distinct` or `variants`")]
    #[es("el veredicto del par `{pair}` es `{verdict}`: va `distinct` o `variants`")]
    #[kind(Invalid)]
    DivergenceInvalidVerdict { pair: String, verdict: String },
    #[error("pair `{pair}` is missing **Verdict.**")]
    #[es("al par `{pair}` le falta **Verdict.**")]
    #[kind(Invalid)]
    DivergenceWithoutVerdict { pair: String },
    #[error("pair `{a} / {b}` is missing")]
    #[es("falta el par `{a} / {b}`")]
    #[kind(Invalid)]
    DivergenceMissingPair { a: String, b: String },
    #[error("pair `{a} / {b}` appears {times} times")]
    #[es("el par `{a} / {b}` está {times} veces")]
    #[kind(Invalid)]
    DivergenceRepeatedPair { a: String, b: String, times: usize },

    // --- research ---
    #[error("malformed map: {source}")]
    #[es("mapa mal formado: {source}")]
    #[kind(Invalid)]
    MalformedMap {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("the map needs at least one area")]
    #[es("el mapa necesita al menos un área")]
    #[kind(Invalid)]
    MapWithoutAreas,
    #[error("area `{name}` must use lowercase letters, digits and `-`")]
    #[es("el área `{name}` va en minúsculas, dígitos y `-`")]
    #[kind(Invalid)]
    InvalidAreaName { name: String },
    #[error("area `{name}` appears {times} times")]
    #[es("el área `{name}` está {times} veces")]
    #[kind(Invalid)]
    RepeatedArea { name: String, times: usize },
    #[error("area `{name}` is `no_aplica` and does not say why")]
    #[es("el área `{name}` es `no_aplica` y no dice por qué")]
    #[kind(Invalid)]
    AreaNotApplicableWithoutReason { name: String },
    #[error("area `{name}` is `verificada` and does not say why its evidence still holds")]
    #[es("el área `{name}` es `verificada` y no dice por qué su evidencia sigue valiendo")]
    #[kind(Invalid)]
    VerifiedAreaWithoutReason { name: String },
    #[error(
        "area `{name}` names the model `{model}`, which is not valid: 1 to 200 visible characters"
    )]
    #[es(
        "el área `{name}` nombra el modelo `{model}`, que no es válido: de 1 a 200 caracteres visibles"
    )]
    #[kind(Invalid)]
    InvalidAreaModel { name: String, model: String },
    #[error(
        "area `{name}` says it came from `{origin}`, which is not a name: lowercase letters, digits and `-`"
    )]
    #[es(
        "el área `{name}` dice venir de `{origin}`, que no es un nombre: minúsculas, dígitos y `-`"
    )]
    #[kind(Invalid)]
    InvalidAreaOrigin { name: String, origin: String },
    #[error("area `{name}` is `research` and has no questions")]
    #[es("el área `{name}` es `research` y no tiene preguntas")]
    #[kind(Invalid)]
    AreaWithoutQuestions { name: String },
    #[error("has no findings `## H-n. Title`")]
    #[es("no tiene hallazgos `## H-n. Title`")]
    #[kind(Invalid)]
    FindingsWithoutSections,
    #[error(
        "findings must be numbered `H-n` from 1 without gaps: finding {expected} is `H-{found}`"
    )]
    #[es("los hallazgos van numerados `H-n` desde 1 sin saltos: el {expected}.º es `H-{found}`")]
    #[kind(Invalid)]
    UnorderedResearchFindings { expected: usize, found: usize },
    #[error("H-{number} is missing {lack}", lack = .lack.join(", "))]
    #[es("a H-{number} le falta {lack}", lack = .lack.join(", "))]
    #[kind(Invalid)]
    FindingWithoutLabels { number: usize, lack: Vec<String> },
    #[error(
        "H-{number}: source `{value}` is not an http(s) link, a project path, or `person: <name> (stakeholder | representative)`"
    )]
    #[es(
        "H-{number}: la fuente `{value}` no es un enlace http(s), una ruta del proyecto ni `person: <name> (stakeholder | representative)`"
    )]
    #[kind(Invalid)]
    InvalidSource { number: usize, value: String },
    #[error("H-{number}: a person-type source does not accept a quote")]
    #[es("H-{number}: una fuente de tipo persona no admite cita")]
    #[kind(Invalid)]
    PersonWithQuote { number: usize },
    #[error("H-{number}: the quote is empty")]
    #[es("H-{number}: la cita está vacía")]
    #[kind(Invalid)]
    EmptyQuote { number: usize },

    // --- decisions ---
    #[error("invalid level `{level}`: use short, partial or free")]
    #[es("nivel `{level}` inválido: usa short, partial o free")]
    #[kind(Invalid)]
    InvalidLevel { level: String },
    #[error("`{}` malformed: {source}", .origin.display())]
    #[es("`{}` mal formado: {source}", .origin.display())]
    #[kind(Invalid)]
    MalformedQuestions {
        origin: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("question {number} is empty")]
    #[es("la pregunta {number} está vacía")]
    #[kind(Invalid)]
    EmptyQuestion { number: usize },
    #[error("question {number} with `inherits` may only carry `inherits`, `level` and `depends`")]
    #[es("la pregunta {number} con `inherits` solo lleva `inherits`, `level` y `depends`")]
    #[kind(Invalid)]
    InheritedQuestionWithFields { number: usize },
    #[error("question {number} does not say what it depends on")]
    #[es("la pregunta {number} no dice de qué depende")]
    #[kind(Invalid)]
    QuestionWithoutDepends { number: usize },
    #[error(
        "question {number} has `is_discovered` and `answers` together: one is researched, the other is free-form"
    )]
    #[es(
        "la pregunta {number} trae `is_discovered` y `answers` juntos: una se investiga, la otra es libre"
    )]
    #[kind(Invalid)]
    QuestionTwoShapes { number: usize },
    #[error("id `{id}` is repeated")]
    #[es("el id `{id}` está repetido")]
    #[kind(Invalid)]
    RepeatedId { id: String },
    #[error("id `{id}` is not `Q-n`")]
    #[es("el id `{id}` no es `Q-n`")]
    #[kind(Invalid)]
    InvalidId { id: String },
    #[error("`{}`: {cause}", .origin.display())]
    #[es("`{}`: {cause}", .origin.display())]
    #[kind(wrap = cause)]
    InvalidQuestions { origin: PathBuf, cause: Box<Error> },

    // --- structure: entries and counts ---
    #[error("file `{file}` does not declare `kind`")]
    #[es("el archivo `{file}` no declara `kind`")]
    #[kind(Invalid)]
    FileWithoutKind { file: String },
    #[error("file `{file}` carries neither `count` nor `structure`: those belong to a folder")]
    #[es("el archivo `{file}` no lleva `count` ni `structure`: eso es de una carpeta")]
    #[kind(Invalid)]
    FileWithDirFields { file: String },
    #[error("folder `{dir}` has files of type `{kind}` and does not say how many (`count`)")]
    #[es("la carpeta `{dir}` tiene archivos de tipo `{kind}` y no dice cuántos (`count`)")]
    #[kind(Invalid)]
    DirWithoutCount { dir: String, kind: String },
    #[error("folder `{dir}` has `count` and does not say which `kind`")]
    #[es("la carpeta `{dir}` tiene `count` y no dice de qué `kind`")]
    #[kind(Invalid)]
    DirWithoutKind { dir: String },
    #[error("folder `{dir}` has neither `kind` nor `structure`")]
    #[es("la carpeta `{dir}` no tiene `kind` ni `structure`")]
    #[kind(Invalid)]
    DirWithoutContent { dir: String },
    #[error("each `structure` entry carries `file` or `dir`, not both")]
    #[es("cada entrada de `structure` lleva `file` o `dir`, y no las dos")]
    #[kind(Invalid)]
    EntryWithoutShape,
    #[error("the amount `{count}` must be `3`, `1..4` or `1..*`")]
    #[es("la cantidad `{count}` va como `3`, `1..4` o `1..*`")]
    #[kind(Invalid)]
    InvalidCount { count: String },
    #[error("the diagram formats could not be saved: {source}")]
    #[es("no se pudieron guardar los formatos de diagrama: {source}")]
    #[kind(Invalid)]
    DiagramsNotSerializable {
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },

    // --- structure: formats ---
    #[error("malformed diagrams: {source}")]
    #[es("diagramas mal formados: {source}")]
    #[kind(Invalid)]
    MalformedDiagrams {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("diagrams: format `{format}` must use lowercase letters, digits and `-`")]
    #[es("diagrams: el formato `{format}` va en minúsculas, dígitos y `-`")]
    #[kind(Invalid)]
    InvalidDiagramFormat { format: String },
    #[error(
        "diagrams: the validator of `{format}` has no `{{file}}`; without it, it does not validate the diagram"
    )]
    #[es("diagrams: el validador de `{format}` no tiene `{{file}}`; sin él no valida el diagrama")]
    #[kind(Invalid)]
    ValidatorWithoutFile { format: String },
    #[error("malformed template: {source}")]
    #[es("plantilla mal formada: {source}")]
    #[kind(Invalid)]
    MalformedTemplate {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },

    // --- structure: validation ---
    #[error("malformed structure: {source}")]
    #[es("estructura mal formada: {source}")]
    #[kind(Invalid)]
    MalformedStructure {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error(
        "the structure cannot carry its `diagrams` section: the formats and their validators belong to the operator (`.orquesta/diagrams.yaml`) or to the template; name only formats already declared"
    )]
    #[es(
        "la estructura no puede traer su sección `diagrams`: los formatos y sus validadores son del operador (`.orquesta/diagrams.yaml`) o de la plantilla; nombra solo formatos ya declarados"
    )]
    #[kind(Invalid)]
    StructureWithDiagrams,
    #[error("prefix `{prefix}`: {cause}")]
    #[es("prefijo `{prefix}`: {cause}")]
    #[kind(wrap = cause)]
    InvalidPrefix { prefix: String, cause: Box<Error> },
    #[error("kind `{kind}`: defines `{prefix}`, which is not in `prefijos`")]
    #[es("tipo `{kind}`: define `{prefix}`, que no está en `prefijos`")]
    #[kind(Invalid)]
    KindDefinesUnknown { kind: String, prefix: String },
    #[error(
        "kind `{kind}`, field `{field}`: must be `text`, a list of values or `[PREFIX]`, and says {reason}"
    )]
    #[es(
        "tipo `{kind}`, campo `{field}`: va `text`, una lista de valores o `[PREFIX]`, y dice {reason}"
    )]
    #[kind(Invalid)]
    InvalidField {
        kind: String,
        field: String,
        reason: FieldReason,
    },
    #[error("kind `{kind}`: has no sections")]
    #[es("tipo `{kind}`: no tiene secciones")]
    #[kind(Invalid)]
    KindWithoutSections { kind: String },
    #[error("kind `{kind}`: section `{section}` is repeated")]
    #[es("tipo `{kind}`: la sección `{section}` está repetida")]
    #[kind(Invalid)]
    RepeatedSection { kind: String, section: String },
    #[error(
        "kind `{kind}`, section `{section}`: diagram format `{format}` is not declared; the declared ones are {declared}",
        declared = .declared.join(", ")
    )]
    #[es(
        "tipo `{kind}`, sección `{section}`: el formato de diagrama `{format}` no está declarado; van {declared}",
        declared = .declared.join(", ")
    )]
    #[kind(Invalid)]
    UndeclaredFormat {
        kind: String,
        section: String,
        format: String,
        declared: Vec<String>,
    },
    #[error(
        "kind `{kind}`, section `{section}`: asks for a diagram, but no format is declared (neither in `.orquesta/diagrams.yaml` nor in the `part_of` template)"
    )]
    #[es(
        "tipo `{kind}`, sección `{section}`: pide un diagrama, pero no hay ningún formato declarado (ni en `.orquesta/diagrams.yaml` ni en la plantilla de `part_of`)"
    )]
    #[kind(Invalid)]
    DiagramWithoutFormats { kind: String, section: String },
    #[error(
        "kind `{kind}`: name `{name}` must start with the format of a prefix it defines ({defines}), continue with text and at most one `{{slug}}`, and end in `.md`",
        defines = .defines.join(", ")
    )]
    #[es(
        "tipo `{kind}`: el nombre `{name}` tiene que empezar con el formato de un prefijo que define ({defines}), seguir con texto y a lo sumo un `{{slug}}`, y terminar en `.md`",
        defines = .defines.join(", ")
    )]
    #[kind(Invalid)]
    InvalidKindName {
        kind: String,
        name: String,
        defines: Vec<String>,
    },
    #[error("the path `{path}` of `structure` must be relative and stay inside the deliverable")]
    #[es("la ruta `{path}` de `structure` tiene que ser relativa y quedar dentro del entregable")]
    #[kind(Invalid)]
    InvalidStructurePath { path: String },
    #[error("`structure` declares no file or folder")]
    #[es("`structure` no declara ningún archivo ni carpeta")]
    #[kind(Invalid)]
    StructureWithoutEntries,
    #[error("`{path}` is of kind `{kind}`, which is not in `tipos`")]
    #[es("`{path}` es de tipo `{kind}`, que no está en `tipos`")]
    #[kind(Invalid)]
    UnknownEntryKind { path: String, kind: String },
    #[error(
        "format `{format}` is text, `{{nn}}` (one `n` per minimum digit) and optional text, such as `RF-{{nn}}`"
    )]
    #[es(
        "el formato `{format}` va como texto, `{{nn}}` (una `n` por dígito mínimo) y texto opcional, como `RF-{{nn}}`"
    )]
    #[kind(Invalid)]
    InvalidFormat { format: String },

    // --- combination ---
    #[error(transparent)]
    #[kind(wrap)]
    Combination(#[from] crate::error::combination::CombinationError),

    // --- dependencies ---
    #[error("{}", .problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("{}", orquesta_core::join_messages(problems, locale, "; "))]
    #[kind(Invalid)]
    Dependencies { problems: Vec<dag::Error> },

    // --- aggregate ---
    #[error("{}", .problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("{}", orquesta_core::join_messages(problems, locale, "; "))]
    #[kind(by = Self::worst_kind)]
    Several { problems: Vec<Error> },
}

/// The reason a declared field is not usable, with the usual message fragment.
#[derive(Debug)]
pub enum FieldReason {
    Text(String),
    MissingReference(String),
    EmptyList,
}

impl std::fmt::Display for FieldReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FieldReason::Text(s) => write!(f, "`{s}`"),
            FieldReason::MissingReference(p) => {
                write!(f, "a reference to `{p}`, which is not in `prefijos`")
            }
            FieldReason::EmptyList => write!(f, "an empty list"),
        }
    }
}

impl Error {
    /// An error that groups several is classified by the worst one.
    fn worst_kind(&self) -> orquesta_core::Kind {
        match self {
            Error::Several { problems } => {
                orquesta_core::Kind::worst(problems.iter().map(Error::kind))
            }
            // Only its variant uses it (`#[kind(by = …)]`); no other variant reaches here.
            _ => orquesta_core::Kind::Internal,
        }
    }
}
