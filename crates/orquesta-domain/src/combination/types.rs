use super::paths::project_path;
use super::step::Step;
use crate::CombinationError;
use crate::Error;
use crate::check::Check;
use crate::dag::Graph;
use crate::divergence;
use crate::error::R;
use crate::harness::Harness;
use serde::{Deserialize, Serialize};

/// The combination, already validated. The graph is built once, when it is read, and consumers use it
/// instead of computing it again.
#[derive(Debug, Clone)]
pub struct Combination {
    steps: Vec<Step>,
    graph: Graph,
}

impl PartialEq for Combination {
    fn eq(&self, other: &Self) -> bool {
        self.steps == other.steps
    }
}

impl Combination {
    /// The only construction used in production: it fails if the graph has errors, instead of keeping a
    /// plan that is later used with invalid dependencies silently.
    pub fn from_steps(steps: Vec<Step>) -> R<Combination> {
        let c = Combination::unvalidated(steps);
        if c.graph.errors.is_empty() {
            Ok(c)
        } else {
            Err(Error::Dependencies {
                problems: c.graph.errors,
            })
        }
    }

    fn unvalidated(steps: Vec<Step>) -> Combination {
        let mut c = Combination {
            steps,
            graph: Graph::empty(),
        };
        c.graph = crate::dag::build(&c);
        c
    }

    #[cfg(test)]
    pub(crate) fn from_steps_unvalidated(steps: Vec<Step>) -> Combination {
        Combination::unvalidated(steps)
    }

    /// The validated steps, read-only: there is no way to mutate them without validating again.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Adds a step and returns another validated combination, with the graph recalculated. If the step
    /// breaks the dependencies, it returns the error and the original combination is left untouched.
    pub fn add_step(self, step: Step) -> R<Combination> {
        self.edit_steps(|steps| {
            steps.push(step);
            Ok(())
        })
    }

    /// Applies an edit to the steps and validates the graph again. It is the only way to change the list
    /// after reading it; a combination is never left with the old graph.
    pub fn edit_steps<F>(self, f: F) -> R<Combination>
    where
        F: FnOnce(&mut Vec<Step>) -> R<()>,
    {
        let mut steps = self.steps;
        f(&mut steps)?;
        Combination::from_steps(steps)
    }
}

/// The flat format of the combination in YAML: it is only used to read and write the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "CombinationStep"))]
#[serde(deny_unknown_fields)]
pub struct RawStep {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Harness, model, session and task go on every step that runs an agent, and on no approval step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<Harness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Explicit dependencies of the plan. `None` on all steps keeps the linear chain it always had; if
    /// any step declares it, all of them do, and a root uses `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<String>>,
    /// Without `writes`, the step writes to the whole project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writes: Option<Vec<String>>,
    /// Files the step leaves inside its `writes`: orquesta copies them to `.orquesta/` when it finishes,
    /// which is what an approval step shows and freezes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub produces: Vec<String>,
    /// Files or directories from outside the project, read-only, for the step's agent.
    #[serde(default, rename = "context", skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    /// A specific request for a review, in addition to the evidence rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// The decision that a fix applies with `shape: answer`; it is used to ask for the marks of that
    /// assumption and not the generic list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    /// Person approval step: the name of an earlier step whose output is approved. It runs no agent;
    /// `run` halts there until the person approves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approves: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub freezes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<Check>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<Check>,
    #[serde(default, skip_serializing_if = "DeclaredShape::is_free")]
    pub shape: DeclaredShape,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub instrument: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measures: Option<String>,
    /// The step measures an experiment: it carries `measures`, like everything that measures (rule 3 of the floor).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub experiment: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation: Option<String>,
    /// Approaches of `divergence::APPROACHES`: an independent run for each one, and a judge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub divergence: Option<Vec<String>>,
    /// Approaches of `divergence::MAP_APPROACHES`: an independent run for each one that proposes
    /// what to research, with no judge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_divergence: Option<Vec<String>>,
    /// The step proposes the structure of the deliverable in `<its writes>/structure.yaml`, which becomes
    /// what it produces so that a person approves it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proposes_structure: bool,
    /// The step that proposed the structure this step fulfills; it goes with `deliverable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<String>,
    /// Where this step writes the deliverable that orquesta checks against the approved structure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliverable: Option<String>,
    /// The step joins the proposals of the previous `map_divergence` in `<its writes>/map.yaml`, which
    /// becomes what it produces so that a person approves it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proposes_map: bool,
    /// The step with `proposes_map` whose approved map is researched: one agent per area, each in
    /// `<its writes>/<area>/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub researches: Option<String>,
}

/// Harness, model, session, task and role of the agent that runs a step. `read` guarantees it exists in
/// every step that is not an approval.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentDecl {
    pub harness: Harness,
    pub model: String,
    pub session: Session,
    pub task: String,
    pub role: Option<String>,
}

