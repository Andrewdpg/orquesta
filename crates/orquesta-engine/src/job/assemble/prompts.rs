//! The prompts assembled by `assemble_step`: the task of the step, what its class asks for, the
//! reviewer's notices, the measurement and the structure given to the author.

use super::super::prompts::{
    HandedOff, PROMPT_INSTRUMENT, PROMPT_INTEGRATION_REVIEWER, PROMPT_RESEARCH_REVIEWER,
    PROMPT_STRUCTURE, PROMPT_STRUCTURE_REVIEWER, handoff,
};
use super::{CtxPrompt, author_summary, reaches};
use crate::R;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_domain::check::{Check, Wait};
use orquesta_domain::combination::{self, Combination, DeclaredShape, Session, Step, StepKind};
use orquesta_domain::structure::{self, Diagrams};
use orquesta_domain::{roles, templates};
use std::path::{Path, PathBuf};

/// The task (with the role in front) and, if this step follows the author in a new session, its handoff.
/// A session of another harness (the job's agent was changed after it failed) cannot be resumed.
fn same_harness(
    root: &Path,
    id: &JobId,
    log: &str,
    harness: orquesta_domain::harness::Harness,
) -> bool {
    let text = agent::read_text(
        &Project::new(root).job(id).dir(),
        format!("{log}.jsonl"),
        agent::CAP,
    )
    .for_view()
    .unwrap_or_default();
    super::super::logs::log_harness(&text) == harness
}

pub(super) fn initial_prompt(
    root: &Path,
    id: &JobId,
    c: &Combination,
    i: usize,
    author_session: &str,
    agent: &orquesta_domain::combination::AgentDecl,
    catalog: &[roles::Role],
) -> R<(String, Option<String>)> {
    let p = &c.steps()[i];
    let session = agent.session;
    let task = agent.task.as_str();
    let mut prompt = match &agent.role {
        Some(r) => {
            let role = catalog.iter().find(|x| &x.name == r).ok_or_else(|| {
                crate::job::assemble::error::Error::RoleNotInCatalog {
                    step: p.name.clone(),
                    role: r.clone(),
                }
            })?;
            format!("{}\n\n{task}", role.prompt)
        }
        None => task.to_string(),
    };
    // What the step reads after its task and the plan does not carry (the diff of an origin approved again).
    if let Some(text) =
        orquesta_core::file::read_text(Project::new(root).job(id).attachment(&p.name))
            .if_exists()?
    {
        prompt.push_str(&format!("\n\n{text}"));
    }
    // Following the author means starting from scratch with its note attached: resuming its session
    // costs rereading the whole conversation on every turn. Without the author's note (it was cut off
    // midway, or it is a job from before the notes), its session is resumed as always.
    let author = c.steps().iter().find(|q| q.is_author());
    let note_of = |step: &str| {
        agent::read_text(
            &Project::new(root).job(id).notes(),
            format!("{step}.md"),
            agent::CAP,
        )
        .for_view()
        .filter(|n| !n.trim().is_empty())
    };
    // The exception: if this same step already started and was cut off without leaving a note, it
    // resumes its session, which has what it managed to do.
    let truncated = (session == Session::Author && note_of(&p.name).is_none())
        .then(|| super::super::logs::last_step_log(&Project::new(root).job(id).dir(), c, &p.name))
        .flatten()
        .filter(|(log, _)| same_harness(root, id, log, agent.harness))
        .and_then(|(_, s)| s);
    // A step without a note (a job from before the notes) still has its final summary:
    // it is enough to start from scratch, and resuming that session cost US$8.16 in 6 turns.
    let note_or_summary = |step: &str| {
        note_of(step).or_else(|| {
            author_summary(root, id, c, step)
                .map(|r| format!("(it left no handoff note; this is its final summary)\n{r}"))
        })
    };
    let with_note = session == Session::Author
        && truncated.is_none()
        && author.is_some_and(|a| note_or_summary(&a.name).is_some());
    if with_note {
        let deps = c.graph().dependencies.clone();
        // Also included is what was asked of each step that followed the author: it is what the person
        // said in each `fix` or `follow_up`, and it is not anywhere else in the prompt.
        // ponytail: all the notes upstream; if they grow too large, only those of the last round.
        let notes: Vec<HandedOff> = c.steps()[..i]
            .iter()
            .filter(|q| q.is_authoring() && reaches(&deps, &p.name, &q.name))
            .filter_map(|q| {
                let request = (!author.is_some_and(|a| a.name == q.name))
                    .then(|| q.agent().map(|a| a.task.clone()))
                    .flatten();
                note_or_summary(&q.name).map(|note| HandedOff {
                    step: q.name.clone(),
                    request,
                    note,
                })
            })
            .collect();
        prompt.push_str(&handoff(
            author.and_then(|a| a.agent()).map(|a| a.task.as_str()),
            &notes,
        ));
    }
    let resume = match session {
        Session::New => None,
        Session::Author if truncated.is_some() => truncated,
        Session::Author if with_note => None,
        Session::Author if author_session.is_empty() => {
            return Err(crate::job::assemble::error::Error::NoAuthorStepSession {
                step: p.name.clone(),
            }
            .into());
        }
        Session::Author => Some(author_session.to_string()),
    };
    Ok((prompt, resume))
}

