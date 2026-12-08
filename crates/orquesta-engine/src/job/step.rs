use super::agent::{AgentRequest, run};
use super::logs::{next, shape_retry_name};
use super::prompts::quotes;
use super::read::read_structure;
use super::snapshots::{changes, check_result, save_changes, snapshot, snapshot_and_unlistable};
use super::types::{AgentStep, Deliverable, Gate, Halt, Shape, Stoppage};
use orquesta_core::JobId;
use orquesta_core::file::agent;

use crate::R;
use orquesta_core::file::write_atomic;
use orquesta_core::paths::OpenJob;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::check::{Check, Wait};
use orquesta_domain::run::Run;
use orquesta_domain::{combination, findings, structure};
use orquesta_env::check;
use orquesta_env::environment::Environment;
use orquesta_env::error::ValidationError;
use orquesta_env::origin::Origin;
use orquesta_env::structure as structure_environment;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;

/// The name of a reviewer's report inside its folder (the last segment of the path the prompt names).
const REVIEW_FILE: &str = "review.md";

type Validate<'a, T> = Box<dyn Fn(&Run) -> R<T> + 'a>;

pub(crate) struct ShapeRules<'a, T> {
    pub validate: Validate<'a, T>,
    pub ask_fix: Box<dyn Fn(&str) -> String + 'a>,
    pub retry_name: Option<&'a str>,
}

/// The same run with a log name already reserved. The DAG scheduler uses it so that two nodes
/// running at the same time do not compete for the `NN-paso` that `next` returns.
pub(super) fn run_named_step(
    root: &Path,
    id: &JobId,
    p: &AgentStep,
    name: Option<&str>,
    environment: &Environment,
) -> Result<Run, Halt> {
    let name = match name {
        Some(n) => n.to_string(),
        None => next(environment.owner(), root, id, &p.name)?,
    };
    let d = Project::new(root).job(id).dir();
    // A note from a previous run does not count: this run has to leave its own.
    // What an earlier run asked of the environment does not count either.
    orquesta_core::file::delete_if_exists(Project::new(root).job(id).needs_of(&p.name))
        .ignore(Discard::Cleanup); // ignored: cleanup of a previous output; it is rewritten anyway
    if let Some(n) = &p.note {
        orquesta_core::file::delete_if_exists(root.join(n)).ignore(Discard::Cleanup); // ignored: cleanup of a previous output; it is rewritten anyway
    }
    for c in &p.before {
        check_result(check::run(
            root,
            &d,
            &format!("{name}-before-{}", c.name),
            c,
            &environment.origin,
        ))?;
    }
    let previous = previous_snapshot(environment.owner(), root, &Project::new(root).job(id), p)?;
    if p.changes.is_some() {
        crate::record::before(root, id, &p.name);
    }
    super::persistence::with_section(environment.owner(), root, id, |s| {
        s.progress(|x| x.scope_revisions.insert(p.name.clone(), p.scope_revision));
        Ok(())
    })?;
    let agent_request = AgentRequest {
        name: &name,
        harness: p.harness,
        model: p.model,
        prompt: p.prompt.as_str(),
        resume: p.resume.as_deref(),
        mounts: &p.mounts,
    };
    let mut c = run_by_shape(root, id, p, &agent_request, environment)?;
    require_note(root, id, &name, p, &mut c, environment)?;
    super::needs::ingest(root, id, &p.name, environment)?;
    copy_review(&Project::new(root).job(id), p)?;
    save_and_check_manifest(root, &Project::new(root).job(id), &name, p, environment)?;
    for c in &p.after {
        check_result(check::run(
            root,
            &d,
            &format!("{name}-after-{}", c.name),
            c,
            &environment.origin,
        ))?;
    }
    if let Some(to) = &p.deliverable {
        note_deliverable_notices(root, &d, &name, to, environment, &mut c)?;
    }
    if let (Some(command), Some(previous)) = (&p.mutation, &previous) {
        verify_mutation(
            root,
            &d,
            &name,
            command,
            previous,
            &p.no_mutate,
            &environment.origin,
        )?;
    }
    if let Some(step) = &p.changes {
        let notices = save_changes(root, id, step, &name, previous.as_ref(), &p.no_mutate)?;
        c.notes.extend(notices);
    }
    Ok(c)
}

