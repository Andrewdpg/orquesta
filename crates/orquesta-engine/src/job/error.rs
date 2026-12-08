//! The errors of this module: what happened, with the data that names it.

use super::operation::Operation;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job")]
pub enum Error {
    #[error(transparent)]
    // A wrapper is not classified: it is the class of what it wraps.
    #[kind(wrap)]
    Research(#[from] super::research::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Cycle(#[from] super::cycle::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Plan(#[from] super::plan::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Grow(#[from] super::growth::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Dag(#[from] super::dag_run::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Approval(#[from] super::approval::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Agent(#[from] super::agent::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Assemble(#[from] super::assemble::error::Error),

    #[error("{source}")]
    #[es("{source}")]
    // On purpose: what the agent proposed is no good; it is the environment's, not the person's.
    #[kind(Environment)]
    Proposal { source: Box<orquesta_domain::Error> },
    #[error("{source}")]
    #[es("{source}")]
    // On purpose: the agent's verdict is no good; it is the environment's, not the person's.
    #[kind(Environment)]
    Judgment { source: Box<orquesta_domain::Error> },
    #[error("{source}")]
    #[es("{source}")]
    // On purpose: the agent's output does not have the requested shape; it is the environment's, not the person's.
    #[kind(Environment)]
    InvalidShape { source: Box<orquesta_domain::Error> },
    /// A panic of an operation's thread, with the text it carried.
    #[error("{message}")]
    #[es("{message}")]
    #[kind(Internal)]
    ParallelPanic { message: String },
    /// Threads of a parallel step died; each reason is the text of its panic, if it carried one.
    #[error("step `{step}` of `{id}`: {}", .died.en())]
    #[es("paso `{step}` de `{id}`: {}", .died.es())]
    #[kind(Internal)]
    ParallelThreadDied {
        step: String,
        id: String,
        died: DiedThreads,
    },
    /// Some runs of a parallel step failed; `message` is what each one said.
    #[error("{message}")]
    #[es("{message}")]
    #[kind(Internal)]
    ParallelFailed { message: String },
    #[error("{reason}")]
    #[es("{reason}")]
    #[kind(Internal)]
    DeliverableCheck { reason: String },
    #[error("invalid job id `{id}`: only letters, digits, `-`, `_` and `.`")]
    #[es("id de tarea inválido `{id}`: solo letras, números, `-`, `_` y `.`")]
    #[kind(Invalid)]
    InvalidId { id: String },
    #[error("step `{step}` is already done: cannot change it")]
    #[es("el paso `{step}` ya está hecho: no se puede cambiar")]
    #[kind(Invalid)]
    StepAlreadyDone { step: String },
    #[error("step `{step}` is already done: cannot delete it")]
    #[es("el paso `{step}` ya está hecho: no se puede borrar")]
    #[kind(Invalid)]
    StepAlreadyDoneDelete { step: String },
    #[error("step `{step}` is already done: cannot move it or change its dependencies")]
    #[es("el paso `{step}` ya está hecho: no se puede mover ni cambiar sus dependencias")]
    #[kind(Invalid)]
    StepAlreadyDoneMove { step: String },
    #[error("`{id}` has no approved combination")]
    #[es("`{id}` no tiene combinación aprobada")]
    #[kind(Conflict)]
    NoApproved { id: String },

    #[error(
        "`{id}` has an open short question ({ids}): decide it with `orquesta decide {id} <Q-n> …` before continuing"
    )]
    #[es(
        "`{id}` tiene una pregunta corta abierta ({ids}): decidila con `orquesta decide {id} <Q-n> …` antes de seguir"
    )]
    #[kind(Invalid)]
    OpenShortQuestion { id: String, ids: String },
    #[error("`{id}` is a preparation proposal: save it or discard it from the Preparation section")]
    #[es(
        "`{id}` es una propuesta de preparación: guárdala o descártala desde la sección Preparación"
    )]
    #[kind(Invalid)]
    IsPreparation { id: String },
    #[error("could not serialize the baselines: {source}")]
    #[es("no se pudieron serializar las bases: {source}")]
    #[kind(Internal)]
    BaselinesNotSerialized {
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },
    #[error("`{id}`: give at least 1 more review")]
    #[es("`{id}`: da al menos 1 revisión más")]
    #[kind(Invalid)]
    NoExtraRounds { id: String },
    #[error("`{id}`: the project declares no baseline check named `{check}`")]
    #[es("`{id}`: el proyecto no declara una base llamada `{check}`")]
    #[kind(Invalid)]
    UnknownBaselineCheck { id: String, check: String },
    #[error("`{step}` cannot be done in `{id}`: it is in stage {stage}")]
    #[es("`{step}` no se puede en `{id}`: está en etapa {stage}")]
    #[kind(Invalid)]
    StageDisallows {
        step: String,
        id: String,
        stage: String,
    },
    #[error("`{id}` has no review to fix")]
    #[es("`{id}` no tiene revisión para corregir")]
    #[kind(Invalid)]
    WithoutReview { id: String },
    #[error("step `{step}`: `{dep}` is repeated in the dependencies")]
    #[es("paso `{step}`: `{dep}` está repetido en las dependencias")]
    #[kind(Invalid)]
    RepeatedDependency { step: String, dep: String },
    #[error("plan with dependencies: {cause}")]
    #[es("plan con dependencias: {cause}")]
    #[kind(wrap)]
    PlanWithDependencies { cause: Box<crate::Error> },
    #[error("job `{id}` already exists in {path}")]
    #[es("la tarea `{id}` ya existe en {path}")]
    #[kind(Conflict)]
    JobAlreadyExists { id: String, path: PathBuf },
    #[error("the retry of the bases of `{id}` could not be launched: {reason}")]
    #[es("el reintento de las bases de `{id}` no se pudo lanzar: {reason}")]
    #[kind(Internal)]
    BaselineRetryNotLaunched { id: String, reason: String },
    #[error("`{value}` is outside the project")]
    #[es("`{value}` está fuera del proyecto")]
    #[kind(Invalid)]
    OutsideProject { value: String },
    #[error("`{value}` is inside the project: the context must come from outside")]
    #[es("`{value}` está adentro del proyecto: el contexto tiene que ser de afuera")]
    #[kind(Invalid)]
    ContextInside { value: String },
    #[error("{origin} must be 1 or more")]
    #[es("{origin} tiene que ser 1 o más")]
    #[kind(Invalid)]
    ParallelCap { origin: String },
    #[error("ORQUESTA_PARALLEL=`{value}` is not a number")]
    #[es("ORQUESTA_PARALLEL=`{value}` no es un número")]
    #[kind(Invalid)]
    ParallelNotNumber { value: String },
    #[error("step `{step}` changed files outside the job's scope: {files}")]
    #[es("el paso `{step}` cambió archivos fuera del alcance del job: {files}")]
    // On purpose: the agent broke a limit the person set; it is the environment's, not the person's.
    #[kind(Environment)]
    ScopeViolated { step: String, files: String },
    #[error("the cost cap must be a positive number in USD, and got {value}")]
    #[es("el tope de costo tiene que ser un número positivo en USD, y llegó {value}")]
    #[kind(Invalid)]
    InvalidMaxCost { value: f64 },
    #[error("could not serialize the lock of `{id}`: {source}")]
    #[es("no se pudo serializar el lock de `{id}`: {source}")]
    #[kind(Internal)]
    LockNotSerialized {
        id: String,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "`{id}` has {} in progress, launched from the {origin} {ago} ago (pid {pid})",
        .step.en()
    )]
    #[es(
        "`{id}` tiene {} en curso, lanzada desde la {origin} hace {ago} (pid {pid})",
        .step.es()
    )]
    #[kind(Busy)]
    JobInProgress {
        id: String,
        step: Operation,
        origin: String,
        ago: String,
        pid: u32,
    },
    #[error("`{id}` has a step in progress")]
    #[es("`{id}` tiene un paso en curso")]
    #[kind(Busy)]
    StepInProgress { id: String },
    #[error(
        "the previous run was interrupted: `{}` was still in progress from the {origin} (pid {pid}) and the process ended without releasing the job{}",
        .step.en(),
        .agent_stopped.note_en()
    )]
    #[es(
        "la corrida anterior quedó interrumpida: `{}` seguía en curso desde la {origin} (pid {pid}) y el proceso terminó sin soltar la tarea{}",
        .step.es(),
        .agent_stopped.note_es()
    )]
    #[kind(Busy)]
    RunInterrupted {
        step: Operation,
        origin: String,
        pid: u32,
        agent_stopped: Stopped,
    },
    #[error("could not serialize the growth of `{id}`: {source}")]
    #[es("no se pudo serializar el crecimiento de `{id}`: {source}")]
    #[kind(Internal)]
    GrowthNotSerialized {
        id: String,
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },
    #[error("{}", .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("{}", orquesta_core::join_messages(errors, locale, "; "))]
    #[kind(Invalid)]
    Floor {
        errors: Vec<orquesta_domain::floor::Error>,
    },
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(wrap = source)]
    PlanUnreadable {
        path: PathBuf,
        #[source]
        source: Box<crate::Error>,
    },
    #[error("the format `{format}` is not declared")]
    #[es("el formato `{format}` no está declarado")]
    #[kind(Invalid)]
    UndeclaredFormat { format: String },
    #[error(
        "could not continue in session `{session}` to fix the shape of `{name}` of `{id}`: {halt}"
    )]
    #[es(
        "no se pudo seguir en la sesión `{session}` para arreglar la forma de `{name}` de `{id}`: {halt}"
    )]
    #[kind(wrap = halt)]
    ShapeRetryNotLaunched {
        session: String,
        name: String,
        id: String,
        halt: Box<crate::job::Halt>,
    },
    #[error(
        "`{name}` of `{id}`: {harness} reported a provider error: {text}. The step did not finish and the run counts toward the cap: `orquesta resume {id}` tries the same step again, or change the provider with `--harness` and `--model`"
    )]
    #[es(
        "`{name}` de `{id}`: {harness} informó un error del proveedor: {text}. El paso no terminó y la corrida cuenta para el tope: `orquesta resume {id}` prueba el mismo paso otra vez, o cambia de proveedor con `--harness` y `--model`"
    )]
    #[kind(Environment)]
    ProviderFailed {
        name: String,
        id: String,
        harness: String,
        text: String,
    },
    #[error("step `{step}`: `proposes_map` has no divergence before it")]
    #[es("paso `{step}`: `proposes_map` no tiene una divergencia antes")]
    #[kind(Invalid)]
    ProposesMapWithoutDivergence { step: String },
    #[error("`{id}` is archived: cannot run or resume it")]
    #[es("`{id}` está archivado: no se puede correr ni reanudar")]
    #[kind(Invalid)]
    JobArchived { id: String },
    #[error(
        "`run` cannot be done in `{id}`: it is in stage {stage}; a combination is run after it is approved"
    )]
    #[es(
        "`run` no se puede en `{id}`: está en etapa {stage}; una combinación se corre después de aprobada"
    )]
    #[kind(Invalid)]
    RunInStage { id: String, stage: String },
    #[error(
        "`{id}` has {count} rejected permissions not seen; review them and approve with --seen:\n  {detail}"
    )]
    #[es(
        "`{id}` tiene {count} permisos rechazados sin ver; revísalos y aprueba con --seen:\n  {detail}"
    )]
    #[kind(Invalid)]
    PermissionsRejected {
        id: String,
        count: usize,
        detail: String,
    },
    #[error(
        "the run `{name}` of `{id}` had {count} rejected permissions; review them and repeat with --seen:\n  {detail}"
    )]
    #[es(
        "la corrida `{name}` de `{id}` tuvo {count} permisos rechazados; revísalos y repite con --seen:\n  {detail}"
    )]
    #[kind(Invalid)]
    RunPermissionsRejected {
        name: String,
        id: String,
        count: usize,
        detail: String,
    },
}

