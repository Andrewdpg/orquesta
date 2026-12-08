pub(super) mod error;
#[cfg(test)]
mod tests;

use super::agent::AgentRequest;
use super::control::{Control, already_done, mark_done};
use super::divergence::in_parallel;
use super::prompts::quotes;
use super::snapshots::{save_changes, snapshot};
use super::step::{ShapeRules, run_with_shape};
use super::types::{AgentStep, Gate, Halt, Stoppage};
use orquesta_core::JobId;
use orquesta_core::file::agent;

use crate::R;
use crate::job::research::error::ResearchError;
use orquesta_core::paths::Project;
use orquesta_core::paths::{OpenJob, research_name};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination;
use orquesta_domain::combination::{Combination, StepKind};
use orquesta_domain::research::{Decision, Source};
use orquesta_domain::run::Run;
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use orquesta_env::origin::Origin;
use orquesta_env::{check, container};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Checks an area's research in the order of the design: the shape of `findings.md`, that each
/// cited path exists, and that each quote appears in the text of its source, converted in the project
/// container without credentials. The quote is matched by words: markup, punctuation and case in the
/// render do not matter. Each error names the area and the finding.
/// A command that could not even be launched is not the research's fault: it stays in `environment`.
pub(super) fn check_area(
    root: &Path,
    d: &Path,
    label: &str,
    dir_area: &Path,
    environment: &RefCell<Option<String>>,
    origin: &Origin,
) -> R<()> {
    let area = dir_area
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file = dir_area.join("findings.md");
    let text = agent::read_text(root, &file, agent::CAP).require_with(|e| {
        orquesta_core::Error::IoContext {
            context: format!("area `{area}`: cannot read `{}`", file.display()),
            source: e,
        }
    })?;
    let findings =
        orquesta_domain::research::read_findings(&text).map_err(|e| crate::Error::Context {
            context: format!("area `{area}`, `{}`", file.display()),
            source: Box::new(e.into()),
        })?;
    let mut errors = Vec::new();
    let Sources {
        mut prior,
        requests,
        from_finding,
    } = join_sources(root, &area, &findings);
    let texts = if requests.is_empty() {
        Some(Vec::new())
    } else {
        match check::texts(root, d, label, &requests, origin) {
            Ok(t) => Some(t),
            Err(f) => {
                let m = f.to_string();
                if !matches!(f, check::Failure::NotMet { .. }) {
                    environment.borrow_mut().get_or_insert(m.clone());
                }
                errors.push(ResearchError::Batch {
                    failure: Box::new(f),
                });
                None
            }
        }
    };
    if let Some(texts) = texts {
        if texts.len() != requests.len() {
            // Without the same count it is not possible to know which text goes with each finding:
            // better not to accept the area.
            errors.push(ResearchError::BatchMismatch {
                area: area.clone(),
                texts: texts.len(),
                sources: requests.len(),
            });
        } else {
            // In the order of the findings: the error of a missing path does not jump ahead of the error
            // of a quote that failed earlier.
            for (k, h) in findings.iter().enumerate() {
                if let Some(e) = prior[k].take() {
                    errors.push(e);
                    continue;
                }
                let Some(i) = from_finding[k] else { continue };
                let Some(quote) = &h.quote else { continue };
                let n = h.number;
                let source = &texts[i].key;
                match &texts[i].outcome {
                    Ok(t) if orquesta_domain::research::appears(quote, t) => {}
                    Ok(_) => errors.push(ResearchError::QuoteMissing {
                        area: area.clone(),
                        number: n,
                        quote: quote.clone(),
                        source: source.clone(),
                    }),
                    Err(m) => errors.push(ResearchError::SourceFailed {
                        area: area.clone(),
                        number: n,
                        source: source.clone(),
                        reason: m.clone(),
                    }),
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(crate::job::research::error::Error::ResearchErrors { errors }.into())
    }
}

/// The sources of an area, gathered to convert them all at once: a link cited in two findings is
/// downloaded only once and the comparison is in memory. Before, each quote started its own
/// container. `prior` keeps the error of each finding that does not get converted.
struct Sources {
    prior: Vec<Option<ResearchError>>,
    requests: Vec<check::TextSource>,
    from_finding: Vec<Option<usize>>,
}

fn join_sources(
    root: &Path,
    area: &str,
    findings: &[orquesta_domain::research::Finding],
) -> Sources {
    let mut prior: Vec<Option<ResearchError>> = (0..findings.len()).map(|_| None).collect();
    let mut requests: Vec<check::TextSource> = Vec::new();
    let mut from_finding: Vec<Option<usize>> = vec![None; findings.len()];
    for (k, h) in findings.iter().enumerate() {
        let n = h.number;
        if let Source::Path(r) = &h.source
            && !root.join(r).exists()
        {
            prior[k] = Some(ResearchError::PathNotFound {
                area: area.to_string(),
                number: n,
                path: r.clone(),
            });
            continue;
        }
        if h.quote.is_none() {
            continue;
        }
        let (source, command) = match &h.source {
            // `--fail`: a 404 or a 500 has to be a failure of the source, not an error page
            // converted to text that is later reported as "the quote does not appear".
            Source::Link(u) => (
                u,
                format!(
                    "f=$(mktemp) && curl -sSL --fail --max-time 30 {} -o \"$f\" && markitdown \"$f\"; r=$?; rm -f \"$f\"; exit $r",
                    quotes(u)
                ),
            ),
            Source::Path(r) => (r, format!("markitdown {}", quotes(r))),
            Source::Person { .. } => continue,
        };
        let i = match requests.iter().position(|p| &p.key == source) {
            Some(i) => i,
            None => {
                // A URL does not change while the job runs; a local path does, and the researcher
                // can fix it between attempts. That is why only the network one is cached.
                requests.push(check::TextSource {
                    key: source.clone(),
                    command,
                    cache: matches!(h.source, Source::Link(_)),
                });
                requests.len() - 1
            }
        };
        from_finding[k] = Some(i);
    }
    Sources {
        prior,
        requests,
        from_finding,
    }
}

pub(crate) struct ResearchRequest<'a> {
    pub c: &'a Combination,
    pub decl: &'a combination::Step,
    pub control: &'a Control,
}

/// What the researches of one same `researches` step share.
struct ResearchEnv<'a> {
    root: &'a Path,
    id: &'a JobId,
    p: &'a AgentStep<'a>,
    decl: &'a combination::Step,
    run_environment: &'a Environment,
    d: &'a PathBuf,
    base: &'a Path,
    research_root: &'a String,
    areas: &'a [&'a orquesta_domain::research::Area],
}

