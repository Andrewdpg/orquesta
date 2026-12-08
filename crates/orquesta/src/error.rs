//! The binary's error: the failure that reached `main` and the exit code that corresponds to it.

use orquesta_engine::job::Halt;

pub type R<T> = Result<T, Error>;

/// What each subcommand returns: the exit code, with its output already printed.
pub struct Output {
    pub code: i32,
}

impl Output {
    pub fn ok() -> Self {
        Self { code: 0 }
    }

    pub fn with_code(code: i32) -> Self {
        Self { code }
    }
}

/// What the person asked orquesta to read, named in each language.
#[derive(Debug, Clone, Copy)]
pub enum Readable {
    Task,
    Combination,
    Template,
    Deliverable,
    Plan,
}

impl Readable {
    fn text(self, locale: orquesta_core::Locale) -> &'static str {
        use orquesta_core::Locale::{En, Es};
        match (self, locale) {
            (Readable::Task, En) => "the task",
            (Readable::Task, Es) => "la tarea",
            (Readable::Combination, En) => "the combination",
            (Readable::Combination, Es) => "la combinación",
            (Readable::Template, En) => "the template",
            (Readable::Template, Es) => "la plantilla",
            (Readable::Deliverable, En) => "the deliverable",
            (Readable::Deliverable, Es) => "el entregable",
            (Readable::Plan, En) => "the plan",
            (Readable::Plan, Es) => "el plan",
        }
    }
}

impl std::fmt::Display for Readable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.text(orquesta_core::Locale::En))
    }
}

impl orquesta_core::Message for Readable {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        self.text(locale).to_string()
    }
}

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "cli")]
pub enum Error {
    #[error(transparent)]
    #[kind(wrap)]
    Engine(#[from] Box<orquesta_engine::Error>),
    #[error(transparent)]
    #[kind(wrap)]
    Domain(#[from] orquesta_domain::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Environment(#[from] orquesta_env::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Http(#[from] orquesta_http::error::Error),
    #[error(transparent)]
    #[es(transparent)]
    #[kind(Internal)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    #[es("{0}")]
    #[kind(wrap)]
    Halt(Halt),
    /// Cases that the CLI always reports as a usage error, even if its internal `Halt` had chosen
    /// another code.
    #[error("{0}")]
    #[es("{0}")]
    #[kind(Invalid)]
    Case(Halt),
    #[error("error reading {what} `{path}`: {source}")]
    #[es("error al leer {what} `{path}`: {source}")]
    #[kind(Invalid)]
    Read {
        what: Readable,
        path: String,
        #[source]
        source: orquesta_core::Error,
    },
    /// An operation of the owner process that ended with an error: its text and the code its halt
    /// gives it (the output uses that code, not the class's).
    #[error("{message}")]
    #[es("{message}")]
    #[kind(Internal)]
    Operation { message: String, code: i32 },
    #[error("the server rejected the request: {message}")]
    #[es("el servidor rechazó el pedido: {message}")]
    #[kind(by = Self::server_kind)]
    Server {
        message: String,
        /// The class the server sent: the CLI exits with its code.
        kind: orquesta_core::Kind,
    },
    #[error("cannot reach the server at `{}`: {source}", socket.display())]
    #[es("no puedo hablar con el servidor por `{}`: {source}", socket.display())]
    #[kind(Environment)]
    NoServer {
        socket: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the server did not start; see `{}`", log.display())]
    #[es("el servidor no arrancó; mira `{}`", log.display())]
    #[kind(Environment)]
    ServerNotStarting { log: std::path::PathBuf },
    #[error("no orquesta home: set HOME or ORQUESTA_HOME")]
    #[es("no hay casa de orquesta: define HOME o ORQUESTA_HOME")]
    #[kind(Environment)]
    NoHome,
    #[error("--parallel: {source}")]
    #[es("--parallel: {source}")]
    #[kind(Invalid)]
    Parallel {
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("--port: {source}")]
    #[es("--port: {source}")]
    #[kind(Invalid)]
    Port {
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("--max-cost must be a positive number in USD")]
    #[es("--max-cost tiene que ser un número positivo en USD")]
    #[kind(Invalid)]
    MaxCost,
    #[error("pass the combination as `@file`")]
    #[es("la combinación se pasa como `@archivo`")]
    #[kind(Invalid)]
    PlanFile,
    #[error("--level only goes with --block")]
    #[es("--level solo acompaña a --block")]
    #[kind(Invalid)]
    LevelWithoutBlock,
    #[error(
        "pass an output: --answer <text>, --assumption <text>, --delegate, --research or --block [--level short|partial|free]"
    )]
    #[es(
        "pasa una salida: --answer <texto>, --assumption <texto>, --delegate, --research o --block [--level short|partial|free]"
    )]
    #[kind(Invalid)]
    DecideOutput,
    #[error("cannot find the orquesta binary: {source}")]
    #[es("no encuentro el binario de orquesta: {source}")]
    #[kind(Environment)]
    Binary {
        #[source]
        source: std::io::Error,
    },
    #[error("{target}: {source}")]
    #[es("{target}: {source}")]
    #[kind(Internal)]
    Write {
        target: String,
        #[source]
        source: std::io::Error,
    },
}