/// The measurement part of a step: which instrument measures, the mutation it runs, and whether it is an
/// experiment.
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    pub measured: Option<String>,
    pub mutation: Option<String>,
    pub is_experiment: bool,
}

/// The kind of an already validated step. Each variant keeps only the data that kind uses; the
/// combinations that validation accepts all have their variant.
#[derive(Debug, Clone, PartialEq)]
pub enum StepKind {
    /// A person approves it; it runs no agent.
    Approval { approves: String },
    /// A common agent that does not measure, does not instrument, and does not propose a structure or a map.
    Agent(AgentDecl),
    /// An instrument: it leaves its manifest in `INSTRUMENT_DIR`.
    Instrument {
        agent: AgentDecl,
        measurement: Measurement,
        structure: Option<String>,
        deliverable: Option<String>,
    },
    /// An agent that measures an earlier instrument (possibly an experiment with a mutation).
    Measured {
        agent: AgentDecl,
        measurement: Measurement,
    },
    /// One run per approach, creative or map.
    Divergence {
        agent: AgentDecl,
        mode: &'static divergence::Mode,
        approaches: Vec<String>,
    },
    /// Proposes the structure of the deliverable.
    ProposesStructure { agent: AgentDecl },
    /// Writes the deliverable, checked against an approved structure.
    Deliverable {
        agent: AgentDecl,
        measurement: Measurement,
        structure: String,
        deliverable: String,
    },
    /// Joins the proposals of a map divergence.
    ProposesMap { agent: AgentDecl },
    /// Researches an approved map, one agent per area.
    Researches { agent: AgentDecl, map: String },
}

impl StepKind {
    pub fn agent(&self) -> Option<&AgentDecl> {
        match self {
            StepKind::Approval { .. } => None,
            StepKind::Agent(a)
            | StepKind::Instrument { agent: a, .. }
            | StepKind::Measured { agent: a, .. }
            | StepKind::Divergence { agent: a, .. }
            | StepKind::ProposesStructure { agent: a }
            | StepKind::Deliverable { agent: a, .. }
            | StepKind::ProposesMap { agent: a }
            | StepKind::Researches { agent: a, .. } => Some(a),
        }
    }

    fn measurement(&self) -> Option<Measurement> {
        match self {
            StepKind::Instrument { measurement, .. }
            | StepKind::Measured { measurement, .. }
            | StepKind::Deliverable { measurement, .. } => Some(measurement.clone()),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. } => None,
        }
    }

    fn deliverable(&self) -> Option<(&str, &str)> {
        match self {
            StepKind::Deliverable {
                structure,
                deliverable,
                ..
            } => Some((structure, deliverable)),
            StepKind::Instrument {
                structure: Some(structure),
                deliverable: Some(deliverable),
                ..
            } => Some((structure, deliverable)),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Measured { .. }
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. }
            | StepKind::Instrument { .. } => None,
        }
    }
}

/// The data of a step: the fields common to every kind, plus its kind. Not validated: whoever builds them
/// converts them into a [`Step`] with [`Step::validate`].
#[derive(Debug, Clone, PartialEq)]
pub struct StepData {
    pub name: String,
    pub depends_on: Option<Vec<String>>,
    pub writes: Option<Vec<String>>,
    pub produces: Vec<String>,
    pub reads: Vec<String>,
    pub focus: Option<String>,
    pub decision: Option<String>,
    pub freezes: Vec<String>,
    pub before: Vec<Check>,
    pub after: Vec<Check>,
    pub shape: DeclaredShape,
    pub kind: StepKind,
}

impl StepData {
    pub fn agent(&self) -> Option<&AgentDecl> {
        self.kind.agent()
    }

    pub fn agent_mut(&mut self) -> Option<&mut AgentDecl> {
        match &mut self.kind {
            StepKind::Approval { .. } => None,
            StepKind::Agent(a)
            | StepKind::Instrument { agent: a, .. }
            | StepKind::Measured { agent: a, .. }
            | StepKind::Divergence { agent: a, .. }
            | StepKind::ProposesStructure { agent: a }
            | StepKind::Deliverable { agent: a, .. }
            | StepKind::ProposesMap { agent: a }
            | StepKind::Researches { agent: a, .. } => Some(a),
        }
    }

