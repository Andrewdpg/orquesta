use super::agent::{AgentRequest, agents};
use super::control::{Control, already_done, mark_done};
use super::step::{ShapeRules, run_with_shape};
use super::types::{AgentStep, Gate, Halt, PauseCause, Stoppage};
use orquesta_core::JobId;
use orquesta_core::file::agent;
/// The message of a `panic!`, if it carries it as text: it is the only thing that can be shown of it.
fn panic_reason(panic: &(dyn std::any::Any + Send)) -> Option<String> {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
}

#[cfg(test)]
use std::fs;

use orquesta_core::paths::{OpenJob, Project};
use orquesta_core::{Discard, Discardable, take};
use orquesta_domain::run::Run;
use orquesta_env::container;
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub(crate) struct DivergenceRequest<'a> {
    pub mode: &'a orquesta_domain::divergence::Mode,
    pub approaches: &'a [String],
    pub control: &'a Control,
}

/// What the runs of the same divergence step share.
struct DivergenceEnv<'a> {
    root: &'a Path,
    id: &'a JobId,
    p: &'a AgentStep<'a>,
    environment: &'a Environment,
    base: &'a PathBuf,
    with_judge: &'a PathBuf,
    approaches: &'a [String],
    mode: &'a orquesta_domain::divergence::Mode,
    agents: &'a Option<PathBuf>,
}

/// A divergence step: one run per approach, `control.tope` at a time and with a new session each,
/// and then, if the mode carries it, a judge that compares the proposals in pairs. When halted, it
/// repeats entirely except what already passed its check.
/// The note that says which approaches an earlier attempt already verified and were not repeated.
fn kept_note(kept: &[String]) -> orquesta_core::Text {
    let list = kept.join(", ");
    orquesta_core::Text::new(
        format!("kept {} already verified approaches: {list}", kept.len()),
        format!(
            "se conservaron {} enfoques ya verificados: {list}",
            kept.len()
        ),
    )
}

pub(super) fn run_divergence(
    root: &Path,
    id: &JobId,
    p: &AgentStep,
    request: &DivergenceRequest<'_>,
    environment: &Environment,
) -> Result<Run, Halt> {
    let DivergenceRequest {
        mode,
        approaches,
        control,
    } = *request;
    let d = Project::new(root).job(id).dir();
    let base = Path::new(orquesta_domain::divergence::DIR).join(&p.name);
    let with_judge = base.join(orquesta_domain::divergence::JUDGE);
    // Before launching: if each run wrote it, one could read it half-written.
    let agents = agents(root, id, p.harness)?;
    let amb = DivergenceEnv {
        root,
        id,
        p,
        environment,
        base: &base,
        with_judge: &with_judge,
        approaches,
        mode,
        agents: &agents,
    };
    let (pending, kept) = split_pending(
        root,
        &Project::new(amb.root).job(amb.id),
        &base,
        p,
        approaches,
        mode,
    )?;
    // A block of numbers per fan-out: it includes the judge so that no other node slips in between.
    let n0 = super::logs::reserve_block(
        environment.owner(),
        root,
        id,
        pending.len() + usize::from(mode.with_judge),
    )?;
    let mut run_approaches = in_parallel(
        &p.name,
        id,
        &pending,
        control,
        |k, (e, prompt, fingerprint)| {
            run_approach(environment.owner(), &amb, n0 + k, e, prompt, fingerprint)
        },
    )?;
    if !kept.is_empty() {
        run_approaches.notes.push(kept_note(&kept));
    }
    let proposals = copy_proposals(root, &d, &base, p, approaches)?;
    // Without a judge there is no halt by variants: the copies stay for the step that joins them.
    if !mode.with_judge {
        return Ok(run_approaches);
    }
    // Pause/stop also apply here: what was proposed is kept and the judge runs in the next one.
    halt_before_judge(control, id, p)?;
    let (mut c, variants) =
        judge_proposals(environment.owner(), &amb, n0 + pending.len(), &proposals)?;
    let copy = d.join(format!("divergence-{}-judgment.md", p.name));
    agent::copy(root, with_judge.join("judgment.md"), &copy, agent::CAP)?;
    if !variants.is_empty() {
        return Err(Halt::Stopped(Stoppage::Gate(Gate::DivergenceVariants {
            step: p.name.clone(),
            id: id.to_string(),
            variants,
            path: copy,
        })));
    }
    c.notes.extend(std::mem::take(&mut run_approaches.notes));
    c.absorb(run_approaches);
    Ok(c)
}