/// A `researches` step: one researcher per area to investigate in the approved map, in parallel and
/// with a new session, each writing only `<root>/<area>/`. Each one is checked when it finishes
/// and, if it does not pass, the error is returned to it once in its session. Afterwards, what was
/// left is checked again, and that no area to investigate is left without a folder.
pub(super) fn run_research(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    p: &AgentStep,
    request: &ResearchRequest<'_>,
    run_environment: &Environment,
) -> Result<Run, Halt> {
    let ResearchRequest { c, decl, control } = *request;
    let d = Project::new(root).job(id).dir();
    let before = snapshot(root, &[]).discard(Discard::SafeSide);
    crate::record::before(root, id, &p.name);
    // `read` guarantees the map step, its approval and a single directory in `writes`.
    let StepKind::Researches { map, .. } = &decl.kind else {
        return Err(crate::job::research::error::Error::NotResearch {
            name: decl.name.clone(),
        }
        .into());
    };
    let q = c.steps().iter().find(|q| &q.name == map).ok_or_else(|| {
        crate::job::research::error::Error::NoMapStep {
            name: decl.name.clone(),
        }
    })?;
    let file =
        q.map_file()
            .ok_or_else(|| crate::job::research::error::Error::StepProposesNoMap {
                name: decl.name.clone(),
                map: q.name.clone(),
            })?;
    let research_root = write_root(decl)?;
    let base = Path::new(&research_root);
    let map = approved_map(&Project::new(root).job(id), &q.name, &file)?;
    let new_decisions = orquesta_domain::research::to_research(&map, None);
    let areas: Vec<&orquesta_domain::research::Area> = map
        .areas
        .iter()
        .filter(|a| new_decisions.contains(&a.name))
        .collect();
    let job = Project::new(root).job(id);
    let (notices, personas) = (
        job.research_notices(&decl.name),
        job.research_people(&decl.name),
    );
    // What a previous run left does not count as this run's: neither the notes nor, in an area that
    // is investigated again, what it found before.
    for x in [&notices, &personas] {
        orquesta_core::file::delete_if_exists(x).ignore(Discard::Cleanup); // ignored: cleanup of previous findings; they are rewritten anyway
    }
    let amb = ResearchEnv {
        root,
        id,
        p,
        decl,
        run_environment,
        d: &d,
        base,
        research_root: &research_root,
        areas: &areas,
    };
    let mut done = run_pending(owner, &amb, control, before.as_ref())?;
    close_areas(&amb, &map, &new_decisions, &mut done)?;
    Ok(done)
}