/// The pre-step snapshot is saved the first time and serves all its retries and a re-approval from
/// scratch: if it were taken again, it would compare against what is already implemented. It is not
/// deleted when advancing: it is the base for the mutation and for a later retry.
fn previous_snapshot(
    owner: &orquesta_core::Owner,
    root: &Path,
    t: &OpenJob,
    p: &AgentStep,
) -> Result<Option<BTreeMap<String, u64>>, Halt> {
    let previous = match (&p.mutation, &p.changes) {
        (None, None) => None,
        _ => {
            match crate::store::progress_of(&t.dir())
                .snapshots
                .remove(&p.name)
            {
                Some(f) => Some(f),
                None => match snapshot(root, &p.no_mutate) {
                    Ok(f) => {
                        super::persistence::with_section(owner, t.root(), t.id(), |s| {
                            s.progress(|x| x.snapshots.insert(p.name.clone(), f.clone()));
                            Ok(())
                        })?;
                        Some(f)
                    }
                    Err(e) if p.mutation.is_some() => return Err(e.into()),
                    // Without a git repo there is no snapshot: a step that only saves changes still has none.
                    Err(e) => {
                        Err::<(), _>(e).ignore(Discard::Accessory);
                        None
                    }
                },
            }
        }
    };
    Ok(previous)
}

/// A domain shape error becomes `InvalidShape`, with the original as its source.
fn invalid_shape(source: orquesta_domain::Error) -> crate::Error {
    crate::job::error::Error::InvalidShape {
        source: Box::new(source),
    }
    .into()
}

/// Runs the step according to the shape it declares; fixed-output shapes are validated and retried.
fn run_by_shape(
    root: &Path,
    id: &JobId,
    p: &AgentStep,
    agent_request: &AgentRequest<'_>,
    environment: &Environment,
) -> Result<Run, Halt> {
    let c = match &p.shape {
        Shape::Free => run(root, id, agent_request, environment)?,
        Shape::ReviewOutcome { file } => run_review(root, id, agent_request, environment, file)?,
        Shape::Manifest { file } => run_manifest(root, id, agent_request, environment, file)?,
        Shape::Structure { file, operator } => {
            let validate = |_: &Run| {
                let t = agent::read_text(root, file, agent::CAP).require_with(|e| {
                    orquesta_core::Error::IoContext {
                        context: "cannot read".to_string(),
                        source: e,
                    }
                })?;
                let d = structure_environment::with_template(root, operator, &t)?;
                read_structure(&t, &d)?;
                Ok(d)
            };
            let (c, diagrams) = run_with_shape(
                root,
                id,
                agent_request,
                environment,
                ShapeRules {
                    validate: Box::new(validate),
                    ask_fix: Box::new(|e| {
                        format!(
                            "Your structure in `{file}` does not have the requested shape: {e}.\n\nFix only that file."
                        )
                    }),
                    retry_name: None,
                },
            )?;
            // The validators are frozen with the structure: if the catalog template or
            // `.orquesta/diagrams.yaml` changes later, what is checked for this job does not change.
            let frozen = Project::new(root).job(id).diagrams(&p.name);
            write_atomic(&frozen, &diagrams.to_yaml()?)?;
            c
        }
        Shape::Map { file } => run_map(root, id, agent_request, environment, file)?,
        Shape::Answer { findings: n } => run_answer(root, id, agent_request, environment, *n)?,
    };
    Ok(c)
}

/// A review: its findings have to count correctly in `file`; if not, the shape is asked for once more.
fn run_review(
    root: &Path,
    id: &JobId,
    agent_request: &AgentRequest<'_>,
    environment: &Environment,
    file: &str,
) -> Result<Run, Halt> {
    // The report lands in a folder of the host, mounted over `file`'s folder: it never goes through the
    // person's tree. Only what this run writes counts: an old one is removed first (A11).
    let out = agent_request.mounts.review.as_ref().map_or_else(
        || Project::new(root).job(id).review_out(agent_request.name),
        |(host, _)| host.clone(),
    );
    orquesta_core::file::delete_if_exists(out.join(REVIEW_FILE)).map_err(Halt::failure)?;
    let read = || {
        agent::read_text(&out, REVIEW_FILE, agent::CAP)
            .for_view()
            .unwrap_or_default()
    };
    let (c, _) = run_with_shape(
        root,
        id,
        agent_request,
        environment,
        ShapeRules {
            validate: Box::new(|_| findings::count(&read()).map_err(invalid_shape)),
            ask_fix: Box::new(|e| {
                format!(
                    "Your review in `{file}` does not have the requested shape: {e}.\n\nFix only the shape in that file, without changing what the findings say."
                )
            }),
            retry_name: None,
        },
    )?;
    Ok(c)
}