macro_rules! from_engine {
    ($($t:ty),* $(,)?) => {
        $(
            impl From<$t> for Error {
                fn from(e: $t) -> Self {
                    Error::Engine(Box::new(orquesta_engine::Error::from(e)))
                }
            }
        )*
    };
}

from_engine!(
    orquesta_engine::baselines::error::Error,
    orquesta_engine::cases::error::Error,
    orquesta_engine::decisions::error::Error,
    orquesta_engine::preparation::error::Error,
    orquesta_engine::job::error::Error,
    orquesta_engine::links::error::Error,
    orquesta_engine::workspace::error::Error,
);

impl From<orquesta_engine::Error> for Error {
    fn from(e: orquesta_engine::Error) -> Self {
        Error::Engine(Box::new(e))
    }
}

impl From<Halt> for Error {
    fn from(halt: Halt) -> Self {
        Error::Halt(halt)
    }
}

impl Error {
    /// The only place that translates an error into an exit code and into the text the person sees. A
    /// halt that stopped the run exits with its code (3 to 8); the rest exit with their class's code.
    pub fn output(&self, locale: orquesta_core::Locale) -> (i32, String) {
        let code = match self {
            Error::Halt(f) if code(f) != 1 => code(f),
            Error::Operation { code, .. } => *code,
            _ => self.kind().exit_code(),
        };
        let message = match self {
            Error::Read { .. } => self.message(locale),
            _ => format!("error: {}", self.message(locale)),
        };
        (code, message)
    }

    fn server_kind(&self) -> orquesta_core::Kind {
        match self {
            Error::Server { kind, .. } => *kind,
            // Only its variant uses it (`#[kind(by = …)]`); any other variant never gets here.
            _ => orquesta_core::Kind::Internal,
        }
    }
}

/// The reason that travels in the JSON of `run`: it says what kind of halt it was, not the text.
/// 3: a gate halted it and the evidence has to be checked; 4: the combination has to be approved again;
/// 5: a person has to approve the output of a step; 6: someone asked for a pause, or the step had no
/// activity or passed the tool cap; 7: the environment is missing; 8: the step was cut short by a
/// question; 1: it is not a stop (the output uses the error class's code).
pub fn code(f: &Halt) -> i32 {
    code_of(f.reason())
}

/// The exit codes that scripts read (the table above), named once.
pub mod exit {
    /// A gate failed and the evidence has to be checked.
    pub const GATE: i32 = 3;
    /// Someone asked for a pause, or the step had no activity or passed the tool cap.
    pub const PAUSED: i32 = 6;
    /// The environment is missing.
    pub const ENVIRONMENT: i32 = 7;
    /// A check of the gate commands (`shape`) did not hold.
    pub const REJECTED: i32 = 1;
}

/// The exit code of a halt class ([`Halt::reason`]), also the one the server returns.
pub fn code_of(reason: &str) -> i32 {
    match reason {
        "gate" => exit::GATE,
        "combination_changed" => 4,
        "wait" => 5,
        "pause" | "no_activity" | "tool_cap" => exit::PAUSED,
        "environment" => exit::ENVIRONMENT,
        "question" => 8,
        _ => 1,
    }
}