/// The part of the prompt specific to the step's class. An exhaustive `match` over `StepKind`
/// dispatches to a function per class; the ones that add nothing return empty.
pub(super) fn kind_prompt(ctx: &CtxPrompt<'_>, p: &Step) -> R<String> {
    match &p.kind {
        StepKind::Approval { .. } => Err(crate::job::assemble::error::Error::StepRunsNoAgent {
            step: p.name.clone(),
        }
        .into()),
        StepKind::Agent(_) => Ok(agent_prompt()),
        StepKind::Measured { .. } => Ok(measured_prompt()),
        StepKind::Divergence { .. } => Ok(divergence_prompt()),
        StepKind::Researches { .. } => Ok(research_prompt()),
        StepKind::Instrument { .. } => instrument_prompt(ctx),
        StepKind::Deliverable { .. } => build_deliverable_prompt(ctx),
        StepKind::ProposesStructure { .. } => proposes_structure_prompt(ctx),
        StepKind::ProposesMap { .. } => proposes_map_prompt(ctx, p),
    }
}

fn agent_prompt() -> String {
    String::new()
}

fn measured_prompt() -> String {
    String::new()
}

fn divergence_prompt() -> String {
    String::new()
}

fn research_prompt() -> String {
    String::new()
}

fn instrument_prompt(ctx: &CtxPrompt<'_>) -> R<String> {
    let mut prompt = PROMPT_INSTRUMENT.replace("{dir}", combination::INSTRUMENT_DIR);
    prompt.push_str(ctx.structure_prompt.as_deref().unwrap_or_default());
    prompt.push_str(ctx.deliverable_prompt.as_deref().unwrap_or_default());
    Ok(prompt)
}

fn build_deliverable_prompt(ctx: &CtxPrompt<'_>) -> R<String> {
    let mut prompt = ctx.structure_prompt.clone().unwrap_or_default();
    prompt.push_str(ctx.deliverable_prompt.as_deref().unwrap_or_default());
    Ok(prompt)
}

fn proposes_structure_prompt(ctx: &CtxPrompt<'_>) -> R<String> {
    Ok(ctx.structure_prompt.clone().unwrap_or_default())
}

fn proposes_map_prompt(ctx: &CtxPrompt<'_>, p: &Step) -> R<String> {
    let Some(file) = p.map_file() else {
        return Ok(String::new());
    };
    // `read` guarantees that it comes right after the map's divergence: it joins its proposals.
    let div = ctx.c.steps()[..ctx.i].last().ok_or_else(|| {
        crate::job::error::Error::ProposesMapWithoutDivergence {
            step: p.name.clone(),
        }
    })?;
    let proposals: Vec<String> = div
        .divergence_mode()
        .map(|(_, e)| e)
        .unwrap_or_default()
        .iter()
        .map(|e| {
            let p = Project::new(ctx.root)
                .job(ctx.id)
                .dir()
                .join(format!("divergence-{}-{e}.md", div.name));
            format!("- {e}: `{}`", Project::new(ctx.root).relative(&p).display())
        })
        .collect();
    Ok(orquesta_domain::research::MAP_PROMPT
        .replace("{example}", orquesta_domain::research::MAP_EXAMPLE)
        .replace("{file}", &file)
        .replace("{proposals}", &proposals.join("\n")))
}