/// The approaches to run, with their prompt and fingerprint, and the already verified ones that are kept.
type SplitApproaches = (Vec<(String, String, u64)>, Vec<String>);

/// Separates the approaches to run from those already verified with this same request. A restart
/// does not delete what was done: only what was missing or stopped complying is redone.
fn split_pending(
    root: &Path,
    t: &OpenJob,
    base: &Path,
    p: &AgentStep,
    approaches: &[String],
    mode: &orquesta_domain::divergence::Mode,
) -> Result<SplitApproaches, Halt> {
    // What was already verified with this same request is kept: a restart does not delete what was
    // done. Only what was missing or stopped complying is redone, and the mark's hash binds the
    // proposal to its task.
    let mut pending: Vec<(String, String, u64)> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    for e in approaches {
        let own = base.join(e);
        let file = own.join("proposal.md");
        let text = mode
            .approaches
            .iter()
            .find(|(x, _)| x == e)
            .map_or("", |(_, t)| *t);
        let prompt = format!(
            "{}{}",
            p.prompt,
            mode.prompt
                .replace("{approach}", text)
                .replace("{dir}", &own.display().to_string())
        );
        let fingerprint = orquesta_core::fnv_bytes(prompt.as_bytes());
        let done = already_done(t, &p.name, e, fingerprint)
            && agent::read_text(root, &file, agent::CAP)
                .for_view()
                .is_some_and(|t| {
                    mode.verify_proposal(&t)
                        .discard(Discard::NotTheShape)
                        .is_some()
                });
        if done {
            kept.push(e.clone());
            continue;
        }
        orquesta_core::file::delete_if_exists(
            container::without_links(root, &own)?.join("proposal.md"),
        )
        .ignore(Discard::Cleanup);
        pending.push((e.clone(), prompt, fingerprint));
    }
    Ok((pending, kept))
}

/// Runs an approach in its own directory, with the rest hidden, until its proposal complies.
fn run_approach(
    owner: &orquesta_core::Owner,
    amb: &DivergenceEnv<'_>,
    n: usize,
    e: &str,
    prompt: &str,
    fingerprint: &u64,
) -> Result<Run, Halt> {
    let DivergenceEnv {
        root,
        id,
        p,
        environment,
        base,
        with_judge,
        approaches,
        mode,
        agents,
        ..
    } = *amb;
    let own = base.join(e);
    let file = own.join("proposal.md");
    let name = format!("{:02}-{}-{e}", n, p.name);
    // The other approaches, the judge and the job's logs (which carry what each run says) stay empty
    // for this one. The hooks and `agents.json` are outside the hidden directory, in
    // `.orquesta/hooks/<id>/`.
    let mut hidden: Vec<PathBuf> = approaches
        .iter()
        .filter(|o| *o != e)
        .map(|o| base.join(o))
        .collect();
    hidden.extend(mode.with_judge.then(|| with_judge.clone()));
    hidden.push(Project::new(root).relative(&Project::new(root).job(id).dir()));
    let m = Mounts {
        freezes: agents.iter().cloned().collect(),
        hidden,
        ..Mounts::with(Writes::Only(vec![own]))
    };
    let read = || {
        agent::read_text(root, &file, agent::CAP)
            .for_view()
            .unwrap_or_default()
    };
    let retry_name = super::logs::shape_retry_name(&name);
    let fix = |er: &str| {
        format!(
            "Your proposal in `{}` does not have the requested shape: {er}.\n\nFix only the shape, without changing the approach.",
            file.display()
        )
    };
    let agent_request = AgentRequest {
        name: &name,
        harness: p.harness,
        model: p.model,
        prompt,
        resume: None,
        mounts: &m,
    };
    let r = run_with_shape(
        root,
        id,
        &agent_request,
        environment,
        ShapeRules {
            validate: Box::new(|_: &orquesta_domain::run::Run| {
                mode.verify_proposal(&read()).map_err(|source| {
                    crate::job::error::Error::Proposal {
                        source: Box::new(source),
                    }
                    .into()
                })
            }),
            ask_fix: Box::new(fix),
            retry_name: Some(&retry_name),
        },
    )
    .map(|(c, _)| c);
    if r.as_ref().discard(Discard::NotTheShape).is_some() {
        mark_done(
            owner,
            &Project::new(amb.root).job(amb.id),
            &p.name,
            e,
            *fingerprint,
        )?;
    }
    r
}

