use super::paths::{ResolvePaths, normalize_context, project_path, without_dot};
use super::raw::{is_raw_author, raw_divergence_mode, raw_map_file, raw_structure_file};
use super::step::Step;
use super::types::{
    AgentDecl, Combination, DeclaredShape, INSTRUMENT_DIR, Measurement, RawCombination, RawStep,
    Session, StepData, StepKind,
};
use crate::CombinationError;
use crate::Error;
use crate::divergence;
use crate::error::R;
use crate::ids::valid_slug;
use crate::roles::RoleCatalog;

struct RoleInputs<'a> {
    roles: &'a [String],
}

/// Parses and validates: each error names the step and the data that fails.
pub fn read(text: &str, catalog: &RoleCatalog, paths: &dyn ResolvePaths) -> R<Combination> {
    let mut raw: RawCombination = serde_saphyr::from_str(text).map_err(|source| {
        CombinationError::MalformedCombination {
            source: Box::new(source),
        }
        .wrap()
    })?;
    if raw.steps.is_empty() {
        return Err(CombinationError::CombinationWithoutSteps.into());
    }
    normalize(&mut raw.steps, Some(paths))?;
    let roles = catalog.names();
    from_raw(raw, RoleInputs { roles: &roles })
}

/// The structure is what the step that proposes it produces: this is how the approval shows
/// it and freezes it. It also resolves `measures: true` and canonicalizes the context.
fn normalize(steps: &mut [RawStep], paths: Option<&dyn ResolvePaths>) -> R<()> {
    for p in steps.iter_mut() {
        for a in [raw_structure_file(p), raw_map_file(p)]
            .into_iter()
            .flatten()
        {
            if !p.produces.contains(&a) {
                p.produces.push(a);
            }
        }
    }
    // A model (or a person) may write `measures: true` to mean "the previous instrument".
    // It is not the canonical format, but the intent is unambiguous: we resolve it to the name of
    // the nearest instrument going backwards. This way the plan does not fail over a YAML convenience.
    for i in 0..steps.len() {
        if steps[i].measures.as_deref() != Some("true") {
            continue;
        }
        let previous = steps[..i]
            .iter()
            .rev()
            .find(|q| q.instrument)
            .map(|q| q.name.clone());
        match previous {
            Some(name) => steps[i].measures = Some(name),
            None => {
                return Err(CombinationError::MeasuresTrueWithoutInstrument {
                    step: steps[i].name.clone(),
                }
                .into());
            }
        }
    }
    if let Some(paths) = paths {
        for p in steps.iter_mut() {
            if p.reads.is_empty() {
                continue;
            }
            p.reads = normalize_context(paths, &p.reads).map_err(|cause| {
                CombinationError::InStep {
                    step: p.name.clone(),
                    cause: Box::new(cause),
                }
                .wrap()
            })?;
        }
    }
    Ok(())
}

