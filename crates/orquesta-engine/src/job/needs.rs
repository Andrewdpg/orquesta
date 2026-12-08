//! The environment an agent asks for (phase F.6).
//!
//! A step leaves `needs.yaml` beside its note. Orquesta validates it, writes it into a preparation
//! proposal (the open one, or a new one made from the project's current files) and stops the job until a
//! person saves that proposal. The agent never changes the environment: the person confirms, and
//! saving builds the image first (D.4). Then the same step runs again, now with what it asked for.

use super::persistence::with_section;
use super::prepare::{next_preparation, preparation_job, preparation_proposals};
use super::read::load;
use super::types::{Gate, Halt, Stoppage};
use crate::R;
use orquesta_core::file::{agent, write_atomic};
use orquesta_core::paths::{BASELINES, DOCKERFILE, Project, SERVICES, WHY};
use orquesta_core::{Discard, Discardable, JobId};
use orquesta_domain::needs::{Kind, Need, dockerfile_lines, parse};
use orquesta_env::environment::Environment;
use std::fs;
use std::path::Path;

/// A step that ran: if it asked for something, the job stops with the proposal ready to save.
pub(super) fn ingest(
    root: &Path,
    id: &JobId,
    step: &str,
    environment: &Environment,
) -> Result<(), Halt> {
    let job = Project::new(root).job(id);
    let file = format!("{step}.needs.yaml");
    let Some(text) = agent::read_text(&job.notes(), &file, agent::CAP).if_exists()? else {
        return Ok(());
    };
    let needs = parse(&text).map_err(|problems| {
        Halt::Stopped(Stoppage::Gate(Gate::NeedsInvalid {
            id: id.to_string(),
            step: step.to_string(),
            problems,
        }))
    })?;
    let proposal = propose(root, id, step, &needs, environment)?;
    // It is consumed: what stays is the proposal, which a person reads and saves.
    orquesta_core::file::delete_if_exists(job.needs_of(step)).ignore(Discard::Cleanup); // ignored: the proposal already has it
    Err(Halt::Stopped(Stoppage::Gate(Gate::NeedsEnvironment {
        id: id.to_string(),
        step: step.to_string(),
        proposal,
        names: needs.iter().map(|n| n.name.clone()).collect(),
    })))
}

/// The proposal's four files with the needs applied; the id of the preparation job that holds them.
fn propose(
    root: &Path,
    id: &JobId,
    step: &str,
    needs: &[Need],
    environment: &Environment,
) -> R<String> {
    let project = Project::new(root);
    let (pid, new) = match preparation_proposals(root)?.into_iter().next() {
        Some((pid, _)) => (pid, false),
        None => (next_preparation(root), true),
    };
    let pjob = project.job(&super::verify_id(&pid)?);
    let dir = pjob.proposal();
    orquesta_core::io(fs::create_dir_all(&dir), &dir)?;
    if new {
        let t = load(root, id)?;
        let seeded = preparation_job(t.harness, &t.model, String::new());
        with_section(environment.owner(), root, &super::verify_id(&pid)?, |s| {
            Ok(s.save_job(&seeded).map(|_| ())?)
        })?;
    }
    // What the proposal holds now, or the project's current piece, or an empty one.
    let piece = |name: &str, current: std::path::PathBuf, empty: &str| -> R<String> {
        if let Some(t) = agent::read_text(&dir, name, agent::CAP).if_exists()? {
            return Ok(t);
        }
        Ok(orquesta_core::file::read_text(current)
            .if_exists()?
            .unwrap_or_else(|| empty.to_string()))
    };
    let base = format!("FROM {}\n", orquesta_env::container::IMAGE);
    let mut dockerfile = piece(DOCKERFILE, project.dockerfile(), &base)?;
    let services = piece(SERVICES, project.services(), "[]\n")?;
    let baselines = piece(BASELINES, project.baselines(), "{}\n")?;
    let mut why = piece(
        WHY,
        std::path::PathBuf::new(),
        "# What agents asked of the environment\n",
    )?;
    let mut checks = Vec::new();
    for n in needs {
        why.push_str(&format!(
            "\n- `{}` ({:?}), asked by `{id}` at step `{step}`: {}",
            n.name, n.kind, n.why
        ));
        for line in dockerfile_lines(n) {
            if !dockerfile.lines().any(|l| l == line) {
                dockerfile = format!("{}\n{line}\n", dockerfile.trim_end());
            }
        }
        if n.kind == Kind::Baseline {
            checks.push(n);
        }
    }
    let baselines = add_checks(root, &dir.join(BASELINES), &baselines, &checks)?;
    for (name, text) in [
        (DOCKERFILE, dockerfile),
        (SERVICES, services),
        (BASELINES, baselines),
        (WHY, why),
    ] {
        write_atomic(&dir.join(name), &text)?;
    }
    Ok(pid)
}

/// The baselines text with the asked checks added (the ones it already has are left as they are).
fn add_checks(root: &Path, path: &Path, text: &str, checks: &[&Need]) -> R<String> {
    if checks.is_empty() {
        return Ok(text.to_string());
    }
    let mut b = crate::baselines::from_text_in(root, path, text)?;
    for n in checks {
        if b.checks.iter().all(|c| c.name != n.name) {
            b.checks.push(crate::baselines::BaselineCheck {
                name: n.name.clone(),
                command: n.check.clone().unwrap_or_default(),
                ..Default::default()
            });
        }
    }
    serde_saphyr::to_string(&b).map_err(|source| {
        crate::job::error::Error::BaselinesNotSerialized {
            source: Box::new(source),
        }
        .into()
    })
}
