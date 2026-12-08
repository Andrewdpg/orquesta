//! The errors of `job::growth`: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.growth")]
pub enum Error {
    #[error("malformed growth request: {source}")]
    #[es("pedido de crecimiento mal formado: {source}")]
    #[kind(Invalid)]
    MalformedGrowth {
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("the growth request needs `why` and cannot be empty")]
    #[es("el pedido de crecimiento necesita `why` y no puede estar vacío")]
    #[kind(Invalid)]
    GrowthWithoutWhy,
    #[error("the growth request has no steps")]
    #[es("el pedido de crecimiento no tiene pasos")]
    #[kind(Invalid)]
    GrowthWithoutSteps,
    #[error("step {number}: the request must be a map")]
    #[es("paso {number}: el pedido tiene que ser un mapa")]
    #[kind(Invalid)]
    GrowthStepWithoutMap { number: usize },
    #[error("step {number}: missing `name`")]
    #[es("paso {number}: le falta `name`")]
    #[kind(Invalid)]
    GrowthStepWithoutName { number: usize },
    #[error("step `{name}`: `antes_de` must be a list")]
    #[es("paso `{name}`: `antes_de` tiene que ser una lista")]
    #[kind(Invalid)]
    GrowthBeforeNotList { name: String },
    #[error("step `{name}`: `antes_de` names something that is not a step")]
    #[es("paso `{name}`: `antes_de` nombra algo que no es un paso")]
    #[kind(Invalid)]
    GrowthBeforeNotText { name: String },
    #[error("step `{name}`: {detail}")]
    #[es("paso `{name}`: {detail}")]
    #[kind(Invalid)]
    GrowthInvalidStep { name: String, detail: String },
    #[error("could not serialize the history: {source}")]
    #[es("no se pudo serializar el historial: {source}")]
    #[kind(Internal)]
    HistoryNotSerialized {
        #[source]
        source: serde_json::Error,
    },
    #[error("the plan no longer has step `{step}`, which requested growth")]
    #[es("el plan ya no tiene el paso `{step}` que pidió crecer")]
    #[kind(Invalid)]
    GrowthStepWithoutPlan { step: String },
    #[error("step `{step}`: name repeated in the request")]
    #[es("paso `{step}`: nombre repetido en el pedido")]
    #[kind(Invalid)]
    GrowthRepeatedName { step: String },
    #[error("step `{step}`: name repeated in the plan")]
    #[es("paso `{step}`: nombre repetido en el plan")]
    #[kind(Invalid)]
    GrowthRepeatedNamePlan { step: String },
    #[error("step `{step}`: `antes_de` names `{before}`, which is not in the plan")]
    #[es("paso `{step}`: `antes_de` nombra `{before}`, que no está en el plan")]
    #[kind(Invalid)]
    GrowthBeforeMissing { step: String, before: String },
    #[error(
        "`{step}` already started: cannot insert a step before it; fixing it is a step that writes and goes as a proposal"
    )]
    #[es(
        "`{step}` ya arrancó: no se puede meter un paso antes; corregirlo es un paso que escribe y va como propuesta"
    )]
    #[kind(Invalid)]
    GrowthBeforeAlreadyStarted { step: String },
    #[error("step `{step}`: only the author or a step with `session: author` can request `sigo`")]
    #[es("paso `{step}`: solo el autor o un paso con `session: author` puede pedir `sigo`")]
    #[kind(Invalid)]
    GrowthFollowingNotEligible { step: String },
}
