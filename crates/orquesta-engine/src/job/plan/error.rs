//! The errors of `job::plan`: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.plan")]
pub enum Error {
    #[error("`{id}` is a preparation proposal: steps cannot be added to it")]
    #[es("`{id}` es una propuesta de preparación: no se le suman pasos")]
    #[kind(Invalid)]
    AddIsPreparation { id: String },
    #[error("`{id}` does not have a plan yet")]
    #[es("`{id}` todavía no tiene un plan")]
    #[kind(Invalid)]
    NoPlan { id: String },
    #[error("no model changes")]
    #[es("no hay cambios de modelo")]
    #[kind(Invalid)]
    ModelUnchanged,
    #[error("no dependency changes")]
    #[es("no hay cambios de dependencias")]
    #[kind(Invalid)]
    DependenciesUnchanged,
    #[error("the plan of `{id}` cannot be edited: {}", .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es(
        "el plan de `{id}` no se puede editar: {}",
        orquesta_core::join_messages(errors, locale, "; ")
    )]
    #[kind(Invalid)]
    PlanNotEditable {
        id: String,
        errors: Vec<orquesta_domain::floor::Error>,
    },
    #[error(
        "`{id}` is a linear plan: its steps do not declare `depends_on`, so there is no graph to edit"
    )]
    #[es(
        "`{id}` es un plan lineal: sus pasos no declaran `depends_on`, así que no hay un grafo que editar"
    )]
    #[kind(Invalid)]
    LinearPlan { id: String },
    #[error("the plan does not have step `{step}`")]
    #[es("el plan no tiene el paso `{step}`")]
    #[kind(Invalid)]
    StepWithoutPlanSimple { step: String },
    #[error("step `{step}`: cannot depend on itself")]
    #[es("paso `{step}`: no puede depender de sí mismo")]
    #[kind(Invalid)]
    StepDependsOnItself { step: String },
    #[error("step `{step}`: depends on `{dep}`, which does not exist")]
    #[es("paso `{step}`: depende de `{dep}`, que no existe")]
    #[kind(Invalid)]
    DependencyNotFound { step: String, dep: String },
    #[error("step `{step}`: no agent runs")]
    #[es("paso `{step}`: no corre ningún agente")]
    #[kind(Invalid)]
    StepRunsNoAgentSimple { step: String },
    #[error("could not serialize the combination of `{id}`: {source}")]
    #[es("no se pudo serializar la combinación de `{id}`: {source}")]
    #[kind(Internal)]
    CombinationNotSerialized {
        id: String,
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },
}