/// The submodules' errors reach the crate's through this one, and halt a run the same way.
macro_rules! to_crate {
    ($($t:ty),* $(,)?) => {
        $(
            impl From<$t> for crate::Error {
                fn from(e: $t) -> Self {
                    crate::Error::from(super::Error::from(e))
                }
            }
            impl From<$t> for super::types::Halt {
                fn from(e: $t) -> Self {
                    super::types::Halt::failure(e)
                }
            }
        )*
    };
}

to_crate!(
    super::research::error::Error,
    super::cycle::error::Error,
    super::plan::error::Error,
    super::growth::error::Error,
    super::dag_run::error::Error,
    super::approval::error::Error,
    super::agent::error::Error,
    super::assemble::error::Error
);

/// An error of this module halts a run as a failure. It lives here and not next to `Halt`: the type
/// below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}

/// The parallel threads that died: the text of each one's panic, if it carried one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiedThreads(pub Vec<Option<String>>);

impl DiedThreads {
    fn reasons(&self, none: &str) -> String {
        let all: Vec<&str> = self
            .0
            .iter()
            .map(|r| r.as_deref().unwrap_or(none))
            .collect();
        all.join("; ")
    }

    pub fn en(&self) -> String {
        format!(
            "{} parallel run thread(s) died ({})",
            self.0.len(),
            self.reasons("no message")
        )
    }

    pub fn es(&self) -> String {
        format!(
            "se cayó el hilo de {} corrida(s) en paralelo ({})",
            self.0.len(),
            self.reasons("sin mensaje")
        )
    }
}

/// Whether the run's agent had to be stopped when the interrupted run was recovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped(pub bool);

impl Stopped {
    pub fn note_en(&self) -> &'static str {
        if self.0 {
            "; its agent was stopped, which was still running"
        } else {
            ""
        }
    }

    pub fn note_es(&self) -> &'static str {
        if self.0 {
            "; se detuvo su agente, que seguía corriendo"
        } else {
            ""
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archived_job_is_invalid() {
        let e = Error::JobArchived {
            id: "t-1".to_string(),
        };
        assert_eq!(e.kind(), crate::Kind::Invalid);
    }
}
