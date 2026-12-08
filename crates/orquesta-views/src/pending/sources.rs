//! The disk sources of a pending item: what each stage asks for, what arrived from the origins, and
//! which questions were left open. It derives the model of `super` without keeping state of its own.

use super::{Alternative, Pending, Verb, alt, base, priority, with};
use orquesta_core::{Discard, Discardable, JobId, Locale, Text, ago};
use orquesta_domain::job::Stage;
use orquesta_engine::decisions as engine_decisions;
use orquesta_engine::job::{self, Row};

use orquesta_core::paths::{BASELINES, DOCKERFILE, Project, SERVICES};
use orquesta_domain::decisions;
use orquesta_engine::R;
use std::path::Path;

mod baselines;
mod run;
use baselines::{from_halted, with_baselines};
use run::{fix_findings, no_review_after};

/// What is waiting on a person, in order of urgency.
pub fn pending(root: &Path) -> R<Vec<Pending>> {
    let rows = crate::rows::state(root);
    pending_of(root, &rows)
}

/// The same count with the rows that another caller already read: the server's home builds it in one pass.
pub fn pending_of(root: &Path, rows: &[R<Row>]) -> R<Vec<Pending>> {
    let mut out: Vec<(u8, Pending)> = Vec::new();
    for row in rows {
        // A job that cannot be read is already reported in `state`; it does not hide the pending items or
        // the activity of the others.
        let Some(f) = row.as_ref().discard(Discard::View) else {
            continue;
        };
        // While an agent runs there is nothing to decide: the actions would clash with the lock.
        if f.lock.is_some() {
            continue;
        }
        for p in from_decisions(root, f)? {
            out.push((priority(f.job.stage(), &p.action), p));
        }
        // Catching up replaces the normal follow-up of a run; in an approved job it is added, because
        // closing it is still valid.
        let up_to_date = from_news(root, f)?;
        let replaces = up_to_date.is_some() && f.job.stage() == Stage::Run;
        if let Some(p) = up_to_date {
            out.push((priority(f.job.stage(), &p.action), p));
        }
        if !replaces && let Some(p) = from_stage(root, f)? {
            out.push((priority(f.job.stage(), &p.action), p));
        }
    }
    out.sort_by_key(|(n, _)| *n);
    Ok(out.into_iter().map(|(_, p)| p).collect())
}

/// Open questions are added to the normal pending list.
fn from_decisions(root: &Path, f: &Row) -> R<Vec<Pending>> {
    let id = &f.id;
    let project = Project::new(root);
    let paths = project.job(id);
    let ds = engine_decisions::current(root, id)?;
    let now = orquesta_core::now_unix();
    let mut out = Vec::new();
    // The pending item is shown even if the approved combination cannot be read: the detail already
    // reports that error, and the gates that decide (approve, the short open question, the DAG) propagate it.
    let plan = job::approved_plan(root, id)
        .discard(Discard::View)
        .unwrap_or(None);
    for d in &ds {
        // An open `free` does not halt anything; the one that researches a plan step is seen by the person
        // only if it is not resolved. A `free` that was already decided and then changed does ask for a fix.
        if (d.mark == decisions::Mark::Open && d.level == decisions::Level::Free)
            || decisions::in_discovery(d, plan.as_ref())
        {
            continue;
        }
        // Only an open question waits on the person here.
        if d.mark != decisions::Mark::Open {
            continue;
        }
        let age = now.saturating_sub(d.unix);
        let reason = Text::new(
            format!(
                "question `{}` has been open for {}: {}",
                d.id,
                orquesta_core::duration(age),
                d.question
            ),
            format!(
                "la pregunta `{}` está abierta desde {}: {}",
                d.id,
                ago(age, Locale::Es),
                d.question
            ),
        );
        let consequence = Text::new(
            "answer, delegate, research, leave it open or choose an assumption; the output is recorded in `decisions.yaml`",
            "responder, delegar, investigar, dejarla abierta o elegir un supuesto; la salida queda registrada en `decisions.yaml`",
        );
        let mut p = base(
            f,
            Verb::Decide {
                question: d.id.clone(),
            },
            reason,
            choose(root, vec![orquesta_store::decisions_evidence(&paths)]),
            consequence,
        );
        p.alternatives = question_alternatives(&d.id);
        out.push(p);
    }
    Ok(out)
}

