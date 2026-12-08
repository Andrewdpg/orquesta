//! The errors of this module: what happened, with the data that names it.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.decisions")]
pub enum Error {
    #[error("job `{id}`: {source}")]
    #[es("tarea `{id}`: {source}")]
    #[kind(wrap = source)]
    DecisionsIo {
        id: String,
        #[source]
        source: Box<crate::Error>,
    },

    #[error("job `{id}`, `{path}`: {source}")]
    #[es("tarea `{id}`, `{path}`: {source}")]
    #[kind(Internal)]
    DecisionsNotSerialized {
        id: String,
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },

    #[error("job `{id}`, step `{step}`: does not inherit any question `{question}`")]
    #[es("tarea `{id}`, paso `{step}`: no hereda ninguna pregunta `{question}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    UnknownInheritance {
        id: String,
        step: String,
        question: String,
    },

    #[error("job `{id}`: `{question}` is not a question from any source")]
    #[es("tarea `{id}`: `{question}` no es una pregunta de ningún origen")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    ForeignInheritance { id: String, question: String },

    #[error("job `{id}`: `{hid}` belongs to `{owner}`; investigate it from `{owner}`")]
    #[es("tarea `{id}`: `{hid}` es de `{owner}`; investígala desde `{owner}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    InheritanceNotResearched {
        id: String,
        hid: String,
        owner: String,
    },

    #[error("job `{id}`, question `{question}`: the answer or assumption cannot be empty")]
    #[es("tarea `{id}`, pregunta `{question}`: la respuesta o el supuesto no puede estar vacío")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    EmptyDecision { id: String, question: String },

    #[error("job `{id}`, step `{step}`: invalid question id `{value}`: must be `Q-n`")]
    #[es("tarea `{id}`, paso `{step}`: id de pregunta inválido `{value}`: va `Q-n`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionIdInvalid {
        id: String,
        step: String,
        value: String,
    },

    #[error("job `{id}`, step `{step}`: repeated question id `{value}`")]
    #[es("tarea `{id}`, paso `{step}`: id de pregunta repetido `{value}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionIdRepeated {
        id: String,
        step: String,
        value: String,
    },

    #[error("job `{id}`, step `{step}`: id `{nid}` is already registered with another question")]
    #[es("tarea `{id}`, paso `{step}`: el id `{nid}` ya está registrado con otra pregunta")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionIdTaken {
        id: String,
        step: String,
        nid: String,
    },

    #[error("job `{id}`: `{value}` is not a question id `Q-n`")]
    #[es("tarea `{id}`: `{value}` no es un id de pregunta `Q-n`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionNotId { id: String, value: String },

    #[error("job `{id}`: question `Q-{number}` does not exist in `{path}`")]
    #[es("tarea `{id}`: no existe la pregunta `Q-{number}` en `{path}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionNotFound {
        id: String,
        number: u32,
        path: PathBuf,
    },

    #[error("job `{id}`: question `{pid}` does not exist")]
    #[es("tarea `{id}`: no existe la pregunta `{pid}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionNotFoundSimple { id: String, pid: String },

    #[error("job `{id}`: question `{pid}` does not exist in the decision log")]
    #[es("tarea `{id}`: no existe la pregunta `{pid}` en el registro de decisiones")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionNotFoundRegistry { id: String, pid: String },

    #[error("job `{id}`, step `{step}`: question `{pid}` does not exist")]
    #[es("tarea `{id}`, paso `{step}`: no existe la pregunta `{pid}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    QuestionNotFoundInStep {
        id: String,
        step: String,
        pid: String,
    },

    #[error("job `{id}`, step `{step}`: did not write `{path}`")]
    #[es("tarea `{id}`, paso `{step}`: no escribió `{path}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    AgentDecisionMissing {
        id: String,
        step: String,
        path: PathBuf,
    },

    #[error("job `{id}`, step `{step}`: {source}")]
    #[es("tarea `{id}`, paso `{step}`: {source}")]
    #[kind(wrap = source)]
    AgentDecisionsIo {
        id: String,
        step: String,
        #[source]
        source: Box<crate::Error>,
    },

    #[error("job `{id}`, step `{step}`, `{path}` malformed: {source}")]
    #[es("tarea `{id}`, paso `{step}`, `{path}` mal formado: {source}")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    AgentDecisionMalformed {
        id: String,
        step: String,
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },

    #[error("job `{id}`, step `{step}`, `{path}`: id `{value}` is not `Q-n`")]
    #[es("tarea `{id}`, paso `{step}`, `{path}`: el id `{value}` no es `Q-n`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    AgentDecisionInvalidId {
        id: String,
        step: String,
        path: PathBuf,
        value: String,
    },

    #[error("job `{id}`, step `{step}`, `{path}`: the decision for `{pid}` is empty")]
    #[es("tarea `{id}`, paso `{step}`, `{path}`: la decisión de `{pid}` está vacía")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    AgentDecisionEmpty {
        id: String,
        step: String,
        path: PathBuf,
        pid: String,
    },

    #[error("job `{id}`, step `{step}`: question `{pid}` is not waiting for a delegated decision")]
    #[es(
        "tarea `{id}`, paso `{step}`: la pregunta `{pid}` no está esperando una decisión delegada"
    )]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    ForeignDelegated {
        id: String,
        step: String,
        pid: String,
    },

    #[error("job `{id}`, step `{step}`: question `{pid}` is repeated")]
    #[es("tarea `{id}`, paso `{step}`: la pregunta `{pid}` está repetida")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    RepeatedDelegated {
        id: String,
        step: String,
        pid: String,
    },

    #[error("job `{id}`, step `{step}`: missing answer for delegated decision {lack}")]
    #[es("tarea `{id}`, paso `{step}`: faltó responder la decisión delegada {lack}")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    DelegatedMissing {
        id: String,
        step: String,
        lack: String,
    },

    #[error(
        "job `{id}`, step `research`: question `{pid}` is {mark}; change the output with `orquesta decide {id} {pid} --research`"
    )]
    #[es(
        "tarea `{id}`, paso `research`: la pregunta `{pid}` está {mark}; cambia la salida con `orquesta decide {id} {pid} --research`"
    )]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    ResearchMismatch {
        id: String,
        pid: String,
        mark: String,
    },

    #[error("job `{id}`, step `research`: `{path}` did not answer question `{pid}`")]
    #[es("tarea `{id}`, paso `research`: `{path}` no respondió la pregunta `{pid}`")]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    ResearchWithoutAnswer {
        id: String,
        path: PathBuf,
        pid: String,
    },

    #[error(
        "job `{id}`, step `research`, `{path}`: the investigation of `{pid}` has no evidence in `why`"
    )]
    #[es(
        "tarea `{id}`, paso `research`, `{path}`: la investigación de `{pid}` no trae evidencia en `why`"
    )]
    // A wrapper is not classified: it takes the class of what it wraps.
    #[kind(Invalid)]
    ResearchWithoutEvidence {
        id: String,
        path: PathBuf,
        pid: String,
    },
}

/// An error of this module halts a run as a failure. It lives here and not next to `Halt`: the type
/// below does not know the modules above (review 11, F6).
impl From<Error> for crate::job::Halt {
    fn from(e: Error) -> Self {
        crate::job::Halt::failure(e)
    }
}
