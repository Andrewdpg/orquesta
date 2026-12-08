//! How each stoppage is told to the person, in their language: the text of each variant with its data.
//! `Display` is the English text; `message(locale)` picks the language.

use super::{
    BaselineFailure, CombinationChanged, Environment, Gate, PauseCause, QuestionCause, RoundsCause,
    Stoppage, Which,
};
use orquesta_core::{Locale, Message};

macro_rules! display_in_english {
    ($($t:ty),* $(,)?) => {
        $(impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str(&self.message(Locale::En))
            }
        })*
    };
}

display_in_english!(
    CombinationChanged,
    PauseCause,
    QuestionCause,
    BaselineFailure,
    Environment,
    Gate,
    Stoppage,
);

fn quoted(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Message for CombinationChanged {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::Changed { id } => locale.pick(
                format!("the combination of `{id}` changed since it was approved; approve it again"),
                format!("la combinación de `{id}` cambió desde que se aprobó; apruébala de nuevo"),
            ),
            Self::Absent { id } => locale.pick(
                format!(
                    "the approved combination of `{id}` is missing; approve it again with `orquesta approve {id}`"
                ),
                format!(
                    "no está la combinación aprobada de `{id}`; vuelve a aprobarla con `orquesta approve {id}`"
                ),
            ),
            Self::Unreadable { id } => locale.pick(
                format!(
                    "the approved combination of `{id}` cannot be read; approve it again with `orquesta approve {id}`"
                ),
                format!(
                    "la combinación aprobada de `{id}` no se puede leer; vuelve a aprobarla con `orquesta approve {id}`"
                ),
            ),
        }
    }
}

impl Message for PauseCause {
    fn message(&self, locale: Locale) -> String {
        let what = |stopped: bool| match (stopped, locale) {
            (true, Locale::En) => "stopped",
            (false, Locale::En) => "pause requested",
            (true, Locale::Es) => "detenida",
            (false, Locale::Es) => "pausa pedida",
        };
        match self {
            Self::Judge { id, step, stopped } => locale.pick(
                format!(
                    "{} in `{id}`: the judge of `{step}` was not launched. Resume with `orquesta resume {id}`",
                    what(*stopped)
                ),
                format!(
                    "{} en `{id}`: no se lanzó el juez de `{step}`. Reanuda con `orquesta resume {id}`",
                    what(*stopped)
                ),
            ),
            Self::FanOut {
                id,
                step,
                done_count,
                total,
                stopped,
            } => match (stopped, locale) {
                (true, Locale::En) => format!(
                    "stopped in `{id}`: `{step}` was cut at {done_count} of {total} elements; what was done is saved. Resume with `orquesta resume {id}`"
                ),
                (true, Locale::Es) => format!(
                    "detenida en `{id}`: se cortó `{step}` con {done_count} de {total} elementos; lo hecho quedó guardado. Reanuda con `orquesta resume {id}`"
                ),
                (false, Locale::En) => format!(
                    "pause requested in `{id}`: {done_count} of {total} `{step}` were done; what was done is saved. Resume with `orquesta resume {id}`"
                ),
                (false, Locale::Es) => format!(
                    "pausa pedida en `{id}`: se hicieron {done_count} de {total} `{step}`; lo hecho quedó guardado. Reanuda con `orquesta resume {id}`"
                ),
            },
            Self::NodesInFlight { id, stopped } => locale.pick(
                format!(
                    "{} in `{id}`: the nodes in flight finished and no new one was dispatched. Resume with `orquesta resume {id}`",
                    what(*stopped)
                ),
                format!(
                    "{} en `{id}`: los nodos en vuelo terminaron y no se despachó ninguno nuevo. Reanuda con `orquesta resume {id}`",
                    what(*stopped)
                ),
            ),
        }
    }
}

impl Message for QuestionCause {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::Cut {
                id,
                step,
                names,
                text,
            } => locale.pick(
                format!("`{id}` was cut at `{step}` by a question: {names} — {text}"),
                format!("`{id}` se cortó en `{step}` por una pregunta: {names} — {text}"),
            ),
            Self::Waiting { ids, retained } => locale.pick(
                format!("waiting for the decision of {ids}: {}", retained.join(", ")),
                format!("esperan la decisión de {ids}: {}", retained.join(", ")),
            ),
        }
    }
}

