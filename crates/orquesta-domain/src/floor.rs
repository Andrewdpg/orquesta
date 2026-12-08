//! The floor of rules of a combination, without area or phase.
//!

use crate::combination::{Combination, DeclaredShape, Session, StepView};
use orquesta_core::paths::{REVIEW, is_output as is_own};
use orquesta_core::{Locale, Message};
use std::collections::BTreeMap;

/// The floor of a combination without cycle or phase: there is no area that bounds the deliverable,
/// so producing is writing outside orquesta's own directories. Each error names the rule and the
/// step that breaks it.
fn writes_outside<P: StepView>(p: &P) -> bool {
    p.writes()
        .is_none_or(|paths| paths.iter().any(|r| !is_own(r)))
}

fn map_divergence<P: StepView>(p: &P) -> bool {
    p.divergence_mode()
        .is_some_and(|(mode, _)| mode.field == crate::divergence::MAP.field)
}

/// Whether this step is new work that writes and therefore needs a review afterwards. Research and the
/// instrument also produce if they write outside `.orquesta*`; only divergence is exempt because
/// orquesta encloses it. A follow-up follows the author, but it is new work and also needs review; a
/// fix does not, because `shape: answer` already forces answering each finding.
pub fn needs_review<P: StepView>(p: &P) -> bool {
    let new_job = match p.session() {
        Some(Session::New) => true,
        Some(Session::Author) => p.shape() != DeclaredShape::Answer,
        None => false,
    };
    new_job
        && p.shape() != DeclaredShape::Answer
        && p.divergence_mode().is_none()
        && writes_outside(p)
}

/// Whether everything a step writes falls in orquesta's own directories. The shape does not change
/// the rule: a review or an answer that writes into the project is not read-only.
pub fn is_read<P: StepView>(p: &P) -> bool {
    is_piece_read(p.writes(), p.divergence_mode().is_some())
}

fn is_piece_read(writes: Option<&[String]>, divergence: bool) -> bool {
    divergence || writes.is_some_and(|paths| paths.iter().all(|r| is_own(r)))
}

pub fn check(c: &Combination) -> Result<(), Vec<Error>> {
    check_steps(c.steps(), &c.graph().dependencies)
}

/// Why a combination does not meet the floor, with the step and the rule as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    MissingWrites { step: String },
    WithoutReview { step: String },
    MeasuresWithoutInstrument { step: String },
    DeliverableWithoutStructure { step: String, deliverable: String },
    ResearchWithoutMap { step: String, map: String },
    MissingResearch { step: String, what: Lack },
    ResearchOrder { step: String },
    ResearchNotAdjacent { step: String, previous: String },
    ResearchRightAfter { step: String, previous: String },
    ResearchBeforeDeliverable { step: String, deliverable: String },
}

/// What the research of a map lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lack {
    MapDivergence,
    MapApproval,
}

impl Lack {
    fn text(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::MapDivergence, Locale::En) => "a step with `map_divergence`",
            (Self::MapDivergence, Locale::Es) => "un paso con `map_divergence`",
            (Self::MapApproval, Locale::En) => "a step with `approves` that approves the map",
            (Self::MapApproval, Locale::Es) => "un paso con `approves` que apruebe el mapa",
        }
    }
}