/// The ways out of an open question, besides answering it with the main action.
fn question_alternatives(id: &str) -> Vec<Alternative> {
    let question = || id.to_string();
    vec![
        alt(
            Verb::DecideAnswer {
                question: question(),
            },
            Text::new(
                "answer the question with a text",
                "responder la pregunta con un texto",
            ),
        ),
        alt(
            Verb::DecideDelegate {
                question: question(),
            },
            Text::new(
                "delegate: the next author step decides for you",
                "delegate: el próximo paso de autor decide por ti",
            ),
        ),
        alt(
            Verb::DecideResearch {
                question: question(),
            },
            Text::new(
                "research in a separate step before deciding",
                "investigar con un paso aparte, antes de decidir",
            ),
        ),
        alt(
            Verb::DecideBlock {
                question: question(),
            },
            Text::new(
                "leave it open, with the same level or another",
                "dejarla abierta, con el mismo nivel u otro",
            ),
        ),
        alt(
            Verb::DecideAssumption {
                question: question(),
            },
            Text::new(
                "choose an assumption and keep working on it",
                "elegir un supuesto y seguir trabajando sobre él",
            ),
        ),
    ]
}

/// Everything that reached the job (answers, changes, origins approved again) is one pending item: a
/// step in a new session reviews it together, instead of one session per piece of news.
pub(super) fn from_news(root: &Path, f: &Row) -> R<Option<Pending>> {
    let id = &f.id;
    let project = Project::new(root);
    let paths = project.job(id);
    if !matches!(f.job.stage(), Stage::Run | Stage::Approved) {
        return Ok(None);
    }
    // With a review still unanswered, resuming already carries the decisions: it would add another session
    // with nothing new.
    if f.job.stage() == Stage::Run && plan_asks_fix(root, id) {
        return Ok(None);
    }
    // A broken origin or an unreadable record must not halt the listing of the others: it is shown as a
    // pending item of this job, with the error, so that the person sees it and fixes it.
    let n = match orquesta_engine::links::news(root, id) {
        Ok(n) => n,
        Err(e) => {
            return Ok(Some(base(
                f,
                Verb::CatchUp,
                Text::new(
                    format!("could not see what reached it: {}", e.message(Locale::En)),
                    format!("no se pudo ver qué le llegó: {}", e.message(Locale::Es)),
                ),
                vec![orquesta_store::job_evidence(&paths)],
                Text::new(
                    "catch-up tries again and repeats the error until it is fixed",
                    "ponerse al día vuelve a intentarlo y repite el error hasta que se arregle",
                ),
            )));
        }
    };
    if n.questions.is_empty() && n.origins.is_empty() && n.inaccessible.is_empty() {
        return Ok(None);
    }
    let say = |l: Locale| {
        let mut parts = Vec::new();
        if !n.questions.is_empty() {
            parts.push(n.questions.join(", "));
        }
        if !n.origins.is_empty() {
            let ts: Vec<&str> = n.origins.iter().map(|o| o.job.as_str()).collect();
            let ts = ts.join(", ");
            parts.push(l.pick(format!("changes from {ts}"), format!("cambios de {ts}")));
        }
        let mut reason: Vec<String> = Vec::new();
        if !parts.is_empty() {
            let parts = parts.join(", ");
            reason.push(l.pick(
                format!("it received: {parts}"),
                format!("le llegó: {parts}"),
            ));
        }
        // It carries on with the latest it had, but the person has to see that it was lost.
        reason.extend(n.inaccessible.iter().map(|o| {
            l.pick(
                format!("cannot read the origin {o}"),
                format!("no se puede leer el origen {o}"),
            )
        }));
        reason.join("; ")
    };
    Ok(Some(base(
        f,
        Verb::CatchUp,
        Text::new(say(Locale::En), say(Locale::Es)),
        choose(root, vec![orquesta_store::decisions_evidence(&paths)]),
        Text::new(
            "a step in a new session checks what it affects and fixes what is marked",
            "un paso en sesión nueva revisa qué le afecta y corrige lo marcado",
        ),
    )))
}