impl Message for BaselineFailure {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::Measured(failure) => failure.message(locale),
            // The reason that was persisted when they were measured: it keeps the language it was written in.
            Self::Remembered { reason } => reason.get(locale).to_string(),
        }
    }
}

impl Message for Environment {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::Baselines { failure } => failure.message(locale),
        }
    }
}

impl Which {
    fn text(&self, locale: Locale) -> String {
        match (self, locale) {
            (Self::Review, Locale::En) => "the review".into(),
            (Self::Review, Locale::Es) => "la revisión".into(),
            (Self::Fix, Locale::En) => "the fix".into(),
            (Self::Fix, Locale::Es) => "la corrección".into(),
            (Self::FollowUp, Locale::En) => "the follow-up".into(),
            (Self::FollowUp, Locale::Es) => "el seguimiento".into(),
            (Self::Proposal, Locale::En) => "the proposal".into(),
            (Self::Proposal, Locale::Es) => "la propuesta".into(),
            (Self::Author, Locale::En) => "the author".into(),
            (Self::Author, Locale::Es) => "el autor".into(),
            (Self::Step(name), Locale::En) => format!("step `{name}`"),
            (Self::Step(name), Locale::Es) => format!("el paso `{name}`"),
        }
    }
}

fn cost_cap(
    locale: Locale,
    id: &str,
    spent: f64,
    cap: f64,
    step: &Which,
    no_data: usize,
) -> String {
    let head = locale.pick(
        format!(
            "`{id}` reached its cost cap: US${spent:.2} of US${cap:.2}; {} was not launched",
            step.text(locale)
        ),
        format!(
            "`{id}` llegó a su tope de costo: US${spent:.2} de US${cap:.2}; no se lanzó {}",
            step.text(locale)
        ),
    );
    let data = match (no_data, locale) {
        (0, _) => String::new(),
        (1, Locale::En) => " (1 run without cost data counts as zero)".into(),
        (1, Locale::Es) => " (1 corrida sin dato de costo cuenta como cero)".into(),
        (n, Locale::En) => format!(" ({n} runs without cost data count as zero)"),
        (n, Locale::Es) => format!(" ({n} corridas sin dato de costo cuentan como cero)"),
    };
    // The cap is the job's total across launches, not per launch: say so and suggest a value.
    let tail = locale.pick(
        format!(
            ". The cap counts everything the job has spent: raise it with --max-cost above US${spent:.2}"
        ),
        format!(
            ". El tope cuenta todo lo gastado por el job: súbelo con --max-cost por encima de US${spent:.2}"
        ),
    );
    format!("{head}{data}{tail}")
}

fn mutation_unchanged(locale: Locale, name: &str, deleted_files: &[String]) -> String {
    let list = deleted_files.join(", ");
    match (deleted_files.is_empty(), locale) {
        (true, Locale::En) => {
            format!("step `{name}` did not change any file: there is nothing to mutate")
        }
        (true, Locale::Es) => {
            format!("el paso `{name}` no cambió ningún archivo: no hay qué mutar")
        }
        (false, Locale::En) => {
            format!("step `{name}` only deleted files ({list}): there is nothing to mutate")
        }
        (false, Locale::Es) => {
            format!("el paso `{name}` solo borró archivos ({list}): no hay qué mutar")
        }
    }
}