/// The notices the reviewer needs depending on what came before: the structure of the deliverable
/// (before the map, if the step joins a map) and what a research annotated (after).
pub(super) fn review_extras(ctx: &CtxPrompt<'_>, p: &Step) -> R<(String, String)> {
    if p.shape != DeclaredShape::Review {
        return Ok((String::new(), String::new()));
    }
    let mut structure = String::new();
    let mut research = String::new();
    if let Some(q) = ctx.c.steps()[..ctx.i]
        .iter()
        .rev()
        .find(|q| q.declared_deliverable().is_some())
    {
        let suffix = format!("-{}-notices.txt", q.name);
        let mut notices: Vec<String> =
            orquesta_core::file::list(Project::new(ctx.root).job(ctx.id).dir())
                .for_view()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|e| {
                    e.file_name()
                        .to_str()
                        .filter(|n| n.ends_with(&suffix))
                        .map(String::from)
                })
                .collect();
        notices.sort();
        let notices = notices.last().map_or(String::new(), |a| {
            let p = Project::new(ctx.root).job(ctx.id).dir().join(a);
            format!(
                " (orquesta's notices are in `{}`)",
                Project::new(ctx.root).relative(&p).display()
            )
        });
        structure.push_str(
            &PROMPT_STRUCTURE_REVIEWER
                .replace(
                    "{deliverable}",
                    q.declared_deliverable().map(|(_, e)| e).unwrap_or_default(),
                )
                .replace("{notices}", &notices),
        );
    }
    if let Some(q) = ctx.c.steps()[..ctx.i]
        .iter()
        .rev()
        .find(|q| matches!(q.kind, StepKind::Researches { .. }))
    {
        let project = Project::new(ctx.root);
        let job = project.job(ctx.id);
        let annotations: Vec<String> =
            [job.research_notices(&q.name), job.research_people(&q.name)]
                .into_iter()
                .filter(|a| a.is_file())
                .map(|a| format!("`{}`", project.relative(&a).display()))
                .collect();
        let annotation = if annotations.is_empty() {
            String::new()
        } else {
            format!(
                "\nWhat orquesta noted about the research is in {}.",
                annotations.join(" and ")
            )
        };
        let research_root = q
            .writes
            .as_deref()
            .unwrap_or_default()
            .first()
            .map_or("", String::as_str);
        research.push_str(
            &PROMPT_RESEARCH_REVIEWER
                .replace("{dir}", research_root)
                .replace("{annotated}", &annotation),
        );
    }
    research.push_str(&integration_text(ctx, p));
    Ok((structure, research))
}

/// The writers that `review` reaches and that ran without order between them: the parallel branches
/// whose design conflicts are not visible in any diff.
fn parallel_branches<'c>(c: &'c Combination, review: &str) -> Vec<&'c Step> {
    use orquesta_domain::dag::reaches;
    let deps = &c.graph().dependencies;
    let writers: Vec<&Step> = c
        .steps()
        .iter()
        .filter(|q| crate::job::read::is_writer(q) && reaches(deps, review, &q.name))
        .collect();
    writers
        .iter()
        .filter(|a| {
            writers.iter().any(|b| {
                a.name != b.name
                    && !reaches(deps, &a.name, &b.name)
                    && !reaches(deps, &b.name, &a.name)
            })
        })
        .copied()
        .collect()
}

/// The parallel-branches notice for a review that reaches them; empty if there are none.
fn integration_text(ctx: &CtxPrompt<'_>, p: &Step) -> String {
    let branches = parallel_branches(ctx.c, &p.name);
    if branches.is_empty() {
        return String::new();
    }
    let lines: String = branches
        .iter()
        .map(|q| {
            let task = q
                .agent()
                .and_then(|a| a.task.lines().find(|l| !l.trim().is_empty()))
                .unwrap_or_default();
            format!("- `{}`: {}\n", q.name, task.trim())
        })
        .collect();
    let project = Project::new(ctx.root);
    let changes = project.relative(&project.job(ctx.id).changes());
    PROMPT_INTEGRATION_REVIEWER
        .replace("{branches}", &lines)
        .replace("{changes}", &changes.display().to_string())
}