impl Message for Error {
    fn message(&self, locale: Locale) -> String {
        let pick = |english: String, spanish: String| match locale {
            Locale::En => english,
            Locale::Es => spanish,
        };
        match self {
            Self::MissingWrites { step } => pick(
                format!("rule 2, step `{step}`: every agent step declares `writes`"),
                format!("regla 2, paso `{step}`: todo paso de agente declara `writes`"),
            ),
            Self::WithoutReview { step } => pick(
                format!(
                    "rule 1, step `{step}`: it produces a deliverable and has no step downstream with `shape: review` and `session: new`"
                ),
                format!(
                    "regla 1, paso `{step}`: produce un entregable y no tiene aguas abajo un paso con `shape: review` y `session: new`"
                ),
            ),
            Self::MeasuresWithoutInstrument { step } => pick(
                format!("rule 3, step `{step}`: `measures` must name an earlier instrument"),
                format!(
                    "regla 3, paso `{step}`: `measures` tiene que nombrar un instrumento anterior"
                ),
            ),
            Self::DeliverableWithoutStructure { step, deliverable } => pick(
                format!(
                    "rule 4, step `{step}`: `deliverable: {deliverable}` needs a structure approved first"
                ),
                format!(
                    "regla 4, paso `{step}`: `deliverable: {deliverable}` necesita una estructura aprobada antes"
                ),
            ),
            Self::ResearchWithoutMap { step, map } => pick(
                format!(
                    "rule 5, step `{step}`: `researches: {map}` does not name an earlier step with `proposes_map`"
                ),
                format!(
                    "regla 5, paso `{step}`: `researches: {map}` no nombra un paso anterior con `proposes_map`"
                ),
            ),
            Self::MissingResearch { step, what } => pick(
                format!(
                    "rule 5, step `{step}`: the research lacks {}",
                    what.text(locale)
                ),
                format!(
                    "regla 5, paso `{step}`: la investigación le falta {}",
                    what.text(locale)
                ),
            ),
            Self::ResearchOrder { step } => pick(
                format!(
                    "rule 5, step `{step}`: the order is divergence → map → approval → research"
                ),
                format!(
                    "regla 5, paso `{step}`: el orden es divergencia → mapa → aprobación → investigación"
                ),
            ),
            Self::ResearchNotAdjacent { step, previous }
            | Self::ResearchRightAfter { step, previous } => pick(
                format!("rule 5, step `{step}`: goes right after `{previous}`"),
                format!("regla 5, paso `{step}`: va justo después de `{previous}`"),
            ),
            Self::ResearchBeforeDeliverable { step, deliverable } => pick(
                format!(
                    "rule 5, step `{step}`: goes before `{deliverable}`, which writes the deliverable"
                ),
                format!(
                    "regla 5, paso `{step}`: va antes de `{deliverable}`, que escribe el entregable"
                ),
            ),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message(Locale::En))
    }
}

