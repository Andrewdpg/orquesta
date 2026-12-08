//! The errors of `job::agent`: what happened, with the data that names it.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.agent")]
pub enum Error {
    #[error("could not launch {harness}: {source}")]
    #[es("no se pudo lanzar {harness}: {source}")]
    #[kind(Internal)]
    NotLaunched {
        harness: String,
        #[source]
        source: std::io::Error,
    },
    #[error("could not wait for {harness}: {source}")]
    #[es("no se pudo esperar {harness}: {source}")]
    #[kind(Internal)]
    NotExpected {
        harness: String,
        #[source]
        source: std::io::Error,
    },
    #[error("could not pass the prompt to {harness}: {source}")]
    #[es("no se pudo pasarle el prompt a {harness}: {source}")]
    #[kind(Internal)]
    RejectsPrompt {
        harness: String,
        #[source]
        source: std::io::Error,
    },
    #[error("`{name}` of `{id}` neither finished nor was cut off")]
    #[es("`{name}` de `{id}` no terminó ni se cortó")]
    #[kind(Internal)]
    NotFinished { name: String, id: String },
    #[error(
        "`{name}` of `{id}`: {harness} exited with {state}: {reason}. The step did not finish and the run counts toward the cap: `orquesta resume {id}` tries the same step again, or change the provider with `--harness` and `--model`"
    )]
    #[es(
        "`{name}` de `{id}`: {harness} salió con {state}: {reason}. El paso no terminó y la corrida cuenta para el tope: `orquesta resume {id}` prueba el mismo paso otra vez, o cambia de proveedor con `--harness` y `--model`"
    )]
    #[kind(Internal)]
    Failure {
        name: String,
        id: String,
        harness: String,
        state: String,
        reason: String,
    },
}