/// The proposals move to `.orquesta/`, outside the scope of every agent: the judge and what follows
/// read them from there.
fn copy_proposals(
    root: &Path,
    d: &Path,
    base: &Path,
    p: &AgentStep,
    approaches: &[String],
) -> Result<Vec<String>, Halt> {
    let mut proposals = Vec::new();
    for e in approaches {
        let copy = d.join(format!("divergence-{}-{e}.md", p.name));
        agent::copy(root, base.join(e).join("proposal.md"), &copy, agent::CAP)?;
        proposals.push(format!(
            "- {e}: `{}`",
            copy.strip_prefix(root)
                .discard(Discard::NotTheShape)
                .unwrap_or(&copy)
                .display()
        ));
    }
    Ok(proposals)
}

/// Pause or stop requested before the judge: it launches nothing new.
fn halt_before_judge(control: &Control, id: &str, p: &AgentStep) -> Result<(), Halt> {
    if control.stopped() {
        return Err(Halt::pause_file(PauseCause::Judge {
            id: id.to_string(),
            step: p.name.clone(),
            stopped: true,
        }));
    }
    if control.paused() {
        return Err(Halt::pause_file(PauseCause::Judge {
            id: id.to_string(),
            step: p.name.clone(),
            stopped: false,
        }));
    }
    Ok(())
}

/// The judgment already there, if it still holds: the judge step is done with this fingerprint
/// (prompt, pairs and content of the proposals) and the judgment on disk complies with the shape.
/// Returns its variants unresolved.
fn kept_judgment(
    amb: &DivergenceEnv<'_>,
    judgment: &Path,
    fingerprint: u64,
) -> Result<Option<Vec<String>>, Halt> {
    let done = already_done(
        &Project::new(amb.root).job(amb.id),
        &amb.p.name,
        orquesta_domain::divergence::JUDGE,
        fingerprint,
    );
    let valid = agent::read_text(amb.root, judgment, agent::CAP)
        .for_view()
        .is_some_and(|t| {
            orquesta_domain::divergence::judge(&t, amb.approaches)
                .discard(Discard::NotTheShape)
                .is_some()
        });
    if !(done && valid) {
        return Ok(None);
    }
    let text = agent::read_text(amb.root, judgment, agent::CAP)
        .if_exists()?
        .unwrap_or_default();
    Ok(Some(
        orquesta_domain::divergence::judge(&text, amb.approaches)
            .discard(Discard::NotTheShape)
            .unwrap_or_default(),
    ))
}

/// Runs the judge over the proposals, or reuses its judgment if the prompt and the proposals did not
/// change. Returns the judge's run and the variants that were not resolved.
fn judge_proposals(
    owner: &orquesta_core::Owner,
    amb: &DivergenceEnv<'_>,
    n: usize,
    proposals: &[String],
) -> Result<(Run, Vec<String>), Halt> {
    let DivergenceEnv {
        root,
        id,
        p,
        environment,
        base,
        with_judge,
        approaches,
        ..
    } = *amb;
    let pairs: Vec<String> = orquesta_domain::divergence::pairs(approaches)
        .iter()
        .map(|(a, b)| format!("## {a} / {b}"))
        .collect();
    let judgment = with_judge.join("judgment.md");
    let prompt = orquesta_domain::divergence::JUDGE_PROMPT
        .replace("{task}", &p.prompt)
        .replace("{proposals}", &proposals.join("\n"))
        .replace("{pairs}", &pairs.join("\n"))
        .replace("{dir}", &with_judge.display().to_string());
    // The judgment is also kept if nothing changed: the hash covers the prompt, the pairs and the
    // content of the proposals, which the judge reads from its copies and does not travel in the prompt.
    let fingerprint = judgment_fingerprint(root, base, approaches, &prompt);
    if let Some(variants) = kept_judgment(amb, &judgment, fingerprint)? {
        return Ok((Run::default(), variants));
    }
    orquesta_core::file::delete_if_exists(
        container::without_links(root, with_judge)?.join("judgment.md"),
    )
    .ignore(Discard::Cleanup);
    let m = Mounts::with(Writes::Only(vec![with_judge.clone()]));
    let name = format!("{:02}-{}-judge", n, p.name);
    let read = || {
        agent::read_text(root, &judgment, agent::CAP)
            .for_view()
            .unwrap_or_default()
    };
    let fix = |er: &str| {
        format!(
            "Your judgment in `{}` does not have the requested shape: {er}.\n\nFix only the shape, without changing the verdicts.",
            judgment.display()
        )
    };
    let agent_request = AgentRequest {
        name: &name,
        harness: p.harness,
        model: p.model,
        prompt: &prompt,
        resume: None,
        mounts: &m,
    };
    let (c, variants) = run_with_shape(
        root,
        id,
        &agent_request,
        environment,
        ShapeRules {
            validate: Box::new(|_: &orquesta_domain::run::Run| {
                orquesta_domain::divergence::judge(&read(), approaches).map_err(|source| {
                    crate::job::error::Error::Judgment {
                        source: Box::new(source),
                    }
                    .into()
                })
            }),
            ask_fix: Box::new(fix),
            retry_name: None,
        },
    )?;
    mark_done(
        owner,
        &Project::new(amb.root).job(amb.id),
        &p.name,
        orquesta_domain::divergence::JUDGE,
        fingerprint,
    )
    .map_err(Halt::failure)?;
    Ok((c, variants))
}