    /// The step whose session the `session: author` steps resume: the first that works with its own session.
    /// An instrument or a divergence runs separately, so they do not count.
    pub fn is_author(&self) -> bool {
        match &self.kind {
            StepKind::Agent(a)
            | StepKind::Measured { agent: a, .. }
            | StepKind::Deliverable { agent: a, .. } => a.session == Session::New,
            StepKind::Approval { .. }
            | StepKind::Instrument { .. }
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. } => false,
        }
    }

    /// An author step can ask: it is not a review, nor one of the phases the design leaves out
    /// (instrument, structure, map, research or divergence). Wider than [`Step::is_author`], which
    /// only looks at whose session it uses.
    pub fn is_authoring(&self) -> bool {
        self.shape != DeclaredShape::Review
            && !matches!(self.kind, StepKind::Instrument { .. })
            && self.divergence_mode().is_none()
            && !matches!(
                self.kind,
                StepKind::ProposesStructure { .. }
                    | StepKind::ProposesMap { .. }
                    | StepKind::Researches { .. }
            )
    }

    /// The mode and the approaches of a divergence step.
    pub fn divergence_mode(&self) -> Option<(&'static divergence::Mode, &[String])> {
        match &self.kind {
            StepKind::Divergence {
                mode, approaches, ..
            } => Some((*mode, approaches)),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Instrument { .. }
            | StepKind::Measured { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::Deliverable { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. } => None,
        }
    }

    pub fn map_file(&self) -> Option<String> {
        let StepKind::ProposesMap { .. } = &self.kind else {
            return None;
        };
        match self.writes.as_deref() {
            Some([d]) => Some(format!("{}/map.yaml", d.trim_end_matches('/'))),
            _ => None,
        }
    }

    pub fn structure_file(&self) -> Option<String> {
        let StepKind::ProposesStructure { .. } = &self.kind else {
            return None;
        };
        match self.writes.as_deref() {
            Some([d]) => Some(format!("{}/structure.yaml", d.trim_end_matches('/'))),
            _ => None,
        }
    }

    pub fn measurement(&self) -> Option<Measurement> {
        self.kind.measurement()
    }

    pub fn declared_deliverable(&self) -> Option<(&str, &str)> {
        self.kind.deliverable()
    }

    pub fn to_raw(&self) -> RawStep {
        let mut c = RawStep {
            name: self.name.clone(),
            role: None,
            harness: None,
            model: None,
            session: None,
            task: None,
            depends_on: self.depends_on.clone(),
            writes: self.writes.clone(),
            produces: self.produces.clone(),
            reads: self.reads.clone(),
            focus: self.focus.clone(),
            decision: self.decision.clone(),
            approves: None,
            freezes: self.freezes.clone(),
            before: self.before.clone(),
            after: self.after.clone(),
            shape: self.shape,
            instrument: false,
            measures: None,
            experiment: false,
            mutation: None,
            divergence: None,
            map_divergence: None,
            proposes_structure: false,
            structure: None,
            deliverable: None,
            proposes_map: false,
            researches: None,
        };
        if let Some(a) = self.kind.agent() {
            c.role = a.role.clone();
            c.harness = Some(a.harness);
            c.model = Some(a.model.clone());
            c.session = Some(a.session);
            c.task = Some(a.task.clone());
        }
        if let Some(m) = self.kind.measurement() {
            c.measures = m.measured;
            c.mutation = m.mutation;
            c.experiment = m.is_experiment;
        }
        if let Some((structure, deliverable)) = self.kind.deliverable() {
            c.structure = Some(structure.to_string());
            c.deliverable = Some(deliverable.to_string());
        }
        match &self.kind {
            StepKind::Approval { approves } => c.approves = Some(approves.clone()),
            StepKind::Instrument { .. } => c.instrument = true,
            StepKind::Divergence {
                mode, approaches, ..
            } => {
                if mode.field == divergence::MAP.field {
                    c.map_divergence = Some(approaches.clone());
                } else {
                    c.divergence = Some(approaches.clone());
                }
            }
            StepKind::ProposesStructure { .. } => c.proposes_structure = true,
            StepKind::ProposesMap { .. } => c.proposes_map = true,
            StepKind::Researches { map, .. } => c.researches = Some(map.clone()),
            StepKind::Agent(_) | StepKind::Measured { .. } | StepKind::Deliverable { .. } => {}
        }
        c
    }
}

impl Serialize for StepData {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_raw().serialize(serializer)
    }
}

/// The combination in its file format, for serializing and deserializing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawCombination {
    pub steps: Vec<RawStep>,
}

impl From<&Combination> for RawCombination {
    fn from(c: &Combination) -> Self {
        RawCombination {
            steps: c.steps.iter().map(|p| p.to_raw()).collect(),
        }
    }
}