/// The same floor over unvalidated steps: growth uses it to gather the error of `read` together with
/// the floor's errors, as was done before the graph was stored in the combination.
pub fn check_steps<P: StepView>(
    steps: &[P],
    deps: &BTreeMap<String, Vec<String>>,
) -> Result<(), Vec<Error>> {
    let mut errors = Vec::new();
    for i in 0..steps.len() {
        step_errors(steps, i, deps, &mut errors);
    }
    let produce_idx = steps.iter().position(needs_review);
    for i in 0..steps.len() {
        research_errors(steps, i, produce_idx, &mut errors);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// What a step needs from the rest of the plan to meet the floor, except the approvals.
fn step_errors<P: StepView>(
    steps: &[P],
    i: usize,
    deps: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<Error>,
) {
    let p = &steps[i];
    let n = p.name();
    if p.approval_of().is_some() {
        return;
    }
    if p.divergence_mode().is_none() && p.writes().is_none() {
        errors.push(Error::MissingWrites {
            step: n.to_string(),
        });
    }
    if needs_review(p)
        && !steps.iter().any(|q| {
            q.shape() == DeclaredShape::Review
                && q.session() == Some(Session::New)
                && crate::dag::reaches(deps, q.name(), n)
        })
    {
        errors.push(Error::WithoutReview {
            step: n.to_string(),
        });
    }
    if let Some(m) = p.measured()
        && !steps[..i]
            .iter()
            .any(|q| q.is_instrument() && m == q.name())
    {
        errors.push(Error::MeasuresWithoutInstrument {
            step: n.to_string(),
        });
    }
    if let Some(deliverable) = p.deliverable()
        && !steps[..i].iter().any(|q| q.approval_of() == p.structure())
    {
        errors.push(Error::DeliverableWithoutStructure {
            step: n.to_string(),
            deliverable: deliverable.to_string(),
        });
    }
}

/// Each research goes whole and before the first step that produces the deliverable.
fn research_errors<P: StepView>(
    steps: &[P],
    i: usize,
    produce_idx: Option<usize>,
    errors: &mut Vec<Error>,
) {
    let p = &steps[i];
    let Some(map_name) = p.researched() else {
        return;
    };
    let n = p.name();
    let Some(map) = steps
        .iter()
        .position(|q| q.proposes_a_map() && q.name() == map_name)
    else {
        errors.push(Error::ResearchWithoutMap {
            step: n.to_string(),
            map: map_name.to_string(),
        });
        return;
    };
    // `read` guarantees that each map comes right after its divergence; here the nearest one going
    // backwards is looked up, so as not to confuse two maps in the same plan.
    let d = steps[..map].iter().rposition(map_divergence);
    let a = steps.iter().position(|q| q.approval_of() == Some(map_name));
    let first = steps.iter().position(|q| q.researched() == Some(map_name));
    let lack = [
        (d.is_none(), Lack::MapDivergence),
        (a.is_none(), Lack::MapApproval),
    ];
    for (_, what) in lack.iter().filter(|(missing, _)| *missing) {
        errors.push(Error::MissingResearch {
            step: n.to_string(),
            what: *what,
        });
    }
    if let (Some(di), Some(ai)) = (d, a) {
        if !(di < map && map < ai && ai < i) {
            errors.push(Error::ResearchOrder {
                step: n.to_string(),
            });
        }
        if ai != map + 1 {
            errors.push(Error::ResearchNotAdjacent {
                step: steps[ai].name().to_string(),
                previous: steps[map].name().to_string(),
            });
        }
        if first == Some(i) && i != ai + 1 {
            errors.push(Error::ResearchRightAfter {
                step: n.to_string(),
                previous: steps[ai].name().to_string(),
            });
        }
        if let Some(e) = produce_idx {
            for x in [di, map, ai, i].into_iter().filter(|&x| x > e) {
                errors.push(Error::ResearchBeforeDeliverable {
                    step: steps[x].name().to_string(),
                    deliverable: steps[e].name().to_string(),
                });
            }
        }
    }
}

/// A combination that meets the floor, for the prompt of the agent that proposes it. A test checks
/// that it can be read and complies.
pub fn combination_example() -> String {
    format!(
        r#"# A plan with an approved structure and a review.
steps:
  - name: structure
    harness: claude
    model: sonnet
    session: new
    task: "Propose the structure of the design document."
    writes: [.orquesta-structure/]
    proposes_structure: true
  - name: approve-structure
    approves: structure
  - name: write
    harness: claude
    model: sonnet
    session: new
    task: "Write the design following the approved structure."
    writes: [docs/design/]
    structure: structure
    deliverable: docs/design
  - name: review
    harness: claude
    model: sonnet
    session: new
    task: "Review the design against the request and the understanding."
    shape: review
    writes: [{REVIEW}/review/]
"#
    )
}

/// The steps of a research (rule 5), for the prompt of the agent that proposes. A test checks that,
/// with an author and its review behind it, it can be read and complies.
pub const RESEARCH_EXAMPLE: &str = r#"  - name: ideas
    harness: claude
    model: sonnet
    session: new
    task: "Explore what needs to be researched."
    map_divergence: [actors, risks, dependencies]
  - name: map
    harness: claude
    model: sonnet
    session: new
    task: "Merge the proposals into a research map."
    writes: [.orquesta-map/]
    proposes_map: true
  - name: approve-map
    approves: map
  - name: research
    harness: claude
    model: sonnet
    session: new
    task: "Research each area of the approved map, with sources."
    writes: [.orquesta-research/]
    researches: map
"#;

/// A growth request that orquesta accepts, for the prompt of the steps that may ask for one. A test
/// checks that it can be read as a request.
pub const GROW_EXAMPLE: &str = r#"why: "Before defining what gets encrypted, we need the legal framework in force."
keep_going: true
steps:
  - name: research-legal
    harness: claude
    model: sonnet
    session: new
    task: "Research the legal framework in force and leave the sources."
    writes: [.orquesta-research/legal/]
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combination::read_for_test;

    fn combination(text: &str) -> Combination {
        read_for_test(std::path::Path::new("/proyecto"), text).unwrap()
    }

    fn breaks(text: &str, rule: u8, step: &str) {
        let errors = check(&combination(text)).unwrap_err();
        let searched = format!("rule {rule}, step `{step}`");
        assert!(
            errors
                .iter()
                .any(|e| e.message(Locale::En).contains(&searched)),
            "{searched}: {errors:?}"
        );
    }

    const MAP: &str = "  - name: ideas
    harness: claude
    model: m
    session: new
    task: t
    map_divergence: [actors, risks, money]
  - name: map
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-map/]
    proposes_map: true
  - name: approve-map
    approves: map
";

    const AUTHOR: &str = "  - name: author
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/]
";

    const REVIEW: &str = "  - name: audit
    harness: claude
    model: m
    session: new
    task: t
    shape: review
    writes: [.orquesta-review/audit/]
