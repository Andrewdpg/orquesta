//! The errors of the simple question: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.ask")]
pub enum Error {
    #[error("write a question first")]
    #[es("escribe primero una pregunta")]
    #[kind(Invalid)]
    Empty,

    #[error(
        "no model to answer with: choose one, or set the model of the `explore` role in `.orquesta/policy.yaml`"
    )]
    #[es(
        "no hay modelo con el que responder: elige uno, o define el modelo del rol `explore` en `.orquesta/policy.yaml`"
    )]
    #[kind(Invalid)]
    NoModel,

    #[error(
        "`{model}` needs confirmation under this project's policy, and a simple question has none: choose another model"
    )]
    #[es(
        "`{model}` pide confirmación según la política de este proyecto, y una pregunta simple no tiene: elige otro modelo"
    )]
    #[kind(Invalid)]
    NeedsConfirmation { model: String },

    #[error("could not launch {harness}: {source}")]
    #[es("no se pudo lanzar {harness}: {source}")]
    #[kind(Internal)]
    NotLaunched {
        harness: String,
        #[source]
        source: std::io::Error,
    },

    #[error("could not wait for {harness}: {source}")]
    #[es("no se pudo esperar a {harness}: {source}")]
    #[kind(Internal)]
    NotWaited {
        harness: String,
        #[source]
        source: std::io::Error,
    },

    #[error("the agent did not answer in {minutes} min and was stopped")]
    #[es("el agente no respondió en {minutes} min y se detuvo")]
    #[kind(Internal)]
    TimedOut { minutes: u64 },

    #[error("{harness} failed: {reason}")]
    #[es("{harness} falló: {reason}")]
    #[kind(Internal)]
    Failed { harness: String, reason: String },

    #[error("the agent finished without an answer")]
    #[es("el agente terminó sin dar una respuesta")]
    #[kind(Internal)]
    Unanswered,
}