/// A manifest: it has to be read as a manifest in `file`; if not, the shape is asked for once more.
fn run_manifest(
    root: &Path,
    id: &JobId,
    agent_request: &AgentRequest<'_>,
    environment: &Environment,
    file: &str,
) -> Result<Run, Halt> {
    let read = || {
        agent::read_text(root, file, agent::CAP)
            .for_view()
            .unwrap_or_default()
    };
    let (c, _) = run_with_shape(
        root,
        id,
        agent_request,
        environment,
        ShapeRules {
            validate: Box::new(|_| combination::read_manifest(&read()).map_err(invalid_shape)),
            ask_fix: Box::new(|e| {
                format!(
                    "Your manifest in `{file}` does not have the requested shape: {e}.\n\nFix only the manifest, without changing the instrument."
                )
            }),
            retry_name: None,
        },
    )?;
    Ok(c)
}

/// A research map: it has to be read as a map in `file`; if not, the shape is asked for once more.
fn run_map(
    root: &Path,
    id: &JobId,
    agent_request: &AgentRequest<'_>,
    environment: &Environment,
    file: &str,
) -> Result<Run, Halt> {
    let read = || {
        agent::read_text(root, file, agent::CAP)
            .for_view()
            .unwrap_or_default()
    };
    let (c, _) = run_with_shape(
        root,
        id,
        agent_request,
        environment,
        ShapeRules {
            validate: Box::new(|_| {
                orquesta_domain::research::read_map(&read()).map_err(invalid_shape)
            }),
            ask_fix: Box::new(|e| {
                format!(
                    "Your map in `{file}` does not have the requested shape: {e}.\n\nFix only that file."
                )
            }),
            retry_name: None,
        },
    )?;
    Ok(c)
}

/// The answers: `n` findings, one line each; if they do not add up, the shape is asked for once more.
fn run_answer(
    root: &Path,
    id: &JobId,
    agent_request: &AgentRequest<'_>,
    environment: &Environment,
    n: usize,
) -> Result<Run, Halt> {
    let (c, _) = run_with_shape(
        root,
        id,
        agent_request,
        environment,
        ShapeRules {
            validate: Box::new(|c: &Run| {
                findings::verify_answer(&c.final_text, n).map_err(invalid_shape)
            }),
            ask_fix: Box::new(|e| {
                format!(
                    "Your answer does not have the requested shape: {e}.\n\nAnswer again, without changing anything else: one line for each of the {n} findings, `N. applied|partially applied|discarded: reason`."
                )
            }),
            retry_name: None,
        },
    )?;
    Ok(c)
}

/// If the step asks for a handoff note and it was not written, it is asked for once in the same
/// session; if it is still missing, it halts.
fn require_note(
    root: &Path,
    id: &JobId,
    name: &str,
    p: &AgentStep,
    c: &mut Run,
    environment: &Environment,
) -> Result<(), Halt> {
    if let Some(n) = &p.note {
        let missing = || {
            agent::read_text_of(root, n, agent::CAP)
                .for_view()
                .is_none_or(|t| t.trim().is_empty())
        };
        if missing() {
            // As with the shape: it is asked for once in the same session and, if it is still missing, it halts.
            let session = c.session.clone().ok_or_else(|| {
                Halt::Stopped(Stoppage::Gate(Gate::NoteWithoutSession {
                    name: name.to_string(),
                    id: id.to_string(),
                    path: n.clone(),
                }))
            })?;
            let name2 = next(environment.owner(), root, id, &format!("{}-note", p.name))?;
            let request = format!(
                "You did not leave the handoff note. Write it to `{n}`, without changing anything else: what you read and what matters from it, what you ruled out and why, what was left half done. The essentials go in the note itself, without pointing to another file."
            );
            let note_request = AgentRequest {
                name: &name2,
                harness: p.harness,
                model: p.model,
                prompt: &request,
                resume: Some(&session),
                mounts: &p.mounts,
            };
            let c2 = run(root, id, &note_request, environment)?;
            c.absorb(c2);
            if missing() {
                return Err(Halt::Stopped(Stoppage::Gate(Gate::NoteMissing {
                    name: name.to_string(),
                    id: id.to_string(),
                    path: n.clone(),
                })));
            }
        }
    }
    Ok(())
}