/// What the step's class adds to the mounts and to the checks: the instrument that measures or that
/// must be frozen.
pub(super) fn measurement_settings(
    ctx: &CtxPrompt<'_>,
    p: &Step,
) -> R<(Vec<PathBuf>, Vec<Check>, Vec<String>)> {
    let mut freezes: Vec<PathBuf> = p.freezes.iter().map(PathBuf::from).collect();
    let mut after = p.after.clone();
    let mut no_mutate = vec![];
    if ctx.c.steps()[..ctx.i]
        .iter()
        .any(|q| matches!(q.kind, StepKind::Instrument { .. }))
        && let Some(m) = &ctx.instrument
    {
        // No step after the instrument may touch it, not only the measured one: otherwise a fix could
        // edit the tests and nothing would certify the result again.
        freezes.extend(m.paths.iter().map(PathBuf::from));
        no_mutate = m.paths.clone();
    }
    if p.measurement().and_then(|m| m.measured).is_some() {
        let m = ctx.instrument.as_ref().ok_or_else(|| {
            crate::job::assemble::error::Error::MeasuredWithoutManifest {
                step: p.name.clone(),
            }
        })?;
        // What certifies the measured one is the instrument, not it.
        let inside = |dir: &String| {
            m.paths
                .iter()
                .any(|r| Path::new(dir.trim_end_matches('/')).starts_with(r.trim_end_matches('/')))
        };
        if let Some(writes) = &p.writes
            && writes.iter().all(inside)
        {
            return Err(crate::job::assemble::error::Error::MeasuredAllFrozen {
                step: p.name.clone(),
            }
            .into());
        }
        let passing_check = |name: &str, command: &str| Check {
            name: name.into(),
            command: command.into(),
            wait: Wait::Pass,
        };
        let mut instrument = vec![
            passing_check("build", &m.build),
            passing_check("instrument", &m.run),
        ];
        instrument.extend(m.controls.clone());
        after.splice(0..0, instrument);
    }
    Ok((freezes, after, no_mutate))
}

pub(super) fn build_structure_prompt(root: &Path, file: &str, operator: &Diagrams) -> R<String> {
    let names = |d: &Diagrams| {
        if d.0.is_empty() {
            "none".to_string()
        } else {
            d.0.keys().cloned().collect::<Vec<_>>().join(", ")
        }
    };
    let offered = orquesta_env::templates::offered(root)?;
    let mut text = if offered.is_empty() {
        "There are no templates in the catalog: start from the project's conventions.".to_string()
    } else {
        "Catalog templates, from most to least recommended:".to_string()
    };
    for o in offered {
        let t = orquesta_core::file::read_text(&o.path).require()?;
        let formats = names(
            &structure::from_template(&t).map_err(|e| crate::Error::Context {
                context: o.path.display().to_string(),
                source: Box::new(e.into()),
            })?,
        );
        let state = if o.confirmed {
            "confirmed"
        } else {
            "unconfirmed, not yet approved in a second project, so use it with judgment"
        };
        text += &format!(
            "\n\n### `{}` ({}, {state}; its diagram formats: {formats})\n\n```yaml\n{}```",
            o.name,
            o.place.text(),
            templates::for_author(&t)
        );
    }
    Ok(PROMPT_STRUCTURE
        .replace("{example}", structure::EXAMPLE)
        .replace("{file}", file)
        .replace("{formats}", &names(operator))
        .replace("{templates}", &text))
}

/// Where the structure that `step` proposed ends up once a person approved it.
pub fn approved_structure(root: &Path, id: &JobId, step: &str) -> R<PathBuf> {
    let c = super::super::read::require_approved(root, &Project::new(root).job(id))?;
    let file = c
        .steps()
        .iter()
        .find(|q| q.name == step)
        .and_then(|q| q.structure_file())
        .ok_or_else(|| crate::job::assemble::error::Error::NoProposesStructure {
            id: id.to_string(),
            step: step.to_string(),
        })?;
    let r = Project::new(root).job(id).step_approved(step).join(file);
    if r.is_file() {
        Ok(r)
    } else {
        Err(
            crate::job::assemble::error::Error::ApprovedStructureNotFound {
                step: step.to_string(),
                id: id.to_string(),
                path: r,
            }
            .into(),
        )
    }
}