impl Serialize for Combination {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        RawCombination::from(self).serialize(serializer)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Session {
    New,
    /// Resumes the author's session: the first step with a new session that is not an instrument.
    Author,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum DeclaredShape {
    #[default]
    Free,
    Review,
    Answer,
}

impl DeclaredShape {
    /// So the default value is not written when saving a combination that a person will read.
    pub(super) fn is_free(&self) -> bool {
        *self == DeclaredShape::Free
    }
}

/// Where the instrument's agent leaves its manifest; orquesta copies it afterwards to `.orquesta/`.
pub const INSTRUMENT_DIR: &str = ".orquesta-instrument";

/// What the instrument's agent writes: which paths are the instrument (they stay frozen for the
/// measured step), how it is built, how it is run, and which controls it has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub paths: Vec<String>,
    pub build: String,
    pub run: String,
    #[serde(default)]
    pub controls: Vec<Check>,
}

pub fn read_manifest(text: &str) -> R<Manifest> {
    let m: Manifest = serde_saphyr::from_str(text).map_err(|source| {
        CombinationError::MalformedManifest {
            source: Box::new(source),
        }
        .wrap()
    })?;
    if m.paths.is_empty() {
        return Err(CombinationError::ManifestWithoutPaths.into());
    }
    for r in &m.paths {
        project_path(r).map_err(|cause| {
            CombinationError::InvalidManifest {
                cause: Box::new(cause),
            }
            .wrap()
        })?;
    }
    Ok(m)
}

/// What the floor and the graph need to know about a step, whether or not it is already validated or
/// is still the raw YAML format. The implementations for `Step` live here; the one for `RawStep`
/// lives in `crudo.rs`, next to the reading of its flags.
pub trait StepView {
    fn name(&self) -> &str;
    fn depends_on(&self) -> Option<&[String]>;
    fn writes(&self) -> Option<&[String]>;
    fn shape(&self) -> DeclaredShape;
    fn session(&self) -> Option<Session>;
    fn approval_of(&self) -> Option<&str>;
    fn is_instrument(&self) -> bool;
    fn proposes_a_map(&self) -> bool;
    fn researched(&self) -> Option<&str>;
    fn measured(&self) -> Option<&str>;
    fn structure(&self) -> Option<&str>;
    fn deliverable(&self) -> Option<&str>;
    fn divergence_mode(&self) -> Option<(&'static divergence::Mode, &[String])>;
    fn is_author(&self) -> bool;
}

impl StepView for Step {
    fn name(&self) -> &str {
        &self.name
    }

    fn depends_on(&self) -> Option<&[String]> {
        self.depends_on.as_deref()
    }

    fn writes(&self) -> Option<&[String]> {
        self.writes.as_deref()
    }

    fn shape(&self) -> DeclaredShape {
        self.shape
    }

    fn session(&self) -> Option<Session> {
        self.agent().map(|a| a.session)
    }

    fn approval_of(&self) -> Option<&str> {
        match &self.kind {
            StepKind::Approval { approves } => Some(approves),
            StepKind::Agent(_)
            | StepKind::Instrument { .. }
            | StepKind::Measured { .. }
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::Deliverable { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. } => None,
        }
    }

    fn is_instrument(&self) -> bool {
        matches!(self.kind, StepKind::Instrument { .. })
    }

    fn proposes_a_map(&self) -> bool {
        matches!(self.kind, StepKind::ProposesMap { .. })
    }

    fn researched(&self) -> Option<&str> {
        match &self.kind {
            StepKind::Researches { map, .. } => Some(map),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Instrument { .. }
            | StepKind::Measured { .. }
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::Deliverable { .. }
            | StepKind::ProposesMap { .. } => None,
        }
    }

    fn measured(&self) -> Option<&str> {
        match &self.kind {
            StepKind::Instrument { measurement, .. }
            | StepKind::Measured { measurement, .. }
            | StepKind::Deliverable { measurement, .. } => measurement.measured.as_deref(),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. } => None,
        }
    }

    fn structure(&self) -> Option<&str> {
        match &self.kind {
            StepKind::Deliverable { structure, .. } => Some(structure),
            StepKind::Instrument {
                structure: Some(structure),
                ..
            } => Some(structure),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Measured { .. }
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. }
            | StepKind::Instrument { .. } => None,
        }
    }

    fn deliverable(&self) -> Option<&str> {
        match &self.kind {
            StepKind::Deliverable { deliverable, .. } => Some(deliverable),
            StepKind::Instrument {
                deliverable: Some(deliverable),
                ..
            } => Some(deliverable),
            StepKind::Approval { .. }
            | StepKind::Agent(_)
            | StepKind::Measured { .. }
            | StepKind::Divergence { .. }
            | StepKind::ProposesStructure { .. }
            | StepKind::ProposesMap { .. }
            | StepKind::Researches { .. }
            | StepKind::Instrument { .. } => None,
        }
    }

    fn divergence_mode(&self) -> Option<(&'static divergence::Mode, &[String])> {
        StepData::divergence_mode(self)
    }

    fn is_author(&self) -> bool {
        StepData::is_author(self)
    }
}