/// The root a `researches` step writes to: its first `writes`.
fn write_root(decl: &combination::Step) -> Result<String, crate::job::research::error::Error> {
    decl.writes
        .as_deref()
        .unwrap_or_default()
        .first()
        .cloned()
        .ok_or_else(
            || crate::job::research::error::Error::ResearchWithoutWrites {
                name: decl.name.clone(),
            },
        )
}

/// Reads the approved map under the same rules: the person may have edited it before approving it.
fn approved_map(
    t: &OpenJob,
    step_map: &str,
    file: &str,
) -> Result<orquesta_domain::research::Map, Halt> {
    let approved = t.step_approved(step_map).join(file);
    orquesta_domain::research::read_map(&orquesta_core::file::read_text(&approved).require()?)
        .map_err(|e| {
            Halt::Stopped(Stoppage::Gate(Gate::ApprovedMapBad {
                path: approved.clone(),
                error: Box::new(e),
            }))
        })
}

/// Runs the pending areas in parallel, saves what changed and notes the ones that were kept.
fn run_pending(
    owner: &orquesta_core::Owner,
    amb: &ResearchEnv<'_>,
    control: &Control,
    before: Option<&BTreeMap<String, u64>>,
) -> Result<Run, Halt> {
    let ResearchEnv { root, id, p, .. } = *amb;
    let (pending, kept) = split_pending_areas(amb)?;
    // One block of numbers per fan-out: the areas and the log of the step that joins them.
    let n0 = super::logs::reserve_block(owner, root, id, pending.len() + 1)?;
    let mut done = in_parallel(
        &p.name,
        id,
        &pending,
        control,
        |k, (a, prompt, fingerprint)| run_area(owner, amb, n0 + k, a, prompt, fingerprint),
    )?;
    let run = format!("{:02}-{}", n0, p.name);
    done.notes
        .extend(save_changes(root, id, &p.name, &run, before, &[])?);
    if !kept.is_empty() {
        done.notes.push(orquesta_core::Text::new(
            format!(
                "kept {} already verified areas: {}",
                kept.len(),
                kept.join(", ")
            ),
            format!(
                "se conservaron {} áreas ya verificadas: {}",
                kept.len(),
                kept.join(", ")
            ),
        ));
    }
    Ok(done)
}

/// After the fan-out: checks the areas that were already there and, if there are no errors, closes
/// the research. Without a session to return an error to, a person decides.
fn close_areas(
    amb: &ResearchEnv<'_>,
    map: &orquesta_domain::research::Map,
    new_decisions: &[String],
    done: &mut Run,
) -> Result<(), Halt> {
    let research: Vec<&orquesta_domain::research::Area> = map
        .areas
        .iter()
        .filter(|a| matches!(a.decision, Decision::Research | Decision::Verified))
        .collect();
    let errors = check_previous_areas(amb, &research, new_decisions)?;
    if !errors.is_empty() {
        return Err(Halt::Stopped(Stoppage::Gate(Gate::OldResearch {
            name: amb.decl.name.clone(),
            id: amb.id.to_string(),
            errors,
        })));
    }
    close_research(amb, map, &research, done)
}

/// The areas to run, with their prompt and fingerprint, and the already verified ones that are kept.
type SplitAreas<'a> = (
    Vec<(&'a orquesta_domain::research::Area, String, u64)>,
    Vec<String>,
);