/// A step's file of questions or its output has not the requested shape.
fn bad_shape(
    locale: Locale,
    name: &str,
    id: &str,
    error: &crate::Error,
    session: bool,
    what: Shape,
) -> String {
    let error = error.message(locale);
    match (what, session) {
        (Shape::Questions, true) => locale.pick(
            format!("`{name}` of `{id}`: the questions file does not have the requested shape ({error}) and the step did not report its session to fix it"),
            format!("`{name}` de `{id}`: el archivo de preguntas no cumple la forma ({error}) y el paso no informó su sesión para arreglarlo"),
        ),
        (Shape::Questions, false) => locale.pick(
            format!("`{name}` of `{id}`: the questions file still lacks the requested shape: {error}"),
            format!("`{name}` de `{id}`: el archivo de preguntas sigue sin la forma pedida: {error}"),
        ),
        (Shape::Output, true) => locale.pick(
            format!("`{name}` of `{id}` does not have the requested shape ({error}) and did not report its session to fix it"),
            format!("`{name}` de `{id}` no cumple la forma ({error}) y no informó su sesión para arreglarlo"),
        ),
        (Shape::Output, false) => locale.pick(
            format!("`{name}` of `{id}` still lacks the requested shape: {error}"),
            format!("`{name}` de `{id}` sigue sin la forma pedida: {error}"),
        ),
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Questions,
    Output,
}

/// The handoff note a step did not leave; `session` is whether it reported the session to ask for it.
fn note(locale: Locale, name: &str, id: &str, path: &str, session: bool) -> String {
    match (session, locale) {
        (true, Locale::En) => format!(
            "`{name}` of `{id}` did not leave its handoff note at `{path}` and did not report its session to ask for it"
        ),
        (true, Locale::Es) => format!(
            "`{name}` de `{id}` no dejó su nota de traspaso en `{path}` y no informó su sesión para pedírsela"
        ),
        (false, Locale::En) => {
            format!("`{name}` of `{id}` did not leave its handoff note at `{path}`")
        }
        (false, Locale::Es) => {
            format!("`{name}` de `{id}` no dejó su nota de traspaso en `{path}`")
        }
    }
}

fn permissions_rejected(
    locale: Locale,
    name: &str,
    id: &str,
    count: usize,
    detail: &[String],
) -> String {
    let list = detail.join("\n  ");
    locale.pick(
        format!("node `{name}` of `{id}` had {count} rejected permissions; review them and run again:\n  {list}"),
        format!("el nodo `{name}` de `{id}` tuvo {count} permisos rechazados; revísalos y vuelve a correr:\n  {list}"),
    )
}

fn divergence_variants(
    locale: Locale,
    step: &str,
    id: &str,
    variants: &[String],
    path: &std::path::Path,
) -> String {
    let (variants, path) = (variants.join(", "), path.display());
    locale.pick(
        format!("step `{step}` of `{id}`: the judge sees variants of the same idea in {variants} (see {path}). Run it again with other approaches or, if you accept them, remove the step from the combination"),
        format!("paso `{step}` de `{id}`: el juez ve variantes de la misma idea en {variants} (ver {path}). Córrelo de nuevo con otros enfoques o, si las aceptas, saca el paso de la combinación"),
    )
}

fn approved_map_bad(
    locale: Locale,
    path: &std::path::Path,
    error: &orquesta_domain::Error,
) -> String {
    let (path, error) = (path.display(), error.message(locale));
    locale.pick(
        format!("the approved map at {path} does not pass: {error}. Fix it there and run again"),
        format!("el mapa aprobado en {path} no cumple: {error}. Corrígelo ahí y vuelve a correr"),
    )
}

fn old_research(locale: Locale, name: &str, id: &str, errors: &[String]) -> String {
    let list = errors.join("\n  - ");
    locale.pick(
        format!("step `{name}` of `{id}`: what was researched before no longer passes the check:\n  - {list}"),
        format!("paso `{name}` de `{id}`: lo investigado antes ya no pasa la comprobación:\n  - {list}"),
    )
}

fn research_without_area(
    locale: Locale,
    name: &str,
    id: &str,
    areas: &[String],
    root: &str,
) -> String {
    let areas = quoted(areas);
    locale.pick(
        format!("step `{name}` of `{id}`: the approved map asks for the area {areas} and it has no folder in `{root}`"),
        format!("paso `{name}` de `{id}`: el mapa aprobado pide el área {areas} y no tiene su carpeta en `{root}`"),
    )
}

fn deliverable_not_met(locale: Locale, path: &std::path::Path, errors: &[String]) -> String {
    let (path, list) = (path.display(), errors.join("\n  - "));
    locale.pick(
        format!("the deliverable `{path}` does not meet the approved structure:\n  - {list}"),
        format!("el entregable `{path}` no cumple la estructura aprobada:\n  - {list}"),
    )
}

impl Message for Gate {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::QuestionsWithoutSession { name, id, error } => {
                bad_shape(locale, name, id, error, true, Shape::Questions)
            }
            Self::QuestionsStillBad { name, id, error } => {
                bad_shape(locale, name, id, error, false, Shape::Questions)
            }
            Self::ProducesMissing { step, id, path } => locale.pick(
                format!("step `{step}` of `{id}` did not leave `{path}`, which it declares in `produces`"),
                format!("el paso `{step}` de `{id}` no dejó `{path}`, que declara en `produces`"),
            ),
            Self::Baselines { failure } => failure.message(locale),
            Self::PermissionsRejected { name, id, count, detail } => {
                permissions_rejected(locale, name, id, *count, detail)
            }
            Self::DivergenceVariants { step, id, variants, path } => {
                divergence_variants(locale, step, id, variants, path)
            }
            Self::Parallel { halts } => halts
                .iter()
                .map(|halt| halt.message(locale))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::ApprovedMapBad { path, error } => approved_map_bad(locale, path, error),
            Self::OldResearch { name, id, errors } => old_research(locale, name, id, errors),
            Self::ResearchWithoutArea { name, id, areas, root } => {
                research_without_area(locale, name, id, areas, root)
            }
            Self::OpenQuestions { id, open, limit, step } => {
                open_questions(locale, id, *open, *limit, step)
            }
            Self::NeedsInvalid { id, step, problems } => locale.pick(
                format!("step `{step}` of `{id}` left a `needs.yaml` that is not valid: {}. Run the step again", problems.join("; ")),
                format!("el paso `{step}` de `{id}` dejó un `needs.yaml` que no es válido: {}. Corre el paso otra vez", problems.join("; ")),
            ),
            Self::NeedsEnvironment { id, step, proposal, names } => {
                let names = names.join(", ");
                locale.pick(
                    format!("step `{step}` of `{id}` asks for something the environment lacks ({names}). Review and save the preparation proposal `{proposal}` (nothing was changed), then run the step again"),
                    format!("el paso `{step}` de `{id}` pide algo que le falta al entorno ({names}). Revisa y guarda la propuesta de preparación `{proposal}` (no se cambió nada), y luego corre el paso otra vez"),
                )
            }
            Self::Rounds { id, done, allowed, cause } => rounds(locale, id, *done, *allowed, cause),
            Self::Unchanged { id, steps } => unchanged(locale, id, steps),
            Self::FindingsOfOrigin { id, origin, files } => {
                findings_of_origin(locale, id, origin, files)
            }
            Self::CostCap { id, spent, cap, step, no_data } => {
                cost_cap(locale, id, *spent, *cap, step, *no_data)
            }
            Self::NoteWithoutSession { name, id, path } => note(locale, name, id, path, true),
            Self::NoteMissing { name, id, path } => note(locale, name, id, path, false),
            Self::MutationUnchanged { name, deleted_files } => {
                mutation_unchanged(locale, name, deleted_files)
            }
            Self::DeliverableNotMet { path, errors } => deliverable_not_met(locale, path, errors),
            Self::ShapeWithoutSession { name, id, error } => {
                bad_shape(locale, name, id, error, true, Shape::Output)
            }
            Self::ShapeStillBad { name, id, error } => {
                bad_shape(locale, name, id, error, false, Shape::Output)
            }
        }
    }
}