/// The judgment's fingerprint: the prompt, and the content of the proposals that the judge reads
/// from its copies and does not travel in the prompt.
fn judgment_fingerprint(root: &Path, base: &Path, approaches: &[String], prompt: &str) -> u64 {
    let contents = approaches
        .iter()
        .map(|e| {
            agent::read_text(root, base.join(e).join("proposal.md"), agent::CAP)
                .for_view()
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join("\n---\n");
    orquesta_core::fnv_bytes(format!("{prompt}\n{contents}").as_bytes())
}

/// Runs `run_one` for each element, `control.cap` at a time, and joins what matters from all of
/// them: the rejections, the time and the notes. If a person asked for a pause, it launches nothing
/// new and lets what is in flight finish; what was kept stays on disk and the next run resumes it.
/// If any of them halts, it halts the entire step: as an error if any was an error, otherwise as a
/// gate. Each `run_one` fixes the name of its log, because `next` counts logs and in parallel they
/// would overwrite each other.
pub(super) fn in_parallel<T: Sync>(
    step: &str,
    id: &str,
    elements: &[T],
    control: &Control,
    run_one: impl Fn(usize, &T) -> Result<Run, Halt> + Sync,
) -> Result<Run, Halt> {
    let cap = control.cap.max(1).min(elements.len().max(1));
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Result<Run, Halt>)>> = Mutex::new(Vec::new());
    let asked_pause = AtomicBool::new(false);
    let asked_stop = AtomicBool::new(false);
    let run_one = &run_one;
    let panics: Vec<Option<String>> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..cap)
            .map(|_| {
                let (next, results, asked_pause, asked_stop) =
                    (&next, &results, &asked_pause, &asked_stop);
                s.spawn(move || {
                    loop {
                        if control.stopped() {
                            asked_stop.store(true, Ordering::SeqCst);
                            break;
                        }
                        if control.paused() {
                            asked_pause.store(true, Ordering::SeqCst);
                            break;
                        }
                        let k = next.fetch_add(1, Ordering::SeqCst);
                        if k >= elements.len() {
                            break;
                        }
                        let r = run_one(k, &elements[k]);
                        take(results).push((k, r));
                    }
                })
            })
            .collect();
        threads
            .into_iter()
            .filter_map(|h| match h.join() {
                Ok(()) => None,
                Err(panic) => Some(panic_reason(&*panic)),
            })
            .collect()
    });
    if !panics.is_empty() {
        return Err(crate::job::error::Error::ParallelThreadDied {
            step: step.to_string(),
            id: id.to_string(),
            died: crate::job::error::DiedThreads(panics),
        }
        .into());
    }
    let results = match results.into_inner() {
        Ok(v) => v,
        Err(poisoned) => poisoned.into_inner(),
    };
    let done_count = results.len();
    let mut joined = join_runs(results)?;
    joined
        .notes
        .extend(large_fan_out_note(step, id, elements.len(), cap));
    if asked_stop.load(Ordering::SeqCst) {
        return Err(Halt::pause_file(PauseCause::FanOut {
            id: id.to_string(),
            step: step.to_string(),
            done_count,
            total: elements.len(),
            stopped: true,
        }));
    }
    if asked_pause.load(Ordering::SeqCst) {
        return Err(Halt::pause_file(PauseCause::FanOut {
            id: id.to_string(),
            step: step.to_string(),
            done_count,
            total: elements.len(),
            stopped: false,
        }));
    }
    Ok(joined)
}

