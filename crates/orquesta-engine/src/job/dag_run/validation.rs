//! Validation of a node's growth requests: shape, limits and discoverable questions.

use super::super::agent::{AgentRequest, run as run_agent};
use super::super::growth;
use super::super::logs::next;
use super::super::steps::discovery_dir;
use super::super::types::AgentStep;
use super::apply_growth::discard_request;
use crate::decisions as decisions_engine;
use orquesta_core::JobId;
use orquesta_core::paths::Project;
use orquesta_core::time::now_unix;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination;
use orquesta_domain::combination::{Combination, DeclaredShape, Session};
use orquesta_domain::decisions;
use orquesta_domain::run::Run;
use orquesta_env::environment::Environment;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) struct NodeValidationInputs<'a> {
    pub c: &'a Combination,
    pub decl: &'a combination::Step,
    pub step: &'a AgentStep<'a>,
    pub run: &'a Run,
    pub started: &'a BTreeSet<String>,
    pub unchanged: bool,
    pub previous_alone: u32,
    pub with_max_cost: bool,
}

/// The agent's request plus the steps that find out its `is_discovered` questions. If what can be found
/// out does not fit in the plan, the agent's request stays and the question remains open for the person.
pub(super) fn validate_node_request(
    root: &Path,
    id: &JobId,
    inputs: &NodeValidationInputs<'_>,
    environment: &Environment,
) -> Option<growth::Request> {
    let NodeValidationInputs {
        c,
        decl,
        step,
        started,
        unchanged,
        previous_alone,
        with_max_cost,
        ..
    } = *inputs;
    let by_agent = validate_agent_request(root, id, inputs, environment);
    let discover = steps_to_discover(root, id, c, decl, step);
    if discover.is_empty() {
        return by_agent;
    }
    let names: Vec<String> = discover.iter().map(|p| p.name.clone()).collect();
    let mut request = by_agent.clone().unwrap_or_else(|| growth::Request {
        why: format!(
            "there are questions that can be looked up before asking the person: {}",
            names.join(", ")
        ),
        keep_going: false,
        steps: Vec::new(),
        insert_before: BTreeMap::new(),
    });
    // The author resumes with what was found out; another step cannot, and what was found out stays in the decisions.
    request.keep_going |= decl.agent().is_some_and(|a| a.session == Session::Author)
        || c.steps()
            .iter()
            .find(|q| q.is_author())
            .is_some_and(|q| q.name == decl.name);
    request.steps.extend(discover);
    let cx = growth::GrowInputs {
        root,
        asked: &decl.name,
        started,
        unchanged,
        previous_alone,
        with_max_cost,
        harness: step.harness,
        model: step.model,
        id,
    };
    match growth::apply(c, &request, &cx) {
        Ok(_) => Some(request),
        Err(e) => {
            // The question stays open for the person; the reason stays in the activity.
            // The growth history is best-effort; it is not the job's activity.
            growth::record_history(
                environment.owner(),
                root,
                id,
                &growth::History {
                    asked: decl.name.clone(),
                    why: request.why.clone(),
                    steps: names,
                    outcome: growth::HistoryOutcome::Discarded,
                    reason: Some(orquesta_core::Text::of(&e)),
                    unix: now_unix(),
                },
            )
            .discard(Discard::Accessory);
            by_agent
        }
    }
}

/// One read step per discoverable question this step left that the plan does not yet investigate.
fn steps_to_discover(
    root: &Path,
    id: &JobId,
    c: &Combination,
    decl: &combination::Step,
    step: &AgentStep,
) -> Vec<combination::RawStep> {
    let Some(ds) = decisions_engine::load(root, id).discard(Discard::Accessory) else {
        return Vec::new();
    };
    ds.iter()
        .filter(|d| d.step == decl.name && d.mark == decisions::Mark::Open)
        .filter_map(|d| Some((d, d.is_discovered.as_deref()?)))
        .filter(|(d, _)| {
            let name = decisions::discovering_step(&d.id);
            !c.steps().iter().any(|p| p.name == name)
        })
        .map(|(d, location)| {
            let writes = discovery_dir(id, &d.id);
            let mut task = format!(
                "Find out the answer to question `{}` of job `{id}`.\n\nQuestion: {}\nWhat depends on it: {}\nWhere to look: {location}",
                d.id, d.question, d.depends
            );
            if !d.options.is_empty() {
                task.push_str(&format!("\nOptions: {}", d.options.join(", ")));
            }
            task.push_str(&format!(
                "\n\nSearch the project and, if needed, public sources. Do not change the project.\n\nWhen you finish, write `{writes}decision.yaml` with this shape:\n\nid: {}\ndecision: the answer\nwhy: the evidence, with its source (document, URL, or file and line)\n\nIf you do not find the answer with evidence, do not make it up: leave `decision` empty and tell in `why` what you looked for and what you found. If the source is out of your reach, also add `answers: <who or what answers it>`. The question goes back to the person.",
                d.id
            ));
            crate::job::steps::job_step(
                crate::job::steps::JobStepDeclaration {
                    name: decisions::discovering_step(&d.id),
                    session: Session::New,
                    task,
                    writes: Some(vec![writes]),
                    reads: decl.reads.clone(),
                    harness: step.harness,
                    model: step.model,
                    shape: DeclaredShape::Free,
                },
            )
            .to_raw()
        })
        .collect()
}

