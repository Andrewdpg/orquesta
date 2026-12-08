use super::persistence::load;
use super::registry::decide;
use crate::R;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable, JobId};
use orquesta_domain::decisions::{
    Decision, Effect, Inherited, Level, Mark, Output, Question, id_number,
};
use std::path::{Path, PathBuf};

pub fn load_inherited(root: &Path, id: &JobId) -> R<Vec<Inherited>> {
    Ok(crate::store::read(&Project::new(root).job(id))?.inherited)
}

/// Tests only: saves while taking the data lock.
#[cfg(test)]
pub(super) fn save_inherited(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    h: &[Inherited],
) -> R<()> {
    crate::job::persistence::with_section(owner, root, id, |s| {
        s.save_inherited(h);
        Ok::<_, crate::Error>(())
    })
}

/// The question of a transitive origin that names `hid` (`<trabajo>/Q-n`): its project, the
/// normalized id and the owner's decision.
fn find_inherited(
    origins: &[(PathBuf, String)],
    hid: &str,
) -> R<Option<(PathBuf, String, Decision)>> {
    let Some((t, p)) = hid.trim().split_once('/') else {
        return Ok(None);
    };
    let Some(n) = id_number(p) else {
        return Ok(None);
    };
    let pid = format!("Q-{n}");
    // Decisions of an owner that cannot be read are an error, not "not there": the inherited
    // question may be one that halts (8r, A5).
    for (r, o) in origins.iter().filter(|(_, o)| o == t) {
        let ds = load(r, &crate::job::verify_id(o)?)?;
        if let Some(d) = ds.into_iter().find(|d| d.id == pid) {
            return Ok(Some((r.clone(), format!("{t}/{pid}"), d)));
        }
    }
    Ok(None)
}

/// Whether the question mentions a path the job's scope leaves out. If the job cannot be read it does
/// not: it is the safe side, the question halts.
fn outside_scope(root: &Path, id: &str, q: &Question) -> bool {
    crate::job::verify_id(id)
        .and_then(|id| crate::job::load(root, &id))
        .discard(Discard::SafeSide)
        .is_some_and(|j| {
            j.scope
                .mentions_outside(&[&q.question, &q.depends])
                .is_some()
        })
}

/// Whether the entry halts the step: an own `short` without `is_discovered`, or an inherited `short`
/// whose question is still open in its owner. Returns how to name it and its text.
/// Failing to read the origins or the owner's decisions is an error: keeping quiet about it would let
/// through a step that had to halt.
pub fn halts_step(root: &Path, id: &str, q: &Question) -> R<Option<(String, String)>> {
    if q.level != Level::Short {
        return Ok(None);
    }
    let Some(h) = &q.inherits else {
        // A question about what the job's scope leaves out is registered closed: it halts nothing.
        let outside = q.is_discovered.is_none() && outside_scope(root, id, q);
        return Ok(
            (q.is_discovered.is_none() && !outside).then(|| (String::new(), q.question.clone()))
        );
    };
    let origins = crate::links::origins(root, id)?;
    let Some((_, hid, d)) = find_inherited(&origins, h)? else {
        return Ok(None);
    };
    Ok((d.mark == Mark::Open).then_some((hid, d.question)))
}

/// Records the level that `id` declares for each inherited question of `ps`. The question has to
/// exist in some transitive origin; if it repeats, `level` and `depends` are updated.
pub(super) fn declare_inherited(
    s: &crate::job::persistence::Section,
    root: &Path,
    id: &JobId,
    step: &str,
    ps: &[Question],
) -> R<()> {
    let mut h = s.load_inherited();
    let origins = crate::links::origins(root, id)?;
    for q in ps {
        let Some(requested) = q.inherits.as_deref() else {
            continue;
        };
        let Some((r, hid, _)) = find_inherited(&origins, requested)? else {
            return Err(crate::decisions::error::Error::UnknownInheritance {
                id: id.to_string(),
                step: step.to_string(),
                question: requested.trim().to_string(),
            }
            .into());
        };
        let depends = q.depends.trim().to_string();
        match h.iter_mut().find(|x| x.id == hid) {
            Some(x) => {
                x.level = q.level;
                x.depends = depends;
            }
            None => h.push(Inherited {
                id: hid,
                root: r.to_string_lossy().into_owned(),
                level: q.level,
                step: step.into(),
                depends,
                assumption: None,
                assumption_unix: None,
            }),
        }
    }
    s.save_inherited(&h);
    Ok(())
}

/// Decides an inherited question (`<t>/Q-n`). The question belongs to its owner: the answer and the
/// delegation are written there; the assumption and the level belong to this job and stay in
/// `inherited.yaml`.
pub(super) fn decide_inherited(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    p: &str,
    output: Output,
) -> R<Effect> {
    let origins = crate::links::origins(root, id)?;
    let Some((r, hid, _)) = find_inherited(&origins, p)? else {
        return Err(crate::decisions::error::Error::ForeignInheritance {
            id: id.to_string(),
            question: p.trim().to_string(),
        }
        .into());
    };
    // The question belongs to another job: the one that made it.
    let (owner_job, pid) = hid
        .split_once('/')
        .expect("the inherited lookup normalizes the id");
    match output {
        // Out of scope is a decision about the question itself, so the owner takes it like an answer:
        // the question of another job is never closed by a `change_inherited` entry of this one.
        Output::Answer(_) | Output::Delegate | Output::OutOfScope => {
            decide(owner, &r, &crate::job::verify_id(owner_job)?, pid, output)
        }
        Output::Research => Err(crate::decisions::error::Error::InheritanceNotResearched {
            id: id.to_string(),
            hid: hid.clone(),
            owner: owner_job.to_string(),
        }
        .into()),
        Output::Assumption(t) => change_inherited(owner, root, id, &r, &hid, |h| {
            let t = t.trim();
            if t.is_empty() {
                return Err(crate::decisions::error::Error::EmptyDecision {
                    id: id.to_string(),
                    question: hid.clone(),
                }
                .into());
            }
            // Choosing an assumption lets work go on from it: it arrives as news to this job.
            if h.assumption.as_deref() == Some(t) {
                return Ok(Effect::Nothing);
            }
            h.assumption = Some(t.to_string());
            h.assumption_unix = Some(orquesta_core::now_unix());
            Ok(Effect::Continue)
        }),
        Output::Block { level } => change_inherited(owner, root, id, &r, &hid, |h| {
            if let Some(n) = level {
                h.level = n;
            }
            Ok(Effect::Nothing)
        }),
    }
}

/// Changes, under the data lock of `id`, the `hid` entry of `inherited.yaml` (creates it if it was
/// not there) and saves it. `change` says what effect it had.
fn change_inherited(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    r: &Path,
    hid: &str,
    change: impl FnOnce(&mut Inherited) -> R<Effect>,
) -> R<Effect> {
    crate::job::persistence::with_section(owner, root, id, |s| {
        let mut h = s.load_inherited();
        let i = match h.iter().position(|x| x.id == hid) {
            Some(i) => i,
            None => {
                h.push(Inherited {
                    id: hid.to_string(),
                    root: r.to_string_lossy().into_owned(),
                    level: Level::Free,
                    step: String::new(),
                    depends: String::new(),
                    assumption: None,
                    assumption_unix: None,
                });
                h.len() - 1
            }
        };
        let effect = change(&mut h[i])?;
        s.save_inherited(&h);
        Ok(effect)
    })
}