impl Message for Stoppage {
    fn message(&self, locale: Locale) -> String {
        match self {
            Self::Check(failure) => failure.message(locale),
            Self::Gate(gate) => gate.message(locale),
            Self::Environment(environment) => environment.message(locale),
            Self::CombinationChanged(cause) => cause.message(locale),
            Self::Pause(cause) => cause.message(locale),
            Self::Question(cause) => cause.message(locale),
            Self::NoActivity { id, step, minutes } => locale.pick(
                format!(
                    "step `{step}` of `{id}` was {minutes} min without activity; its container was stopped. Resume with `orquesta resume {id}` or `orquesta continue {id}`"
                ),
                format!(
                    "el paso `{step}` de `{id}` estuvo {minutes} min sin actividad; se detuvo su contenedor. Reanuda con `orquesta resume {id}` o `orquesta continue {id}`"
                ),
            ),
            Self::ToolCap { id, step, cap } => locale.pick(
                format!(
                    "step `{step}` of `{id}` went over the cap of {cap} tools; its container was stopped. See what it was doing and resume with `orquesta resume {id}`, or raise the cap with `ORQUESTA_MAX_TOOLS` or `max_tools` in the config"
                ),
                format!(
                    "el paso `{step}` de `{id}` pasó el tope de {cap} herramientas; se detuvo su contenedor. Mira qué estaba haciendo y reanuda con `orquesta resume {id}`, o sube el tope con `ORQUESTA_MAX_TOOLS` o `max_tools` en la config"
                ),
            ),
            Self::CostCap(error) => error.message(locale),
            Self::Wait {
                id,
                step,
                approves,
                output,
            } => locale.pick(
                format!(
                    "the DAG `{id}` reached the gate `{step}`, which approves the output of `{approves}`: it is at {}; edit it if you want and approve it with `orquesta approve {id}`; then run again",
                    output.display()
                ),
                format!(
                    "el DAG `{id}` llegó a la compuerta `{step}`, que aprueba la salida de `{approves}`: está en {}; edítala si quieres y apruébala con `orquesta approve {id}`; después vuelve a correr",
                    output.display()
                ),
            ),
        }
    }
}