/// A review that lives in the project could be rewritten by a later step: the one that counts is
/// a copy in `.orquesta/`.
fn copy_review(t: &OpenJob, p: &AgentStep) -> Result<(), Halt> {
    if matches!(p.shape, Shape::ReviewOutcome { .. }) {
        let copy = t.review(&p.name);
        agent::copy(&t.review_out(&p.name), REVIEW_FILE, &copy, agent::CAP)?;
    }
    Ok(())
}

/// An instrument manifest is saved in `.orquesta/`, and its build and its failure without
/// implementation are checked before continuing.
fn save_and_check_manifest(
    root: &Path,
    t: &OpenJob,
    name: &str,
    p: &AgentStep,
    environment: &Environment,
) -> Result<(), Halt> {
    if let Shape::Manifest { file } = &p.shape {
        // The manifest moves to `.orquesta/`, out of reach of every agent, and is read from there.
        let saved_entry = t.instrument();
        agent::copy(root, file, &saved_entry, agent::CAP)?;
        let m = combination::read_manifest(
            &orquesta_core::file::read_text(&saved_entry)
                .for_view()
                .unwrap_or_default(),
        )?;
        let build = Check {
            name: "build".into(),
            command: m.build.clone(),
            wait: Wait::Pass,
        };
        check_result(check::run(
            root,
            &t.dir(),
            &format!("{name}-build"),
            &build,
            &environment.origin,
        ))?;
        // A test that passes without an implementation measures nothing.
        let without_implementation = Check {
            name: "no-implementation".into(),
            command: m.run,
            wait: Wait::Failure,
        };
        check_result(
            check::run(
                root,
                &t.dir(),
                &format!("{name}-no-implementation"),
                &without_implementation,
                &environment.origin,
            )
            .map_err(|f| match f {
                check::Failure::NotMet {
                    name,
                    label,
                    expected,
                    exited,
                    tail,
                    ..
                } => check::Failure::NotMet {
                    prefix: orquesta_env::error::Preamble::InstrumentPassesWithoutImplementation,
                    name,
                    label,
                    expected,
                    exited,
                    tail,
                },
                other => other,
            }),
        )?;
    }
    Ok(())
}

/// Verifies the deliverable and writes its notices to a file, noted in the run's final text.
fn note_deliverable_notices(
    root: &Path,
    d: &Path,
    name: &str,
    to: &Deliverable,
    environment: &Environment,
    c: &mut Run,
) -> Result<(), Halt> {
    let notices = verify_deliverable(root, d, name, to, &environment.origin)?;
    if !notices.is_empty() {
        let path = d.join(format!("{name}-notices.txt"));
        orquesta_core::file::write_atomic(&path, &(notices.join("\n") + "\n"))?;
        c.final_text += &format!(
            "\n\nOrquesta's notices about the structure (in {}):\n- {}",
            path.display(),
            notices.join("\n- ")
        );
    }
    Ok(())
}

/// A step with mutation only runs its command over what changed; if nothing changed, it halts.
fn verify_mutation(
    root: &Path,
    d: &Path,
    name: &str,
    command: &str,
    previous: &BTreeMap<String, u64>,
    no_mutate: &[String],
    origin: &Origin,
) -> Result<(), Halt> {
    // Only what this step changed: mutating the whole project takes hours and halts on stale code.
    let (now, no_listables) = snapshot_and_unlistable(root, no_mutate)?;
    let (changed, deleted_files) = changes(previous, &now, &no_listables);
    if changed.is_empty() {
        return Err(Halt::Stopped(Stoppage::Gate(Gate::MutationUnchanged {
            name: name.to_string(),
            deleted_files,
        })));
    }
    let list: Vec<String> = changed.iter().map(|f| quotes(f)).collect();
    let mutation = Check {
        name: "mutation".into(),
        command: command.replace("{files}", &list.join(" ")),
        wait: Wait::Pass,
    };
    check_result(check::run(
        root,
        d,
        &format!("{name}-mutation"),
        &mutation,
        origin,
    ))?;
    Ok(())
}