";

    fn with_map(extra: &str) -> String {
        format!("steps:\n{MAP}{extra}{AUTHOR}{REVIEW}")
    }

    /// The single rule the engine and the views also use: where a step writes decides everything, and
    /// `./` makes no difference.
    #[test]
    fn the_writes_of_a_step_decide_review_and_read_only_whatever_the_spelling() {
        let step = |writes: &str, shape: &str| {
            let text = format!(
                "steps:\n  - name: s\n    harness: claude\n    model: m\n    session: new\n    task: t\n    shape: {shape}\n    writes: [{writes}]\n"
            );
            combination(&text).steps()[0].clone()
        };
        for own in [".orquesta-review/a/", "./.orquesta-review/a/"] {
            let s = step(own, "review");
            assert!(is_read(&s) && !needs_review(&s), "{own}");
        }
        let s = step("src/", "review");
        assert!(!is_read(&s) && needs_review(&s));
        assert!(!needs_review(&step("src/", "answer")));
    }

    #[test]
    fn map_without_research_is_accepted() {
        // Rule 5 is only required when the plan has a step with `researches`.
        assert_eq!(check(&combination(&with_map(""))), Ok(()));
    }

    #[test]
    fn map_with_research_complies_if_before_deliverable() {
        let research = "  - name: research
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/research/]
    researches: map
";
        assert_eq!(check(&combination(&with_map(research))), Ok(()));
    }

    #[test]
    fn research_example_passes() {
        let text = format!("steps:\n{RESEARCH_EXAMPLE}{AUTHOR}{REVIEW}");
        assert_eq!(check(&combination(&text)), Ok(()));
    }

    #[test]
    fn complete_plan_passes() {
        assert_eq!(check(&combination(&combination_example())), Ok(()));
    }

    #[test]
    fn without_review_after_writing_is_rejected() {
        let example = combination_example();
        let without_review = example.split("  - name: review").next().unwrap();
        breaks(without_review, 1, "write");
    }

    #[test]
    fn step_without_writes_is_rejected() {
        let without_writes = format!(
            "{}  - name: suelto\n    harness: claude\n    model: m\n    session: new\n    task: t\n",
            combination_example()
        );
        breaks(&without_writes, 2, "suelto");
    }

    #[test]
    fn measures_without_instrument_is_rejected() {
        let c = combination(&combination_example())
            .edit_steps(|steps| {
                let p = steps.iter_mut().find(|p| p.name == "write").unwrap();
                let agent = p.agent().unwrap().clone();
                p.data_unvalidated().kind = crate::combination::StepKind::Measured {
                    agent,
                    measurement: crate::combination::Measurement {
                        measured: Some("instrument".into()),
                        mutation: None,
                        is_experiment: false,
                    },
                };
                Ok(())
            })
            .unwrap();
        let errors = check(&c).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.message(Locale::En).contains("rule 3, step `write`")),
            "{errors:?}"
        );
    }

    #[test]
    fn deliverable_without_structure_is_rejected() {
        let c = combination(&combination_example())
            .edit_steps(|steps| {
                steps.retain(|p| p.name != "approve-structure");
                Ok(())
            })
            .unwrap();
        let errors = check(&c).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.message(Locale::En).contains("rule 4, step `write`")),
            "{errors:?}"
        );
    }

    #[test]
    fn research_after_deliverable_is_rejected_even_if_another_is_before() {
        let research = "  - name: research
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/research/]
    researches: map