fn findings_of_origin(locale: Locale, id: &str, origin: &str, files: &[String]) -> String {
    let files = files.join(", ");
    locale.pick(
        format!("every open finding of `{id}` is about files that `{origin}` wrote ({files}) and this job cannot change them, so a fix would repeat: reopen `{origin}` with `orquesta reopen {origin}` (or the «Reopen the origin» button), correct it there and run `orquesta catch-up {id}`; or run a new review"),
        format!("todos los hallazgos abiertos de `{id}` son sobre archivos que escribió `{origin}` ({files}) y esta tarea no los puede cambiar, así que un fix se repetiría: reabre `{origin}` con `orquesta reopen {origin}` (o el botón «Reabrir el origen»), corrígelo allí y corre `orquesta catch-up {id}`; o corre una revisión nueva"),
    )
}

fn unchanged(locale: Locale, id: &str, steps: &[String]) -> String {
    let steps = steps.join(", ");
    locale.pick(
        format!("the last two author steps of `{id}` ({steps}) changed no file: another review would repeat the same findings. If the agent says the environment lacks a tool, run `orquesta prepare propose {id}`; or grant one more review with `orquesta rounds {id} --more 1`"),
        format!("los dos últimos pasos de autor de `{id}` ({steps}) no cambiaron ningún archivo: otra revisión repetiría los mismos hallazgos. Si el agente dice que al entorno le falta una herramienta, corre `orquesta prepare propose {id}`; o concede una revisión más con `orquesta rounds {id} --more 1`"),
    )
}

fn rounds(locale: Locale, id: &str, done: u32, allowed: u32, cause: &RoundsCause) -> String {
    let head = locale.pick(
        format!("`{id}` finished {done} of the {allowed} reviews it is allowed; a person decides what comes next"),
        format!("`{id}` terminó {done} de las {allowed} revisiones que se le permiten; una persona decide qué sigue"),
    );
    let blocked = match cause {
        RoundsCause::Blocked { origin, files } => {
            let files = files.join(", ");
            locale.pick(
                format!(". The open findings are about files that `{origin}` wrote ({files}) and this job cannot change them: reopen it with `orquesta reopen {origin}`, fix it there and then run `orquesta catch-up {id}`"),
                format!(". Los hallazgos abiertos son sobre archivos que escribió `{origin}` ({files}) y esta tarea no los puede cambiar: reábrela con `orquesta reopen {origin}`, corrígela allí y luego `orquesta catch-up {id}`"),
            )
        }
        RoundsCause::Plain => String::new(),
    };
    let tail = locale.pick(
        format!(". Or give it more reviews with `orquesta rounds {id} --more N`"),
        format!(". O dale más revisiones con `orquesta rounds {id} --more N`"),
    );
    format!("{head}{blocked}{tail}")
}

fn open_questions(locale: Locale, id: &str, open: usize, limit: usize, step: &Which) -> String {
    let step = step.text(locale);
    locale.pick(
        format!("`{id}` has {open} open questions (the limit is {limit}) and {step} could raise more: decide, delegate or research some with `orquesta decisions {id}` and run it again"),
        format!("`{id}` tiene {open} preguntas abiertas (el límite es {limit}) y {step} podría levantar más: decide, delega o investiga algunas con `orquesta decisions {id}` y córrelo otra vez"),
    )
}