/// Splits the areas that must be investigated from those that already passed the check with this
/// same request. What already passed is kept; only what was missing or stopped complying is redone.
/// This is what keeps a restart from erasing an hour of research.
fn split_pending_areas<'a>(amb: &ResearchEnv<'a>) -> Result<SplitAreas<'a>, Halt> {
    let ResearchEnv {
        root,
        decl,
        p,
        run_environment,
        d,
        base,
        areas,
        ..
    } = *amb;
    // What already passed the check with this same request is kept; only what was missing or
    // stopped complying is redone. This is what keeps a restart from erasing an hour of research.
    let mut pending: Vec<(&orquesta_domain::research::Area, String, u64)> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    for a in areas {
        let own = base.join(&a.name);
        let questions: Vec<String> = a.questions.iter().map(|x| format!("- {x}")).collect();
        // What comes from the map, which a person may have edited, is replaced last: a `{x}` inside stays as is.
        let prompt = orquesta_domain::research::RESEARCH_PROMPT
            .replace("{dir}", &own.display().to_string())
            .replace("{shape}", orquesta_domain::research::FINDINGS_SHAPE)
            .replace("{area}", &a.name)
            .replace("{questions}", &questions.join("\n"))
            .replace("{why}", &a.why);
        // The mark ties what was done to the exact request: if the questions or the task change, it is void.
        let prompt = format!("{}{prompt}", p.prompt);
        let fingerprint = orquesta_core::fnv_bytes(prompt.as_bytes());
        let environment = RefCell::new(None);
        let done = already_done(
            &Project::new(amb.root).job(amb.id),
            &p.name,
            &a.name,
            fingerprint,
        ) && check_area(
            root,
            d,
            &format!("conservada-{}-{}", decl.name, a.name),
            &own,
            &environment,
            &run_environment.origin,
        )
        .discard(Discard::SafeSide)
        .is_some();
        if let Some(e) = environment.into_inner() {
            return Err(Halt::failure(
                crate::job::research::error::Error::AreaCheck { reason: e },
            ));
        }
        if done {
            kept.push(a.name.clone());
            continue;
        }
        orquesta_core::file::delete_if_exists(
            container::without_links(root, &own)?.join("findings.md"),
        )
        .ignore(Discard::Cleanup);
        pending.push((*a, prompt, fingerprint));
    }
    Ok((pending, kept))
}

/// Runs an area in its own directory, with the other areas hidden, and checks it when it finishes.
/// Who researches `a`: the agent its map entry names, else the one of the step. A model alone brings
/// its own harness (the same rule as the model of a plan step); a name that decides nothing keeps the step's.
fn area_agent<'a>(
    a: &'a orquesta_domain::research::Area,
    (step_harness, step_model): (orquesta_domain::harness::Harness, &'a str),
) -> (orquesta_domain::harness::Harness, &'a str) {
    match &a.agent {
        None => (step_harness, step_model),
        Some(g) => (
            g.harness
                .or_else(|| orquesta_env::harness::harness_for_model(g.model.trim()))
                .unwrap_or(step_harness),
            g.model.trim(),
        ),
    }
}

fn run_area(
    owner: &orquesta_core::Owner,
    amb: &ResearchEnv<'_>,
    n: usize,
    a: &orquesta_domain::research::Area,
    prompt: &str,
    fingerprint: &u64,
) -> Result<Run, Halt> {
    let ResearchEnv {
        root,
        id,
        p,
        run_environment,
        d,
        base,
        areas,
        ..
    } = *amb;
    let name = format!("{:02}-{}-{}", n, p.name, a.name);
    let own = base.join(&a.name);
    // The other areas are written at the same time: seeing them half-written adds nothing.
    let hidden = areas
        .iter()
        .filter(|o| o.name != a.name)
        .map(|o| base.join(&o.name))
        .collect();
    let m = Mounts {
        freezes: p.mounts.freezes.clone(),
        hidden,
        commit: p.mounts.commit.clone(),
        grow: p.mounts.grow.clone(),
        ..Mounts::with(Writes::Only(vec![own.clone()]))
    };
    let (harness, model) = area_agent(a, (p.harness, p.model));
    let environment = RefCell::new(None);
    let fix = |e: &str| {
        format!(
            "Your research in `{}` does not pass the check: {e}.\n\nFix only that file: you can change the source or correct the quote.",
            own.join("findings.md").display()
        )
    };
    let validate =
        |_: &Run| check_area(root, d, &name, &own, &environment, &run_environment.origin);
    let agent_request = AgentRequest {
        name: &name,
        harness,
        model,
        prompt,
        resume: None,
        mounts: &m,
    };
    let r = run_with_shape(
        root,
        id,
        &agent_request,
        run_environment,
        ShapeRules {
            validate: Box::new(validate),
            ask_fix: Box::new(fix),
            retry_name: Some(&super::logs::shape_retry_name(&name)),
        },
    );
    match environment.into_inner() {
        Some(e) => Err(Halt::failure(
            crate::job::research::error::Error::AreaCheck { reason: e },
        )),
        None => {
            let c = r.map(|(c, _)| c)?;
            mark_done(
                owner,
                &Project::new(amb.root).job(amb.id),
                &p.name,
                &a.name,
                *fingerprint,
            )?;
            Ok(c)
        }
    }
}