fn validate_agent_request(
    root: &Path,
    id: &JobId,
    inputs: &NodeValidationInputs<'_>,
    environment: &Environment,
) -> Option<growth::Request> {
    let NodeValidationInputs {
        c,
        decl,
        step,
        run,
        started,
        unchanged,
        previous_alone,
        with_max_cost,
    } = *inputs;
    let cx = growth::GrowInputs {
        root,
        asked: &decl.name,
        started,
        unchanged,
        previous_alone,
        with_max_cost,
        harness: step.harness,
        model: step.model,
        id,
    };
    let discard = |previous: Option<&growth::Request>, reason: orquesta_core::Text| {
        discard_request(environment.owner(), root, id, &decl.name, previous, reason);
    };
    let mut previous;
    let first_error = match attempt(c, root, id, &decl.name, &cx) {
        Attempt::Applied(request) => return Some(request),
        Attempt::Absent => return None,
        Attempt::Failed { request, error } => {
            previous = request;
            error
        }
    };
    let Some(session) = run.session.as_deref() else {
        discard(previous.as_ref(), first_error);
        return None;
    };
    let message = shape_message(
        root,
        id,
        &decl.name,
        first_error.get(orquesta_core::Locale::En),
    );
    // Without a run number there is no shape retry: the request is discarded as if it had failed.
    let shape = format!("{}-grow-shape", decl.name);
    let name = next(environment.owner(), root, id, &shape)
        .map_err(|e| discard(previous.as_ref(), orquesta_core::Text::of(&e)))
        .discard(Discard::Accessory)?;
    let agent_request = AgentRequest {
        name: &name,
        harness: step.harness,
        model: step.model,
        prompt: &message,
        resume: Some(session),
        mounts: &step.mounts,
    };
    let second_error = match run_agent(root, id, &agent_request, environment) {
        Err(e) => orquesta_core::Text::of(&e),
        Ok(_) => match attempt(c, root, id, &decl.name, &cx) {
            Attempt::Applied(request) => return Some(request),
            Attempt::Absent => {
                previous = None;
                orquesta_core::Text::new(
                    "the growth request disappeared",
                    "la solicitud de crecimiento desapareció",
                )
            }
            Attempt::Failed { request, error } => {
                previous = request;
                error
            }
        },
    };
    // A request may not comply against the old snapshot yet comply against the plan that another growth
    // left in parallel: the scheduler validates it again against the current approved plan before discarding it.
    if previous.is_some() {
        return previous;
    }
    discard(None, second_error);
    None
}

/// What reading the growth request a step left and applying it to the plan came to.
enum Attempt {
    Applied(growth::Request),
    Absent,
    Failed {
        request: Option<growth::Request>,
        error: orquesta_core::Text,
    },
}

fn attempt(
    c: &Combination,
    root: &Path,
    id: &JobId,
    step: &str,
    cx: &growth::GrowInputs<'_>,
) -> Attempt {
    match growth::read_from_step(root, id, step) {
        Ok(Some(request)) => match growth::apply(c, &request, cx) {
            Ok(_) => Attempt::Applied(request),
            Err(e) => Attempt::Failed {
                request: Some(request),
                error: orquesta_core::Text::of(&e),
            },
        },
        Ok(None) => Attempt::Absent,
        Err(e) => Attempt::Failed {
            request: None,
            error: orquesta_core::Text::of(&e),
        },
    }
}

/// The message that asks the agent to fix its growth request, which did not comply with the shape.
fn shape_message(root: &Path, id: &JobId, name: &str, first_error: &str) -> String {
    let project = Project::new(root);
    let path = project
        .relative(&project.job(id).growth(name))
        .display()
        .to_string();
    format!(
        "Your growth request in `{path}` does not have the shape: {first_error}.\n\nFix only that request and leave it again; do not change your work."
    )
}