/// Checks the deliverable against the approved structure. Each diagram goes through the validator of
/// its format as a check in the project's container, with its log in `{name}-diagram-N.log`.
/// A validator that could not even be launched is an error, not a gate: the deliverable is not to blame.
fn verify_deliverable(
    root: &Path,
    d: &Path,
    name: &str,
    to: &Deliverable,
    origin: &Origin,
) -> Result<Vec<String>, Halt> {
    let (n, error) = (Cell::new(0), RefCell::new(None));
    let validate = |dg: &structure::Diagram| {
        let f = to.diagrams.0.get(&dg.format).ok_or_else(|| {
            ValidationError::from(format!("format `{}` is not declared", dg.format))
        })?;
        n.set(n.get() + 1);
        let c = Check {
            name: format!("diagram {}", dg.format),
            command: f
                .validate
                .replace("{file}", &quotes(&dg.file.display().to_string())),
            wait: Wait::Pass,
        };
        check::run(root, d, &format!("{name}-diagram-{}", n.get()), &c, origin).map_err(|f| {
            let text = f.to_string();
            match f {
                check::Failure::NotMet { .. } => ValidationError::from(text),
                _ => ValidationError::from(error.borrow_mut().get_or_insert(text).clone()),
            }
        })
    };
    let r = structure_environment::verify(root, &to.path, &to.structure, &to.diagrams, &validate);
    if let Some(m) = error.into_inner() {
        return Err(Halt::failure(crate::job::error::Error::DeliverableCheck {
            reason: m,
        }));
    }
    r.map_err(|errors| {
        Halt::Stopped(Stoppage::Gate(Gate::DeliverableNotMet {
            path: to.path.clone(),
            errors,
        }))
    })
}

/// A run with fixed-output shape. If it does not meet it, the same session is resumed once with the
/// exact error; if it fails again, the step does not advance. `retry_name` fixes the name of the
/// retry's log; without it, it is the next `NN-`.
pub(crate) fn run_with_shape<T>(
    root: &Path,
    id: &JobId,
    request: &AgentRequest<'_>,
    environment: &Environment,
    rules: ShapeRules<'_, T>,
) -> Result<(Run, T), Halt> {
    let ShapeRules {
        validate,
        ask_fix,
        retry_name,
    } = rules;
    let c = run(root, id, request, environment)?;
    let error = match validate(&c) {
        Ok(v) => return Ok((c, v)),
        Err(e) => e,
    };
    let error_text = error.to_string();
    let session = c.session.clone().ok_or_else(|| {
        Halt::Stopped(Stoppage::Gate(Gate::ShapeWithoutSession {
            name: request.name.to_string(),
            id: id.to_string(),
            error: Box::new(error),
        }))
    })?;
    let name2 = match retry_name {
        Some(n) => n.to_string(),
        None => {
            let step = request
                .name
                .split_once('-')
                .map_or(request.name, |(_, p)| p);
            next(environment.owner(), root, id, &shape_retry_name(step))?
        }
    };
    // The cost is not gathered here: `step_cost` computes it from the logs, the same as `state` does.
    let prompt2 = ask_fix(&error_text);
    let request2 = AgentRequest {
        name: &name2,
        harness: request.harness,
        model: request.model,
        prompt: &prompt2,
        resume: Some(&session),
        mounts: request.mounts,
    };
    let mut c2 = run(root, id, &request2, environment).map_err(|e| match e {
        Halt::Stopped(Stoppage::Gate(m)) => Halt::Stopped(Stoppage::Gate(m)),
        Halt::Stopped(Stoppage::Check(c)) => Halt::Stopped(Stoppage::Check(c)),
        e => Halt::failure(crate::job::error::Error::ShapeRetryNotLaunched {
            session: session.clone(),
            name: name2.clone(),
            id: id.to_string(),
            halt: Box::new(e),
        }),
    })?;
    let v = validate(&c2).map_err(|e| {
        Halt::Stopped(Stoppage::Gate(Gate::ShapeStillBad {
            name: name2.clone(),
            id: id.to_string(),
            error: Box::new(e),
        }))
    })?;
    // What was rejected on the first attempt also halts: the retry is part of the same step.
    c2.absorb(c);
    Ok((c2, v))
}