/// Checks again the areas that were not researched in this run and still exist.
/// Returns the errors of those that do not pass; if any fails, the check is cut short beforehand.
fn check_previous_areas(
    amb: &ResearchEnv<'_>,
    research: &[&orquesta_domain::research::Area],
    new_decisions: &[String],
) -> Result<Vec<String>, Halt> {
    let ResearchEnv {
        root,
        decl,
        run_environment,
        d,
        base,
        ..
    } = *amb;
    let (environment, mut errors) = (RefCell::new(None), Vec::new());
    for a in research
        .iter()
        .filter(|a| !new_decisions.contains(&a.name) && root.join(base).join(&a.name).is_dir())
    {
        if let Err(e) = check_area(
            root,
            d,
            &research_name(&decl.name, &a.name),
            &base.join(&a.name),
            &environment,
            &run_environment.origin,
        ) {
            errors.push(e.to_string());
        }
    }
    if let Some(e) = environment.into_inner() {
        return Err(Halt::failure(
            crate::job::research::error::Error::AreaCheck { reason: e },
        ));
    }
    Ok(errors)
}

/// After the run: what was left must cover the map; what is left over and the person sources are
/// noted so that the person and the reviewer can see them.
fn close_research(
    amb: &ResearchEnv<'_>,
    map: &orquesta_domain::research::Map,
    research: &[&orquesta_domain::research::Area],
    done: &mut Run,
) -> Result<(), Halt> {
    let ResearchEnv {
        root,
        id,
        decl,
        base,
        research_root,
        ..
    } = *amb;
    let job = Project::new(amb.root).job(amb.id);
    let (notices, personas) = (
        job.research_notices(&decl.name),
        job.research_people(&decl.name),
    );
    let mut existing: Vec<String> = orquesta_core::file::list(root.join(base))
        .if_exists()
        .discard(Discard::SafeSide)
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().discard(Discard::NotTheShape))
        .collect();
    existing.sort();
    let (lack, surplus) = orquesta_domain::research::coverage(map, &existing);
    if !lack.is_empty() {
        let areas: Vec<String> = lack.iter().map(|a| a.to_string()).collect();
        return Err(Halt::Stopped(Stoppage::Gate(Gate::ResearchWithoutArea {
            name: decl.name.clone(),
            id: id.to_string(),
            areas,
            root: research_root.clone(),
        })));
    }
    if !surplus.is_empty() {
        let lines: Vec<String> = surplus.iter().map(|s| format!("`{}` is not from an area to research or verify in the approved map: look at it when reviewing", base.join(s).display())).collect();
        orquesta_core::file::write_atomic(&notices, &(lines.join("\n") + "\n"))?;
        done.final_text += &format!(
            "\n\nOrquesta's notices about the research (in {}):\n- {}",
            notices.display(),
            lines.join("\n- ")
        );
    }
    // Who spoke as the interested party and who on their behalf: the reviewer and the person must see it.
    let mut entries = Vec::new();
    for a in research {
        let t = agent::read_text(root, base.join(&a.name).join("findings.md"), agent::CAP)
            .for_view()
            .unwrap_or_default();
        for h in orquesta_domain::research::read_findings(&t)
            .discard(Discard::View)
            .unwrap_or_default()
        {
            if let Source::Person { name, interested } = h.source {
                let role = if interested {
                    "interesado"
                } else {
                    "representative, not the stakeholder"
                };
                entries.push(format!("area `{}`, H-{}: {name}, {role}", a.name, h.number));
            }
        }
    }
    if !entries.is_empty() {
        orquesta_core::file::write_atomic(&personas, &(entries.join("\n") + "\n"))?;
        done.final_text += &format!(
            "\n\nPerson sources (in {}):\n- {}",
            personas.display(),
            entries.join("\n- ")
        );
    }
    Ok(())
}
