//! The errors of the plan's combination (`combination/`): one enum apart so that `Error` stays
//! within the file cap; it is `Error::Combination` and keeps the `domain.` codes.

use crate::Error;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "domain")]
pub enum CombinationError {
    #[error("malformed combination: {source}")]
    #[es("combinación mal formada: {source}")]
    #[kind(Invalid)]
    MalformedCombination {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("the combination has no steps")]
    #[es("la combinación no tiene pasos")]
    #[kind(Invalid)]
    CombinationWithoutSteps,
    #[error("step `{step}`: `measures: true` finds no earlier step with `instrument: true`")]
    #[es("paso `{step}`: `measures: true` no encuentra un paso anterior con `instrument: true`")]
    #[kind(Invalid)]
    MeasuresTrueWithoutInstrument { step: String },
    #[error("step `{step}`: {cause}")]
    #[es("paso `{step}`: {cause}")]
    #[kind(wrap = cause)]
    InStep { step: String, cause: Box<Error> },
    #[error("step `{step}`: `deliverable`: {cause}")]
    #[es("paso `{step}`: `deliverable`: {cause}")]
    #[kind(wrap = cause)]
    InDeliverableStep { step: String, cause: Box<Error> },
    #[error("plan with dependencies: {cause}")]
    #[es("plan con dependencias: {cause}")]
    #[kind(wrap)]
    PlanWithDependencies { cause: Box<Error> },
    #[error("step `{step}`: the name must use lowercase letters, digits and `-`")]
    #[es("paso `{step}`: el nombre va en minúsculas, dígitos y `-`")]
    #[kind(Invalid)]
    InvalidStepName { step: String },
    #[error("step `{step}`: name is repeated")]
    #[es("paso `{step}`: nombre repetido")]
    #[kind(Invalid)]
    RepeatedStepName { step: String },
    #[error("step `{step}`: role `{role}` is not in the catalog (`orquesta roles`)")]
    #[es("paso `{step}`: el rol `{role}` no está en el catálogo (`orquesta roles`)")]
    #[kind(Invalid)]
    UnknownRole { step: String, role: String },
    #[error(
        "step `{step}`: missing `{lack}`; every step that is not an approval runs an agent",
        lack = .lack.join("`, `")
    )]
    #[es(
        "paso `{step}`: le falta `{lack}`; todo paso que no es de aprobación corre un agente",
        lack = .lack.join("`, `")
    )]
    #[kind(Invalid)]
    MissingAgentFields { step: String, lack: Vec<String> },
    #[error(
        "step `{step}`: `map_divergence` cannot be used with `divergence`: they are two modes and a step runs only one"
    )]
    #[es(
        "paso `{step}`: `map_divergence` no va con `divergence`: son dos modos y un paso corre uno solo"
    )]
    #[kind(Invalid)]
    TwoDivergences { step: String },
    #[error(
        "step `{step}`: `produces` names `{path}`, which falls outside its `writes` ({writes}): the step could not write it",
        writes = .writes.join(", ")
    )]
    #[es(
        "paso `{step}`: `produces` nombra `{path}`, que queda fuera de su `writes` ({writes}): el paso no lo podría escribir",
        writes = .writes.join(", ")
    )]
    #[kind(Invalid)]
    ProducesOutsideWrites {
        step: String,
        path: String,
        writes: Vec<String>,
    },
    #[error(
        "step `{step}`: `session: author` needs an earlier step with `session: new` that is neither an instrument nor a divergence"
    )]
    #[es(
        "paso `{step}`: `session: author` necesita antes un paso con `session: new` que no sea instrumento ni divergencia"
    )]
    #[kind(Invalid)]
    AuthorWithoutAuthor { step: String },
    #[error(
        "step `{step}`: `shape: review` needs `writes` with a single directory, where the review goes"
    )]
    #[es(
        "paso `{step}`: `shape: review` necesita `writes` con un solo directorio, donde va la revisión"
    )]
    #[kind(Invalid)]
    ReviewWithoutDir { step: String },
    #[error("step `{step}`: `focus` is only allowed on a step with `shape: review`")]
    #[es("paso `{step}`: `focus` va solo en un paso con `shape: review`")]
    #[kind(Invalid)]
    FocusWithoutReview { step: String },
    #[error("step `{step}`: `decision` is only allowed on a step with `shape: answer`")]
    #[es("paso `{step}`: `decision` va solo en un paso con `shape: answer`")]
    #[kind(Invalid)]
    DecisionWithoutAnswer { step: String },
    #[error(
        "step `{step}`: `measures: {measured}` names no earlier step with `instrument: true`; `measures` is the name of that step (for example `measures: instrument`); `measures: true` is accepted as a shortcut for the nearest instrument"
    )]
    #[es(
        "paso `{step}`: `measures: {measured}` no nombra un paso anterior con `instrument: true`; `measures` es el nombre de ese paso (por ejemplo `measures: instrument`); `measures: true` se acepta como atajo para el instrumento más cercano"
    )]
    #[kind(Invalid)]
    MeasuresWithoutInstrument { step: String, measured: String },
    #[error("step `{step}`: `{path}` is in both `writes` and `freezes`")]
    #[es("paso `{step}`: `{path}` está en `writes` y en `freezes` a la vez")]
    #[kind(Invalid)]
    WritesAndFreezes { step: String, path: String },
    #[error(
        "step `{step}`: an instrument needs `.orquesta-instrument/` in `writes`, for its manifest"
    )]
    #[es(
        "paso `{step}`: un instrumento necesita `.orquesta-instrument/` en `writes`, para su manifiesto"
    )]
    #[kind(Invalid)]
    InstrumentWithoutDir { step: String },
    #[error(
        "step `{step}`: `mutation: {mutation}` has no `{{files}}`; without it, it would mutate the whole project and not only what the step changed"
    )]
    #[es(
        "paso `{step}`: `mutation: {mutation}` no tiene `{{files}}`; sin él mutaría todo el proyecto y no solo lo que cambió el paso"
    )]
    #[kind(Invalid)]
    MutationWithoutFiles { step: String, mutation: String },
    #[error(
        "step `{step}`: `experiment` needs `measures`, the instrument that measures it earlier (floor rule 3)"
    )]
    #[es(
        "paso `{step}`: `experiment` necesita `measures`, el instrumento que lo mide antes (regla 3 del piso)"
    )]
    #[kind(Invalid)]
    ExperimentWithoutMeasures { step: String },
    #[error("step `{step}`: `mutation` is only allowed on a step with `measures`")]
    #[es("paso `{step}`: `mutation` va solo en un paso con `measures`")]
    #[kind(Invalid)]
    MutationWithoutMeasures { step: String },
    #[error("step `{step}`: `approves: {approves}` names no earlier step")]
    #[es("paso `{step}`: `approves: {approves}` no nombra un paso anterior")]
    #[kind(Invalid)]
    UnknownApproval { step: String, approves: String },
    #[error(
        "step `{step}`: step `{approves}` does not declare `produces`, so there is nothing to approve"
    )]
    #[es(
        "paso `{step}`: el paso `{approves}` no declara `produces`, así que no hay nada que aprobar"
    )]
    #[kind(Invalid)]
    ApprovalWithoutProduces { step: String, approves: String },
    #[error(
        "step `{step}`: `approves` cannot be used with `{field}`: a person approves it and no agent runs"
    )]
    #[es(
        "paso `{step}`: `approves` no va con `{field}`: lo aprueba una persona y no corre ningún agente"
    )]
    #[kind(Invalid)]
    ApprovalWithField { step: String, field: String },
    #[error(
        "step `{step}`: `proposes_structure` needs `writes` with a single directory, where `structure.yaml` goes"
    )]
    #[es(
        "paso `{step}`: `proposes_structure` necesita `writes` con un solo directorio, donde va `structure.yaml`"
    )]
    #[kind(Invalid)]
    ProposesStructureWithoutDir { step: String },
    #[error("step `{step}`: `proposes_structure` cannot be used with `{field}`")]
    #[es("paso `{step}`: `proposes_structure` no va con `{field}`")]
    #[kind(Invalid)]
    ProposesStructureWithField { step: String, field: String },
    #[error("step `{step}`: `structure` needs `deliverable`, the directory it is checked against")]
    #[es(
        "paso `{step}`: `structure` necesita `deliverable`, el directorio que se comprueba contra ella"
    )]
    #[kind(Invalid)]
    StructureWithoutDeliverable { step: String },
    #[error("step `{step}`: `deliverable` needs `structure`, the step that proposed it")]
    #[es("paso `{step}`: `deliverable` necesita `structure`, el paso que la propuso")]
    #[kind(Invalid)]
    DeliverableWithoutStructure { step: String },
    #[error(
        "step `{step}`: `structure: {structure}` names no earlier step with `proposes_structure`"
    )]
    #[es(
        "paso `{step}`: `structure: {structure}` no nombra un paso anterior con `proposes_structure`"
    )]
    #[kind(Invalid)]
    UnknownStructure { step: String, structure: String },
    #[error(
        "step `{step}`: needs an earlier step with `approves: {structure}`, which freezes the structure"
    )]
    #[es(
        "paso `{step}`: necesita antes un paso con `approves: {structure}`, que congele la estructura"
    )]
    #[kind(Invalid)]
    StructureWithoutApproval { step: String, structure: String },
    #[error("step `{step}`: `structure` cannot be used with `{field}`")]
    #[es("paso `{step}`: `structure` no va con `{field}`")]
    #[kind(Invalid)]
    StructureWithField { step: String, field: String },
    #[error(
        "step `{step}`: `deliverable: {deliverable}` falls outside its `writes` ({writes}): the step could not write it",
        writes = .writes.join(", ")
    )]
    #[es(
        "paso `{step}`: `deliverable: {deliverable}` queda fuera de su `writes` ({writes}): el paso no lo podría escribir",
        writes = .writes.join(", ")
    )]
    #[kind(Invalid)]
    DeliverableOutsideWrites {
        step: String,
        deliverable: String,
        writes: Vec<String>,
    },
    #[error(
        "step `{step}`: `proposes_map` needs `writes` with a single directory, where `map.yaml` goes"
    )]
    #[es(
        "paso `{step}`: `proposes_map` necesita `writes` con un solo directorio, donde va `map.yaml`"
    )]
    #[kind(Invalid)]
    ProposesMapWithoutDir { step: String },
    #[error(
        "step `{step}`: `proposes_map` goes right after a step with `map_divergence`, whose proposals it merges"
    )]
    #[es(
        "paso `{step}`: `proposes_map` va justo después de un paso con `map_divergence`, cuyas propuestas une"
    )]
    #[kind(Invalid)]
    ProposesMapWithoutDivergence { step: String },
    #[error("step `{step}`: `researches: {map}` names no earlier step with `proposes_map`")]
    #[es("paso `{step}`: `researches: {map}` no nombra un paso anterior con `proposes_map`")]
    #[kind(Invalid)]
    UnknownResearch { step: String, map: String },
    #[error("step `{step}`: needs an earlier step with `approves: {map}`, which approves the map")]
    #[es("paso `{step}`: necesita antes un paso con `approves: {map}`, que apruebe el mapa")]
    #[kind(Invalid)]
    ResearchWithoutApproval { step: String, map: String },
    #[error(
        "step `{step}`: `researches` needs `writes` with a single directory, the root of the research: each area goes in `<root>/<area>/`"
    )]
    #[es(
        "paso `{step}`: `researches` necesita `writes` con un solo directorio, la raíz de la investigación: cada área va en `<raíz>/<área>/`"
    )]
    #[kind(Invalid)]
    ResearchWithoutDir { step: String },
    #[error("step `{step}`: `{field}` cannot be used with `{other}`")]
    #[es("paso `{step}`: `{field}` no va con `{other}`")]
    #[kind(Invalid)]
    FieldNotAllowedWith {
        step: String,
        field: String,
        other: String,
    },
    #[error("step `{step}`: approach `{approach}` does not exist; the valid ones are {known}", known = .known.join(", "))]
    #[es("paso `{step}`: el enfoque `{approach}` no existe; van {known}", known = .known.join(", "))]
    #[kind(Invalid)]
    UnknownApproach {
        step: String,
        approach: String,
        known: Vec<String>,
    },
    #[error("step `{step}`: approach `{approach}` is repeated (position {position})")]
    #[es("paso `{step}`: el enfoque `{approach}` está repetido (posición {position})")]
    #[kind(Invalid)]
    RepeatedApproach {
        step: String,
        approach: String,
        position: usize,
    },
    #[error("step `{step}`: `{field}` needs at least 3 distinct approaches and has {count}")]
    #[es("paso `{step}`: `{field}` necesita al menos 3 enfoques distintos y tiene {count}")]
    #[kind(Invalid)]
    FewApproaches {
        step: String,
        field: String,
        count: usize,
    },
    #[error(
        "step `{step}`: `{field}` cannot be used with `{other}`: each approach runs in a new session and writes only its proposal"
    )]
    #[es(
        "paso `{step}`: `{field}` no va con `{other}`: cada enfoque corre en una sesión nueva y escribe solo su propuesta"
    )]
    #[kind(Invalid)]
    DivergenceWithField {
        step: String,
        field: String,
        other: String,
    },
    #[error("`{value}`: {source}")]
    #[es("`{value}`: {source}")]
    #[kind(Invalid)]
    NonCanonicalContext {
        value: String,
        #[source]
        source: std::io::Error,
    },
    #[error("`{path}` is inside the project: the context must come from outside")]
    #[es("`{path}` está adentro del proyecto: el contexto tiene que ser de afuera")]
    #[kind(Invalid)]
    ContextInside { path: String },
    #[error(
        "the path `{path}` must be relative, inside the project, and outside `.orquesta` and `.git`"
    )]
    #[es(
        "la ruta `{path}` tiene que ser relativa, adentro del proyecto y fuera de `.orquesta` y `.git`"
    )]
    #[kind(Invalid)]
    InvalidProjectPath { path: String },
    #[error("scope path `{path}` must be relative, inside the project, without `..` or `.git`")]
    #[es(
        "la ruta de alcance `{path}` tiene que ser relativa, adentro del proyecto, sin `..` ni `.git`"
    )]
    #[kind(Invalid)]
    InvalidScopePath { path: String },
    #[error("step `{step}` writes `{path}`, which the job's scope does not allow")]
    #[es("el paso `{step}` escribe `{path}`, que el alcance del job no permite")]
    #[kind(Invalid)]
    StepWritesOutsideScope { step: String, path: String },
    #[error("step `{step}`: model `{model}` is not valid")]
    #[es("paso `{step}`: el modelo `{model}` no es válido")]
    #[kind(Invalid)]
    InvalidStepModel { step: String, model: String },
    #[error("the plan does not have step `{step}`")]
    #[es("el plan no tiene el paso `{step}`")]
    #[kind(Invalid)]
    UnknownEditStep { step: String },
    #[error("step `{step}` is not an agent step; it has no model")]
    #[es("el paso `{step}` no es un paso de agente; no tiene modelo")]
    #[kind(Invalid)]
    EditStepWithoutAgent { step: String },
    #[error("step `{step}` is already done: cannot change it")]
    #[es("el paso `{step}` ya está hecho: no se puede cambiar")]
    #[kind(Invalid)]
    EditStepDone { step: String },
    #[error("malformed manifest: {source}")]
    #[es("manifiesto mal formado: {source}")]
    #[kind(Invalid)]
    MalformedManifest {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error(
        "the manifest does not declare `paths`: without them there is nothing to freeze for the measured step"
    )]
    #[es(
        "el manifiesto no declara `paths`: sin ellas no hay nada que congelar para el paso medido"
    )]
    #[kind(Invalid)]
    ManifestWithoutPaths,
    #[error("manifest: {cause}")]
    #[es("manifiesto: {cause}")]
    #[kind(wrap)]
    InvalidManifest { cause: Box<Error> },
}

impl CombinationError {
    /// As a domain error, where `.into()` cannot infer the target (`map_err(..)?`).
    pub fn wrap(self) -> Error {
        Error::Combination(self)
    }
}
