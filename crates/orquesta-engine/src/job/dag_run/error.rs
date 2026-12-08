//! The errors of `job::dag_run`: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.dag_run")]
pub enum Error {
    #[error("the combination changed while the step was running; the request does not apply")]
    #[es("la combinación cambió mientras corría el paso; el pedido no se aplica")]
    #[kind(Invalid)]
    GrowthCombinationChanged,
    #[error("the DAG plan of `{id}` is not valid: {errors}")]
    #[es("el plan DAG de `{id}` no es válido: {errors}")]
    #[kind(Invalid)]
    DagInvalid { id: String, errors: String },
    #[error("the DAG `{id}` has no ready nodes left and still has pending: {pending}")]
    #[es("el DAG `{id}` se quedó sin nodos listos y con pendientes: {pending}")]
    #[kind(Invalid)]
    DagNoneReady { id: String, pending: String },
    #[error("the DAG `{id}` lost the threads of its nodes")]
    #[es("el DAG `{id}` perdió los hilos de sus nodos")]
    #[kind(Internal)]
    DagWithoutThreads { id: String },
    #[error(
        "the DAG state of `{id}` has step `{name}` pending on bases, which is no longer in the plan"
    )]
    #[es(
        "el estado del DAG de `{id}` tiene pendiente de bases el paso `{name}`, que ya no está en el plan"
    )]
    #[kind(Invalid)]
    DagBaselineWithoutStep { id: String, name: String },
    #[error("the DAG `{id}` finished without completing all its nodes")]
    #[es("el DAG `{id}` terminó sin completar todos sus nodos")]
    #[kind(Invalid)]
    DagIncomplete { id: String },
    #[error("step `{name}` of `{id}`: the thread of a node crashed")]
    #[es("paso `{name}` de `{id}`: se cayó el hilo de un nodo")]
    #[kind(Invalid)]
    NodeWithoutThread { name: String, id: String },
    #[error(
        "the instrument step `{name}` of `{id}` changed its declaration after running and the implementation already exists: cannot check again that it fails first. Start over without the implementation"
    )]
    #[es(
        "el paso de instrumento `{name}` de `{id}` cambió de declaración después de haber corrido y la implementación ya existe: no se puede volver a comprobar que falla antes. Volvé a empezar sin implementación"
    )]
    #[kind(Invalid)]
    InstrumentDeclarationChanged { name: String, id: String },
    #[error(
        "the instrument step `{name}` of `{id}` changed its name after running and the implementation already exists: cannot check again that it fails first"
    )]
    #[es(
        "el paso de instrumento `{name}` de `{id}` cambió de nombre después de haber corrido y la implementación ya existe: no se puede volver a comprobar que falla antes"
    )]
    #[kind(Invalid)]
    InstrumentNameChanged { name: String, id: String },
}