";
        let late = "  - name: research-late
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-research-tarde/]
    researches: map
";
        let text = format!("{}{late}", with_map(research));
        breaks(&text, 5, "research-late");
    }

    #[test]
    fn second_researched_map_after_deliverable_is_rejected() {
        let text = "steps:
  - name: ideas-uno
    harness: claude
    model: m
    session: new
    task: t
    map_divergence: [actors, risks, money]
  - name: map-one
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-map-one/]
    proposes_map: true
  - name: approve-map-one
    approves: map-one
  - name: author
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/]
  - name: audit
    harness: claude
    model: m
    session: new
    task: t
    shape: review
    writes: [.orquesta-review/audit/]
  - name: ideas-dos
    harness: claude
    model: m
    session: new
    task: t
    map_divergence: [actors, risks, money]
  - name: map-two
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-map-two/]
    proposes_map: true
  - name: approve-map-two
    approves: map-two
  - name: research-two
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-research-dos/]
    researches: map-two
";
        breaks(text, 5, "map-two");
    }

    #[test]
    fn research_writing_outside_without_review_is_rejected() {
        let research = "  - name: research
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/research/]
    researches: map
";
        let text = format!("steps:\n{MAP}{research}");
        breaks(&text, 1, "research");
    }

    #[test]
    fn instrument_writing_outside_without_review_is_rejected() {
        let text = "steps:
  - name: instrument
    harness: claude
    model: m
    session: new
    task: t
    writes: [tests/, .orquesta-instrument/]
    instrument: true
";
        breaks(text, 1, "instrument");
    }

    #[test]
    fn review_in_other_branch_does_not_cover_writing_step() {
        let text = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-author/]
    depends_on: []
  - name: pidio
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-pidio/]
    depends_on: [author]
  - name: rama
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-rama/]
    depends_on: [author]
  - name: write
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/]
    depends_on: [pidio]
  - name: review-rama
    harness: claude
    model: m
    session: new
    task: t
    shape: review
    writes: [.orquesta-review/review-rama/]
    depends_on: [rama]
";
        breaks(text, 1, "write");
    }

    #[test]
    fn downstream_review_in_dag_covers_writing_step() {
        let text = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-author/]
    depends_on: []
  - name: write
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/]
    depends_on: [author]
  - name: audit
    harness: claude
    model: m
    session: new
    task: t
    shape: review
    writes: [.orquesta-review/audit/]
    depends_on: [write]
";
        assert_eq!(check(&combination(text)), Ok(()));
    }

    #[test]
    fn research_without_approved_map_is_rejected() {
        let research = "  - name: research
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/research/]
    researches: map
";
        let c = combination(&with_map(research))
            .edit_steps(|steps| {
                steps.retain(|p| p.name != "approve-map");
                Ok(())
            })
            .unwrap();
        let errors = check(&c).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.message(Locale::En).contains("rule 5")
                    && e.message(Locale::En).contains("`approves`")),
            "{errors:?}"
        );
    }

    #[test]
    fn read_rule_is_same_for_yaml_and_validated_step() {
        // The rule lives in one place, generic over `StepView`: the raw growth request and the
        // already validated step must classify the same, or the `keep_going` decision changes.
        let texts = [
            combination_example(),
            "steps:\n  - name: write\n    harness: claude\n    model: m\n    session: new\n    task: t\n    writes: [docs/]\n".to_string(),
            "steps:\n  - name: idea\n    harness: claude\n    model: m\n    session: new\n    task: t\n    divergence: [generalize, eliminate, minimal]\n".to_string(),
        ];
        for text in texts {
            let raw: crate::combination::RawCombination = serde_saphyr::from_str(&text).unwrap();
            let c = combination(&text);
            for (raw_step, step) in raw.steps.iter().zip(c.steps()) {
                assert_eq!(is_read(raw_step), is_read(step), "step `{}`", raw_step.name);
            }
        }
    }
}
