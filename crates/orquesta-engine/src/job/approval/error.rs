//! The errors of `job::approval`: what happened, with the data that names it.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.approval")]
pub enum Error {
    #[error("`{}`: {}", .path.display(), .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("`{}`: {}", .path.display(), orquesta_core::join_messages(errors, locale, "; "))]
    #[kind(Invalid)]
    FloorPath {
        path: PathBuf,
        errors: Vec<orquesta_domain::floor::Error>,
    },
    #[error("`{id}`: step `{step}` to approve is missing")]
    #[es("`{id}`: no está el paso `{step}` que se aprueba")]
    #[kind(Invalid)]
    NoApprovableStep { id: String, step: String },
    #[error("`{id}` is waiting but no approval gate is waiting")]
    #[es("`{id}` está en espera pero no hay una compuerta de aprobación esperando")]
    #[kind(Invalid)]
    NoWaitingGate { id: String },
    #[error(
        "`{id}` has no research map that can be edited now: it has to wait for approval, or be approved with the job ready, paused or halted"
    )]
    #[es(
        "`{id}` no tiene un mapa de investigación que se pueda editar ahora: tiene que esperar aprobación, o estar aprobado con la tarea lista, pausada o detenida"
    )]
    #[kind(Invalid)]
    NoEditableMap { id: String },
    #[error(
        "`{id}`: the research map changed since you opened it (another edit, or the agent); reload it and apply your change again"
    )]
    #[es(
        "`{id}`: el mapa de investigación cambió desde que lo abriste (otra edición, o el agente); recárgalo y aplica tu cambio de nuevo"
    )]
    #[kind(Invalid)]
    MapChanged { id: String },

    #[error(
        "`{id}`: the areas {areas} were already researched: they cannot be removed or given another agent (change their questions to research them again)"
    )]
    #[es(
        "`{id}`: las áreas {areas} ya se investigaron: no se pueden quitar ni darles otro agente (cambia sus preguntas para investigarlas de nuevo)"
    )]
    #[kind(Invalid)]
    ResearchedAreaChanged { id: String, areas: String },

    #[error(
        "`rechazar` cannot be used on `{id}`: only a proposed combination or a waiting output can be rejected"
    )]
    #[es(
        "`rechazar` no se puede en `{id}`: solo se rechaza una combinación propuesta o una salida en espera"
    )]
    #[kind(Invalid)]
    RejectInStage { id: String },
}
