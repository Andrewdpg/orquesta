//! The pending items that depend on the project's baselines: a halt, and the way a red or missing
//! check changes what a run asks for.

use super::super::{Pending, Verb, alt, alt_seen, base, with};
use super::{choose, log, relative};
use orquesta_core::paths::Project;
use orquesta_core::{Locale, Text};
use orquesta_domain::baselines::Outcome;
use orquesta_engine::job::Row;
use std::path::Path;

/// A halt: if the baselines are the ones in red, they are checked; if not, the gate that halted.
pub(super) fn from_halted(
    root: &Path,
    f: &Row,
    project: &Project,
    paths: &orquesta_core::paths::OpenJob,
) -> Pending {
    let t = &f.job;
    let baselines_reason = t.baselines.as_ref().and_then(|u| match &u.outcome {
        Outcome::Pass => None,
        Outcome::NotMet { reason, .. } => Some(baselines_not_met(reason)),
        Outcome::CouldNot { reason, .. } => Some(baselines_could_not(reason)),
    });
    if let Some(reason) = baselines_reason {
        let mut evidence = choose(root, vec![relative(project, orquesta_store::path(paths))]);
        evidence.extend(baseline_evidence(root, f));
        return base(
            f,
            Verb::Check,
            reason,
            evidence,
            Text::new(
                "runs the environment and the checks again without launching an agent; if they pass, the job goes back to the stage before the halt",
                "vuelve a correr el entorno y las comprobaciones sin lanzar un agente; si pasan, la tarea vuelve a la etapa anterior al freno",
            ),
        );
    }
    let reason = t
        .halt_reason()
        .cloned()
        .filter(|r| !r.get(Locale::En).trim().is_empty())
        .unwrap_or_else(|| {
            Text::new(
                "a gate halted the step; look at the evidence before running again",
                "una compuerta frenó el paso; hay que mirar la evidencia antes de volver a correr",
            )
        });
    let mut evidence = choose(root, vec![relative(project, orquesta_store::path(paths))]);
    evidence.extend(log(root, f));
    base(
        f,
        Verb::Run,
        reason,
        evidence,
        Text::new(
            "runs the same step again; what is already met is not repeated, but if the gate fails again, it halts again",
            "vuelve a correr el mismo paso; lo ya cumplido no se repite, pero si la compuerta vuelve a fallar, vuelve a frenar",
        ),
    )
}

/// The baselines take precedence over the normal step. An environment failure is not the author's: it
/// is checked first. A code failure goes back to the author; the review stays available as an alternative.
pub(super) fn with_baselines(root: &Path, f: &Row, p: Pending) -> Pending {
    let Some(u) = &f.job.baselines else { return p };
    let mut evidence = baseline_evidence(root, f);
    match &u.outcome {
        Outcome::Pass => p,
        Outcome::CouldNot { reason, .. } => {
            evidence.extend(p.evidence.iter().cloned());
            let mut alternatives = vec![alt(
                p.action.clone(),
                Text::new(
                    "does the step that was due, even though the baselines could not be run",
                    "hace el paso que correspondía, aunque las bases no se hayan podido correr",
                ),
            )];
            alternatives.extend(p.alternatives.iter().map(|a| {
                if a.action == Verb::ApproveJob {
                    alt_seen(Verb::ApproveJob, approve_with_red_baselines())
                } else {
                    a.clone()
                }
            }));
            with(
                base(
                    f,
                    Verb::Check,
                    baselines_could_not(reason),
                    evidence,
                    Text::new(
                        "runs the environment and the checks again without launching an agent; the author is not sent back because the failure is not in their code",
                        "vuelve a correr el entorno y las comprobaciones sin lanzar un agente; no se le devuelve al autor porque el fallo no es de su código",
                    ),
                ),
                alternatives,
            )
        }
        Outcome::NotMet { reason, .. } => {
            evidence.extend(p.evidence.iter().cloned());
            // In `reviewed` the author has a review to apply: that remains the step.
            let action = match p.action {
                Verb::Fix => Verb::Fix,
                _ => Verb::Continue,
            };
            let consequence = if action == Verb::Fix {
                Text::new(
                    "the author applies the review and, in the same session, fixes what the baselines flag",
                    "el autor aplica la revisión y, en la misma sesión, arregla lo que marcan las bases",
                )
            } else {
                Text::new(
                    "the author resumes their session so the baselines pass; they are checked again afterwards",
                    "el autor reanuda su sesión para que pasen las bases; después se vuelven a comprobar",
                )
            };
            let mut alternatives = Vec::new();
            if action != Verb::Review {
                alternatives.push(alt(
                    Verb::Review,
                    Text::new(
                        "a reviewer in a new session looks for what the author did not see; even with the baselines red, the review is still allowed",
                        "un revisor con sesión nueva busca lo que el autor no vio; aunque las bases estén en rojo, la revisión sigue permitida",
                    ),
                ));
            }
            alternatives.push(alt(
                Verb::Check,
                Text::new(
                    "runs the baselines again without launching an agent; useful after fixing the environment or the tree",
                    "vuelve a correr las bases sin lanzar un agente; sirve después de arreglar el entorno o el árbol",
                ),
            ));
            alternatives.push(alt_seen(Verb::ApproveJob, approve_with_red_baselines()));
            with(
                base(f, action, baselines_not_met(reason), evidence, consequence),
                alternatives,
            )
        }
    }
}

pub(super) fn baseline_evidence(root: &Path, f: &Row) -> Vec<String> {
    let project = Project::new(root);
    let mut evidence = choose(root, vec![relative(&project, project.baselines())]);
    evidence.extend(log(root, f));
    evidence
}

pub(super) fn baselines_not_met(reason: &Text) -> Text {
    Text::new(
        format!(
            "the project's baselines are not met: {}",
            reason.get(Locale::En)
        ),
        format!(
            "las bases del proyecto no cumplen: {}",
            reason.get(Locale::Es)
        ),
    )
}

pub(super) fn baselines_could_not(reason: &Text) -> Text {
    Text::new(
        format!(
            "the project's baselines could not be run: {}",
            reason.get(Locale::En)
        ),
        format!(
            "las bases del proyecto no se pudieron correr: {}",
            reason.get(Locale::Es)
        ),
    )
}

pub(super) fn approve_with_red_baselines() -> Text {
    Text::new(
        "approves the job with the baselines in red",
        "da la tarea por aprobada con las bases en rojo",
    )
}