fn from_stage(root: &Path, f: &Row) -> R<Option<Pending>> {
    let t = &f.job;
    let id = &f.id;
    let project = Project::new(root);
    let paths = project.job(id);
    if t.kind.is_preparation() {
        let evidence = choose(
            root,
            [DOCKERFILE, SERVICES, BASELINES, orquesta_core::paths::WHY]
                .iter()
                .map(|n| relative(&project, paths.proposal().join(n)))
                .collect(),
        );
        return Ok(Some(base(
            f,
            Verb::SavePreparation,
            Text::new(
                format!(
                    "the agent left a preparation proposal{}; you still have to review it and save it or discard it",
                    last_run(f)
                ),
                format!(
                    "el agente dejó una propuesta de preparación{}; falta que la revises y la guardes o la descartes",
                    last_run(f)
                ),
            ),
            evidence,
            Text::new(
                "what is left in the forms is applied to `.orquesta/` and the preparation job is archived",
                "lo que quede en los formularios se aplica a `.orquesta/` y la tarea de preparación se archiva",
            ),
        )));
    }
    let p = match t.stage() {
        Stage::Closed => return Ok(None),
        Stage::Proposal => from_proposal(root, f, &project, &paths),
        Stage::Ready => from_list(root, f, &project, &paths),
        Stage::Halted => from_halted(root, f, &project, &paths),
        Stage::Paused => base(
            f,
            Verb::Resume,
            pause_reason(root, id),
            choose(root, vec![relative(&project, paths.pause_file())]),
            Text::new(
                "resumes from the cursor; what already passed its check is not repeated",
                "retoma desde el cursor; lo que ya pasó su comprobación no se repite",
            ),
        ),
        Stage::Wait => from_wait(root, f, &project, &paths)?,
        Stage::Run => pending_of_run(root, f),
        Stage::Approved => {
            let by = t.approval().as_ref().map(|a| a.by.clone());
            let who = |fallback: &str| by.clone().unwrap_or_else(|| fallback.to_string());
            base(
                f,
                Verb::Close,
                Text::new(
                    format!("approved by {}; it still has to be closed", who("a person")),
                    format!("aprobado por {}; falta cerrarlo", who("una persona")),
                ),
                vec![],
                Text::new(
                    "the job is archived as a record; nothing is deleted",
                    "la tarea queda archivada como registro; no se borra nada",
                ),
            )
        }
    };
    let p = match t.stage() {
        Stage::Run => with_baselines(root, f, p),
        _ => p,
    };
    Ok(Some(p))
}

/// A proposed combination waits for someone to review it: it is approved, or rejected with its reason.
fn from_proposal(
    root: &Path,
    f: &Row,
    project: &Project,
    paths: &orquesta_core::paths::OpenJob,
) -> Pending {
    let t = &f.job;
    let evidence = choose(
        root,
        vec![
            relative(project, orquesta_store::path(paths)),
            relative(project, paths.upstream_changes()),
        ],
    );
    with(
        base(
            f,
            Verb::ApproveCombination,
            match &t.rejection() {
                Some(r) if r.stage == Stage::Proposal => Text::new(
                    format!(
                        "the combination was rejected: {}. Edit it and approve it again",
                        r.reason
                    ),
                    format!(
                        "la combinación fue rechazada: {}. Edítala y apruébala de nuevo",
                        r.reason
                    ),
                ),
                _ => Text::new(
                    "the combination is proposed and waits for you to review it",
                    "la combinación está propuesta y espera que la revises",
                ),
            },
            evidence,
            Text::new(
                "it is frozen and `run` executes it from the cursor; editing it afterwards forces approving it again",
                "queda congelada y `run` la ejecuta desde el cursor; editarla después obliga a reaprobarla",
            ),
        ),
        vec![alt(
            Verb::RejectCombination,
            Text::new(
                "the reason is recorded; the combination stays in proposal so it can be edited",
                "queda registrado el motivo; la combinación sigue en propuesta para editarla",
            ),
        )],
    )
}