fn from_raw(raw: RawCombination, ctx: RoleInputs<'_>) -> R<Combination> {
    // Collects one error per step: whoever fixes the combination (a person or an agent) sees them all
    // at once, instead of discovering them one by one on each attempt.
    let mut errors = Vec::new();
    let mut steps = Vec::with_capacity(raw.steps.len());
    for (i, p) in raw.steps.iter().enumerate() {
        match Step::try_from((p, &raw.steps[..i], ctx.roles)) {
            Ok(step) => steps.push(step),
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        return Err(Error::Several { problems: errors });
    }
    Combination::from_steps(steps).map_err(|cause| {
        CombinationError::PlanWithDependencies {
            cause: Box::new(cause),
        }
        .into()
    })
}

/// Conversion of a raw step into a validated one. It needs the previous steps (for the references
/// to instruments, maps and structure, and for `session: author`) and the role catalog.
impl TryFrom<(&RawStep, &[RawStep], &[String])> for Step {
    type Error = Error;

    fn try_from(
        (raw_step, prior, roles): (&RawStep, &[RawStep], &[String]),
    ) -> Result<Self, Self::Error> {
        convert(raw_step, prior, &RoleInputs { roles })
    }
}

/// The internal route for the domain tests: it builds the model without validating. The production
/// path is always `read`, which converts each step with `TryFrom` and validates the graph.
#[cfg(test)]
pub(crate) fn from_raw_for_test(raw: RawCombination) -> Combination {
    let steps: Vec<Step> = raw
        .steps
        .iter()
        .filter_map(|p| {
            orquesta_core::Discardable::discard(
                step_from_raw(p),
                orquesta_core::Discard::NotTheShape,
            )
        })
        .collect();
    Combination::from_steps_unvalidated(steps)
}

fn convert(p: &RawStep, prior: &[RawStep], ctx: &RoleInputs<'_>) -> R<Step> {
    let n = &p.name;
    if !valid_slug(n) {
        return Err(CombinationError::InvalidStepName { step: n.clone() }.into());
    }
    if prior.iter().any(|q| &q.name == n) {
        return Err(CombinationError::RepeatedStepName { step: n.clone() }.into());
    }
    if let Some(r) = p.role.as_ref().filter(|r| !ctx.roles.contains(r)) {
        return Err(CombinationError::UnknownRole {
            step: n.clone(),
            role: r.clone(),
        }
        .into());
    }
    if let Some(a) = &p.approves {
        return convert_approval(p, a, prior);
    }
    require_agent_fields(p)?;
    if p.divergence.is_some() && p.map_divergence.is_some() {
        return Err(CombinationError::TwoDivergences { step: n.clone() }.into());
    }
    if let Some((mode, d)) = raw_divergence_mode(p) {
        validate_divergence(p, mode, d)?;
    }
    validate_structure(p, prior)?;
    validate_research(p, prior)?;
    validate_paths(p)?;
    validate_shape(p, prior)?;
    validate_writes_and_freezes(p)?;
    validate_instrument_and_mutation(p)?;
    step_from_raw(p)
}

/// Each path of the step falls inside the project, and what it produces falls inside what it writes.
fn validate_paths(p: &RawStep) -> R<()> {
    let n = &p.name;
    for path in p
        .writes
        .iter()
        .flatten()
        .chain(&p.freezes)
        .chain(&p.produces)
    {
        project_path(path).map_err(|cause| {
            CombinationError::InStep {
                step: n.clone(),
                cause: Box::new(cause),
            }
            .wrap()
        })?;
    }
    if let Some(writes) = &p.writes
        && let Some(r) = p.produces.iter().find(|r| {
            !writes
                .iter()
                .any(|e| without_dot(r).starts_with(without_dot(e)))
        })
    {
        return Err(CombinationError::ProducesOutsideWrites {
            step: n.clone(),
            path: r.clone(),
            writes: writes.clone(),
        }
        .into());
    }
    Ok(())
}

/// What the step declares about how it runs: session, shape, focus, decision and measurement.
fn validate_shape(p: &RawStep, prior: &[RawStep]) -> R<()> {
    let n = &p.name;
    if p.session == Some(Session::Author) && !prior.iter().any(is_raw_author) {
        return Err(CombinationError::AuthorWithoutAuthor { step: n.clone() }.into());
    }
    if p.shape == DeclaredShape::Review && p.writes.as_ref().map_or(0, Vec::len) != 1 {
        return Err(CombinationError::ReviewWithoutDir { step: n.clone() }.into());
    }
    if p.focus.is_some() && p.shape != DeclaredShape::Review {
        return Err(CombinationError::FocusWithoutReview { step: n.clone() }.into());
    }
    if p.decision.is_some() && p.shape != DeclaredShape::Answer {
        return Err(CombinationError::DecisionWithoutAnswer { step: n.clone() }.into());
    }
    if let Some(m) = &p.measures
        && !prior.iter().any(|q| &q.name == m && q.instrument)
    {
        return Err(CombinationError::MeasuresWithoutInstrument {
            step: n.clone(),
            measured: m.clone(),
        }
        .into());
    }
    Ok(())
}

/// An instrument may come before, not necessarily immediately before: a rubric is defined at the
/// start and the report it measures arrives after the research. The "fail-before" gate runs
/// when the instrument runs; the steps do not need to be adjacent.
fn validate_writes_and_freezes(p: &RawStep) -> R<()> {
    let n = &p.name;
    let clean = |r: &String| r.trim_end_matches('/').trim_start_matches("./").to_string();
    if let Some(r) = p
        .writes
        .iter()
        .flatten()
        .map(clean)
        .find(|r| p.freezes.iter().map(clean).any(|c| &c == r))
    {
        return Err(CombinationError::WritesAndFreezes {
            step: n.clone(),
            path: r.clone(),
        }
        .into());
    }
    Ok(())
}

/// An instrument goes with its directory; a mutation and an experiment go with their measurement.
fn validate_instrument_and_mutation(p: &RawStep) -> R<()> {
    let n = &p.name;
    if p.instrument
        && !p
            .writes
            .iter()
            .flatten()
            .any(|r| r.trim_end_matches('/') == INSTRUMENT_DIR)
    {
        return Err(CombinationError::InstrumentWithoutDir { step: n.clone() }.into());
    }
    if let Some(m) = p.mutation.as_ref().filter(|m| !m.contains("{files}")) {
        return Err(CombinationError::MutationWithoutFiles {
            step: n.clone(),
            mutation: m.clone(),
        }
        .into());
    }
    if p.experiment && p.measures.is_none() {
        return Err(CombinationError::ExperimentWithoutMeasures { step: n.clone() }.into());
    }
    if p.mutation.is_some() && p.measures.is_none() {
        return Err(CombinationError::MutationWithoutMeasures { step: n.clone() }.into());
    }
    Ok(())
}

/// A step that approves a gate: it declares no agent, only which gate it answers.
fn convert_approval(p: &RawStep, a: &str, prior: &[RawStep]) -> R<Step> {
    validate_approval(p, a, prior)?;
    Ok(Step::already_validated(StepData {
        name: p.name.clone(),
        depends_on: p.depends_on.clone(),
        writes: p.writes.clone(),
        produces: p.produces.clone(),
        reads: p.reads.clone(),
        focus: p.focus.clone(),
        decision: p.decision.clone(),
        freezes: p.freezes.clone(),
        before: p.before.clone(),
        after: p.after.clone(),
        shape: p.shape,
        kind: StepKind::Approval {
            approves: a.to_string(),
        },
    }))
}

/// An agent step must bring a harness, model, session and task.
fn require_agent_fields(p: &RawStep) -> R<()> {
    let lack: Vec<&str> = [
        (p.harness.is_none(), "harness"),
        (p.model.is_none(), "model"),
        (p.session.is_none(), "session"),
        (p.task.is_none(), "task"),
    ]
    .iter()
    .filter(|(missing, _)| *missing)
    .map(|(_, field)| *field)
    .collect();
    if !lack.is_empty() {
        return Err(CombinationError::MissingAgentFields {
            step: p.name.clone(),
            lack: lack.iter().map(|c| c.to_string()).collect(),
        }
        .into());
    }
    Ok(())
}

fn agent_of(p: &RawStep) -> Option<AgentDecl> {
    Some(AgentDecl {
        harness: p.harness?,
        model: p.model.clone()?,
        session: p.session?,
        task: p.task.clone()?,
        role: p.role.clone(),
    })
}

fn step_from_raw(p: &RawStep) -> R<Step> {
    let agent = if p.approves.is_some() {
        None
    } else {
        Some(agent_of(p).unwrap_or_else(|| AgentDecl {
            harness: crate::harness::Harness::Claude,
            model: String::new(),
            session: Session::New,
            task: String::new(),
            role: None,
        }))
    };
    let measurement = Measurement {
        measured: p.measures.clone(),
        mutation: p.mutation.clone(),
        is_experiment: p.experiment,
    };
    let kind = if let Some(approves) = &p.approves {
        StepKind::Approval {
            approves: approves.clone(),
        }
    } else {
        let agent = agent.expect("the approval branch already returned");
        if let Some((mode, approaches)) = raw_divergence_mode(p) {
            StepKind::Divergence {
                agent,
                mode,
                approaches: approaches.to_vec(),
            }
        } else if p.proposes_structure {
            StepKind::ProposesStructure { agent }
        } else if p.proposes_map {
            StepKind::ProposesMap { agent }
        } else if let Some(map) = &p.researches {
            StepKind::Researches {
                agent,
                map: map.clone(),
            }
        } else if p.instrument {
            StepKind::Instrument {
                agent,
                measurement,
                structure: p.structure.clone(),
                deliverable: p.deliverable.clone(),
            }
        } else if let (Some(structure), Some(deliverable)) = (&p.structure, &p.deliverable) {
            StepKind::Deliverable {
                agent,
                measurement,
                structure: structure.clone(),
                deliverable: deliverable.clone(),
            }
        } else if p.measures.is_some() || p.mutation.is_some() || p.experiment {
            StepKind::Measured { agent, measurement }
        } else {
            StepKind::Agent(agent)
        }
    };
    Ok(Step::already_validated(StepData {
        name: p.name.clone(),
        depends_on: p.depends_on.clone(),
        writes: p.writes.clone(),
        produces: p.produces.clone(),
        reads: p.reads.clone(),
        focus: p.focus.clone(),
        decision: p.decision.clone(),
        freezes: p.freezes.clone(),
        before: p.before.clone(),
        after: p.after.clone(),
        shape: p.shape,
        kind,
    }))
}

fn validate_approval(p: &RawStep, approves: &str, prior: &[RawStep]) -> R<()> {
    let n = &p.name;
    let Some(q) = prior.iter().find(|q| q.name == approves) else {
        return Err(CombinationError::UnknownApproval {
            step: n.clone(),
            approves: approves.to_string(),
        }
        .into());
    };
    if q.produces.is_empty() {
        return Err(CombinationError::ApprovalWithoutProduces {
            step: n.clone(),
            approves: approves.to_string(),
        }
        .into());
    }
    // A person approves it: there is no agent or run to attach pieces to.
    let clashes = [
        (p.harness.is_some(), "harness"),
        (p.model.is_some(), "model"),
        (p.session.is_some(), "session"),
        (p.task.is_some(), "task"),
        (p.role.is_some(), "role"),
        (
            p.writes.is_some() || !p.produces.is_empty() || !p.freezes.is_empty(),
            "escribe/produce/congela",
        ),
        (!p.before.is_empty() || !p.after.is_empty(), "antes/despues"),
        (p.shape != DeclaredShape::Free, "shape"),
        (
            p.instrument || p.measures.is_some() || p.mutation.is_some() || p.experiment,
            "instrument/mide/mutacion/experimento",
        ),
        (p.divergence.is_some(), "divergence"),
        (p.map_divergence.is_some(), "map_divergence"),
        (
            p.proposes_structure || p.structure.is_some() || p.deliverable.is_some(),
            "propone_structure/structure/deliverable",
        ),
        (
            p.proposes_map || p.researches.is_some(),
            "propone_map/investiga",
        ),
        (!p.reads.is_empty() || p.focus.is_some(), "contexto/foco"),
    ];
    match clashes.iter().find(|(c, _)| *c) {
        Some((_, field)) => Err(CombinationError::ApprovalWithField {
            step: n.clone(),
            field: (*field).to_string(),
        }
        .into()),
        None => Ok(()),
    }
}

fn validate_structure(p: &RawStep, prior: &[RawStep]) -> R<()> {
    let n = &p.name;
    if p.proposes_structure {
        if raw_structure_file(p).is_none() {
            return Err(CombinationError::ProposesStructureWithoutDir { step: n.clone() }.into());
        }
        // The step's shape is the structure: another shape or mechanism would override its check.
        let clashes = [
            (p.shape != DeclaredShape::Free, "shape"),
            (p.instrument || p.measures.is_some(), "instrument/mide"),
            (p.divergence.is_some(), "divergence"),
            (p.map_divergence.is_some(), "map_divergence"),
            (p.structure.is_some(), "structure"),
        ];
        if let Some((_, field)) = clashes.iter().find(|(c, _)| *c) {
            return Err(CombinationError::ProposesStructureWithField {
                step: n.clone(),
                field: (*field).to_string(),
            }
            .into());
        }
    }
    match (&p.structure, &p.deliverable) {
        (None, None) => Ok(()),
        (Some(_), None) => {
            Err(CombinationError::StructureWithoutDeliverable { step: n.clone() }.into())
        }
        (None, Some(_)) => {
            Err(CombinationError::DeliverableWithoutStructure { step: n.clone() }.into())
        }
        (Some(e), Some(dir)) => {
            if !prior.iter().any(|q| &q.name == e && q.proposes_structure) {
                return Err(CombinationError::UnknownStructure {
                    step: n.clone(),
                    structure: e.clone(),
                }
                .into());
            }
            // Without approval there is no frozen contract to check against.
            if !prior.iter().any(|q| q.approves.as_ref() == Some(e)) {
                return Err(CombinationError::StructureWithoutApproval {
                    step: n.clone(),
                    structure: e.clone(),
                }
                .into());
            }
            if let Some((mode, _)) = raw_divergence_mode(p) {
                return Err(CombinationError::StructureWithField {
                    step: n.clone(),
                    field: mode.field.to_string(),
                }
                .into());
            }
            project_path(dir).map_err(|cause| {
                CombinationError::InDeliverableStep {
                    step: n.clone(),
                    cause: Box::new(cause),
                }
                .wrap()
            })?;
            if let Some(writes) = &p.writes
                && !writes
                    .iter()
                    .any(|x| without_dot(dir).starts_with(without_dot(x)))
            {
                return Err(CombinationError::DeliverableOutsideWrites {
                    step: n.clone(),
                    deliverable: dir.clone(),
                    writes: writes.clone(),
                }
                .into());
            }
            Ok(())
        }
    }
}

fn validate_research(p: &RawStep, prior: &[RawStep]) -> R<()> {
    let n = &p.name;
    if p.proposes_map {
        if raw_map_file(p).is_none() {
            return Err(CombinationError::ProposesMapWithoutDir { step: n.clone() }.into());
        }
        // Joins what the approaches proposed: with something in between, it would read proposals from another step.
        if prior
            .last()
            .and_then(|q| q.map_divergence.as_ref())
            .is_none()
        {
            return Err(CombinationError::ProposesMapWithoutDivergence { step: n.clone() }.into());
        }
    }
    if let Some(m) = &p.researches {
        if !prior.iter().any(|q| &q.name == m && q.proposes_map) {
            return Err(CombinationError::UnknownResearch {
                step: n.clone(),
                map: m.clone(),
            }
            .into());
        }
        // What is researched is what a person approved, not what an agent proposed.
        if !prior.iter().any(|q| q.approves.as_ref() == Some(m)) {
            return Err(CombinationError::ResearchWithoutApproval {
                step: n.clone(),
                map: m.clone(),
            }
            .into());
        }
        if p.writes.as_ref().map_or(0, Vec::len) != 1 {
            return Err(CombinationError::ResearchWithoutDir { step: n.clone() }.into());
        }
    }
    if !p.proposes_map && p.researches.is_none() {
        return Ok(());
    }
    let field = if p.proposes_map {
        "proposes_map"
    } else {
        "researches"
    };
    // Each has its own shape and session; another mechanism would override its check.
    let clashes = [
        (p.proposes_map && p.researches.is_some(), "researches"),
        (p.session == Some(Session::Author), "session: author"),
        (p.shape != DeclaredShape::Free, "shape"),
        (
            p.instrument || p.measures.is_some() || p.mutation.is_some() || p.experiment,
            "instrument/mide/mutacion/experimento",
        ),
        (
            p.proposes_structure || p.structure.is_some(),
            "proposes_structure",
        ),
        (p.researches.is_some() && !p.produces.is_empty(), "produces"),
    ];
    match clashes.iter().find(|(c, _)| *c) {
        Some((_, other)) => Err(CombinationError::FieldNotAllowedWith {
            step: n.clone(),
            field: field.to_string(),
            other: (*other).to_string(),
        }
        .into()),
        None => Ok(()),
    }
}

fn validate_divergence(p: &RawStep, mode: &divergence::Mode, approaches: &[String]) -> R<()> {
    let n = &p.name;
    let field = mode.field;
    let known: Vec<&str> = mode.approaches.iter().map(|(e, _)| *e).collect();
    if let Some(e) = approaches.iter().find(|e| !known.contains(&e.as_str())) {
        return Err(CombinationError::UnknownApproach {
            step: n.clone(),
            approach: e.clone(),
            known: known.iter().map(|c| c.to_string()).collect(),
        }
        .into());
    }
    if let Some((i, e)) = approaches
        .iter()
        .enumerate()
        .find(|(i, e)| approaches[..*i].contains(e))
    {
        return Err(CombinationError::RepeatedApproach {
            step: n.clone(),
            approach: e.clone(),
            position: i + 1,
        }
        .into());
    }
    if approaches.len() < 3 {
        return Err(CombinationError::FewApproaches {
            step: n.clone(),
            field: field.to_string(),
            count: approaches.len(),
        }
        .into());
    }
    // Each approach runs in a new session and writes only its proposal: orquesta assembles the rest.
    let clashes = [
        (p.instrument, "instrument"),
        (p.measures.is_some(), "measures"),
        (p.shape != DeclaredShape::Free, "shape"),
        (p.writes.is_some(), "writes"),
        (p.session == Some(Session::Author), "session: author"),
        (!p.produces.is_empty(), "produces"),
        (!p.before.is_empty() || !p.after.is_empty(), "antes/despues"),
    ];
    match clashes.iter().find(|(c, _)| *c) {
        Some((_, other)) => Err(CombinationError::DivergenceWithField {
            step: n.clone(),
            field: field.to_string(),
            other: (*other).to_string(),
        }
        .into()),
        None => Ok(()),
    }
}