/// A note for a large fan-out: with providers that have usage limits, it gets cut midway. The engine
/// does not print; the note travels with the run.
fn large_fan_out_note(
    step: &str,
    id: &str,
    total: usize,
    cap: usize,
) -> Option<orquesta_core::Text> {
    (total > 8).then(|| {
        orquesta_core::Text::new(
            format!("`{step}` of `{id}` opens {total} agents {cap} at a time; if the provider cuts by limit, lower `--parallel`"),
            format!("`{step}` de `{id}` abre {total} agentes de a {cap}; si el proveedor corta por límite, baja `--parallel`"),
        )
    })
}

/// Joins everything from all the runs in element order: sums times, rejections and notes. If any
/// halted, it halts the entire step: as an error if any was an error, otherwise as a gate.
fn join_runs(mut results: Vec<(usize, Result<Run, Halt>)>) -> Result<Run, Halt> {
    results.sort_by_key(|(k, _)| *k);
    let (mut joined, mut halts) = (Run::default(), Vec::new());
    for (_, r) in results {
        match r {
            Ok(c) => {
                joined.rejections.extend(c.rejections);
                joined.seconds += c.seconds;
                joined.notes.extend(c.notes);
            }
            Err(f) => halts.push(f),
        }
    }
    if !halts.is_empty() {
        let text = halts
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        return Err(if halts.iter().any(|f| matches!(f, Halt::Failure(_))) {
            Halt::failure(crate::job::error::Error::ParallelFailed { message: text })
        } else {
            let halts = halts
                .into_iter()
                .filter_map(|f| match f {
                    Halt::Stopped(d) => Some(d),
                    Halt::Failure(_) => None,
                })
                .collect();
            Halt::Stopped(Stoppage::Gate(Gate::Parallel { halts }))
        });
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fan_out_does_not_exceed_concurrency_cap() {
        let root = tempfile::tempdir().unwrap();
        let control = Control {
            cap: 2,
            pause_file: root.path().join("pause"),
            stop: root.path().join("stop"),
        };
        let in_progress = std::sync::Arc::new(Mutex::new(0usize));
        let max = std::sync::Arc::new(Mutex::new(0usize));
        let done_count = std::sync::Arc::new(Mutex::new(0usize));
        in_parallel("step", "t", &[0, 1, 2, 3, 4, 5], &control, |_, _| {
            let now = {
                let mut e = in_progress.lock().unwrap();
                *e += 1;
                let now = *e;
                let mut m = max.lock().unwrap();
                *m = (*m).max(now);
                now
            };
            assert!(now <= 2, "launched {now} at once with cap 2");
            std::thread::sleep(std::time::Duration::from_millis(40));
            *in_progress.lock().unwrap() -= 1;
            *done_count.lock().unwrap() += 1;
            Ok(Run::default())
        })
        .unwrap();
        assert_eq!(*done_count.lock().unwrap(), 6);
        assert!(*max.lock().unwrap() >= 2, "the cap was never reached");
    }

    #[test]
    fn a_pause_stops_launching_what_is_missing() {
        let root = tempfile::tempdir().unwrap();
        let pause_file = root.path().join("pause");
        let control = Control {
            cap: 1,
            pause_file: pause_file.clone(),
            stop: root.path().join("stop"),
        };
        let runs = std::sync::Arc::new(Mutex::new(0usize));
        let r = in_parallel("step", "t", &[0, 1, 2, 3], &control, |_, _| {
            *runs.lock().unwrap() += 1;
            // The run in flight finishes; the next one is no longer launched.
            fs::write(&pause_file, "enough").unwrap();
            Ok(Run::default())
        });
        assert!(
            matches!(r, Err(Halt::Stopped(crate::job::Stoppage::Pause(_)))),
            "{r:?}"
        );
        assert_eq!(*runs.lock().unwrap(), 1);
    }
}