/// An approved combination still has to be run from the cursor.
fn from_list(
    root: &Path,
    f: &Row,
    project: &Project,
    paths: &orquesta_core::paths::OpenJob,
) -> Pending {
    let id = &f.id;
    let total = crate::rows::declared_steps(root, id);
    let reason = match total {
        Some(n) if n > 0 => Text::new(
            format!(
                "the combination is approved and the cursor is at step {} of {n}",
                (f.cursor + 1).min(n)
            ),
            format!(
                "la combinación está aprobada y el cursor está en el paso {} de {n}",
                (f.cursor + 1).min(n)
            ),
        ),
        _ => Text::new(
            "the combination is approved and still has to be run",
            "la combinación está aprobada y falta correrla",
        ),
    };
    let mut evidence = choose(root, vec![relative(project, orquesta_store::path(paths))]);
    evidence.extend(log(root, f));
    with(
        base(
            f,
            Verb::Run,
            reason,
            evidence,
            Text::new(
                "runs the steps from the cursor; if a gate does not pass, it exits with 3 and does not advance",
                "corre los pasos desde el cursor; si una compuerta no pasa, sale con 3 y no avanza",
            ),
        ),
        vec![alt(
            Verb::Pause,
            Text::new(
                "stops launching new agents and waits for those in flight",
                "deja de lanzar agentes nuevos y espera a los que están en vuelo",
            ),
        )],
    )
}

/// A step left an output that has to be approved or rejected before the cursor advances.
fn from_wait(
    root: &Path,
    f: &Row,
    project: &Project,
    paths: &orquesta_core::paths::OpenJob,
) -> R<Pending> {
    let t = &f.job;
    let id = &f.id;
    let step = job::waiting_step(root, id)?.name.clone();
    let evidence = choose(
        root,
        vec![
            relative(project, paths.output(&step)),
            relative(project, paths.original(&step)),
        ],
    );
    Ok(with(
        base(
            f,
            Verb::ApproveOutput { step: step.clone() },
            match &t.rejection() {
                Some(r) if r.stage == Stage::Wait && r.step.as_deref() == Some(step.as_str()) => {
                    Text::new(
                        format!(
                            "the output of `{step}` was rejected: {}. Edit it and approve it again",
                            r.reason
                        ),
                        format!(
                            "la salida de `{step}` fue rechazada: {}. Edítala y apruébala de nuevo",
                            r.reason
                        ),
                    )
                }
                _ => Text::new(
                    format!(
                        "the step `{step}` left an output and it has to be approved before going on"
                    ),
                    format!("el paso `{step}` dejó una salida y hay que aprobarla antes de seguir"),
                ),
            },
            evidence,
            Text::new(
                format!(
                    "what you edit in `output-{step}/` is copied to `approved-{step}/` and the cursor advances"
                ),
                format!(
                    "lo que edites en `output-{step}/` se copia a `approved-{step}/` y el cursor avanza"
                ),
            ),
        ),
        vec![alt(
            Verb::RejectOutput { step },
            Text::new(
                "the reason is recorded; the stage stays waiting",
                "queda registrado el motivo; la etapa sigue en espera",
            ),
        )],
    ))
}

fn plan_of(root: &Path, id: &JobId) -> Option<orquesta_domain::combination::Combination> {
    let plans = orquesta_store::read(&Project::new(root).job(id))
        .discard(Discard::View)?
        .plans;
    let (_, text) = plans.current()?;
    orquesta_engine::combination::read(root, text).discard(Discard::View)
}

fn review_has_findings(root: &Path, id: &JobId, step: &str) -> bool {
    let p = Project::new(root).job(id).review(step);
    orquesta_core::file::read_text(p)
        .for_view()
        .and_then(|t| orquesta_domain::findings::count(&t).discard(Discard::View))
        .is_some_and(|n| n > 0)
}

/// A review with findings that no fix has answered yet: the step that takes precedence is fix.
fn plan_asks_fix(root: &Path, id: &JobId) -> bool {
    let Some(c) = plan_of(root, id) else {
        return false;
    };
    let Some(i) = c
        .steps()
        .iter()
        .rposition(|p| p.shape == orquesta_domain::combination::DeclaredShape::Review)
    else {
        return false;
    };
    let answered = c.steps()[i + 1..]
        .iter()
        .any(|p| p.shape == orquesta_domain::combination::DeclaredShape::Answer);
    !answered && review_has_findings(root, id, &c.steps()[i].name)
}

fn pending_of_run(root: &Path, f: &Row) -> Pending {
    let id = &f.id;
    let project = Project::new(root);
    let paths = project.job(id);
    let mut evidence = choose(root, vec![relative(&project, orquesta_store::path(&paths))]);
    evidence.extend(log(root, f));
    let Some(c) = plan_of(root, id) else {
        return base(
            f,
            Verb::ApproveJob,
            Text::new(
                "all the steps ran; a person still has to approve",
                "corrieron todos los pasos; falta la aprobación de una persona",
            ),
            evidence,
            approval_recorded(),
        );
    };
    let last_writer = c
        .steps()
        .iter()
        .rposition(orquesta_domain::floor::needs_review);
    let last_review = c
        .steps()
        .iter()
        .rposition(|p| p.shape == orquesta_domain::combination::DeclaredShape::Review);
    let reviewed = match (last_writer, last_review) {
        (Some(e), Some(r)) => r > e,
        (None, _) => true,
        _ => false,
    };
    if last_writer.is_some() && !reviewed {
        return no_review_after(root, f, evidence);
    }
    if let Some(i) = last_review
        && let Some(p) = fix_findings(root, f, &c, i, &mut evidence)
    {
        return p;
    }
    with(
        base(
            f,
            Verb::ApproveJob,
            Text::new(
                "all the steps ran and no findings are left unanswered",
                "corrieron todos los pasos y no quedan hallazgos sin responder",
            ),
            evidence,
            approval_recorded(),
        ),
        vec![
            alt(
                Verb::Review,
                Text::new(
                    "adds another review before approving",
                    "suma otra revisión antes de aprobar",
                ),
            ),
            alt(
                Verb::Continue,
                Text::new(
                    "adds a follow-up with new work",
                    "suma un seguimiento con tarea nueva",
                ),
            ),
        ],
    )
}

fn last_run(f: &Row) -> String {
    f.last_run
        .as_ref()
        .map(|u| format!(" ({u})"))
        .unwrap_or_default()
}

/// The logs of the last run: what the agent did and what it wrote to stderr.
fn log(root: &Path, f: &Row) -> Vec<String> {
    let Some(u) = &f.last_run else { return vec![] };
    let project = Project::new(root);
    let paths = project.job(&f.id);
    choose(
        root,
        vec![
            relative(&project, paths.log(u)),
            relative(&project, paths.log_err(u)),
        ],
    )
}

/// The path relative to the root, which is the form in which the evidence is shown and compared.
fn relative(project: &Project, path: impl AsRef<Path>) -> String {
    project.relative(path.as_ref()).display().to_string()
}

/// Only what exists: evidence that is not on disk cannot be looked at.
fn choose(root: &Path, paths: Vec<String>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|r| root.join(r).exists())
        .collect()
}

/// `pause_file` stores `<usuario> <unix>` on the first line and the reason after it.
fn pause_reason(root: &Path, id: &JobId) -> Text {
    let p = job::pause_file(root, id);
    let Some(text) = orquesta_core::file::read_text(p).for_view() else {
        return Text::new("there is a pause request", "hay un pedido de pausa");
    };
    let mut lines = text.lines();
    let by = lines
        .next()
        .unwrap_or_default()
        .split(' ')
        .next()
        .unwrap_or_default();
    let reason = lines.collect::<Vec<_>>().join(" ").trim().to_string();
    if reason.is_empty() {
        Text::new(
            format!("pause requested by {by}"),
            format!("pausa pedida por {by}"),
        )
    } else {
        Text::new(
            format!("pause requested by {by}: {reason}"),
            format!("pausa pedida por {by}: {reason}"),
        )
    }
}

fn approval_recorded() -> Text {
    Text::new(
        "who approved and when is recorded; after that it only has to be closed",
        "queda registrado quién aprobó y cuándo; después solo falta cerrar",
    )
}
