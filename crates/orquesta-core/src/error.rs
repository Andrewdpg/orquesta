//! The core error: it always names the path and keeps the source that failed.

use std::path::PathBuf;

/// The result of the core utilities.
pub type R<T> = Result<T, Error>;

/// The class of an error: the edges pick the HTTP status and the CLI exit code from it, never
/// from the text. Every error variant declares it with `#[derive(orquesta_macros::ErrorKind)]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    NotFound,
    Busy,
    Invalid,
    Conflict,
    Environment,
    Internal,
    Forbidden,
    TooLarge,
    Unsupported,
    MethodNotAllowed,
    Unauthenticated,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::NotFound,
        Kind::Busy,
        Kind::Invalid,
        Kind::Conflict,
        Kind::Environment,
        Kind::Internal,
        Kind::Forbidden,
        Kind::TooLarge,
        Kind::Unsupported,
        Kind::MethodNotAllowed,
        Kind::Unauthenticated,
    ];

    /// How serious it is, so an error that groups several takes the worst: what belongs to
    /// orquesta or to the environment weighs more than what the person can fix in the request.
    fn severity(self) -> u8 {
        match self {
            Kind::Invalid
            | Kind::Forbidden
            | Kind::TooLarge
            | Kind::Unsupported
            | Kind::MethodNotAllowed
            | Kind::Unauthenticated => 0,
            Kind::NotFound => 1,
            Kind::Conflict => 2,
            Kind::Busy => 3,
            Kind::Environment => 4,
            Kind::Internal => 5,
        }
    }

    /// The class of an error that groups others: the worst one. With none, `Invalid`.
    pub fn worst(kinds: impl IntoIterator<Item = Kind>) -> Kind {
        kinds
            .into_iter()
            .max_by_key(|k| k.severity())
            .unwrap_or(Kind::Invalid)
    }

    pub fn http_status(self) -> u16 {
        match self {
            Kind::NotFound => 404,
            Kind::Busy | Kind::Conflict => 409,
            Kind::Invalid => 400,
            Kind::MethodNotAllowed => 405,
            Kind::Environment => 503,
            Kind::Internal => 500,
            Kind::Forbidden => 403,
            Kind::TooLarge => 413,
            Kind::Unsupported => 415,
            Kind::Unauthenticated => 401,
        }
    }

    /// The CLI exit code (`sysexits.h`). The halts of a run keep theirs, from 3 to 8.
    pub fn exit_code(self) -> i32 {
        match self {
            Kind::Invalid | Kind::TooLarge | Kind::Unsupported | Kind::MethodNotAllowed => 64,
            Kind::Conflict => 65,
            Kind::NotFound => 66,
            Kind::Environment => 69,
            Kind::Internal => 70,
            Kind::Busy => 75,
            Kind::Forbidden | Kind::Unauthenticated => 77,
        }
    }

    /// The class whose [`Kind::name`] is `name`: the CLI reads it from the server's answer.
    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The name on the wire and in the error table.
    pub fn name(self) -> &'static str {
        match self {
            Kind::NotFound => "not_found",
            Kind::Busy => "busy",
            Kind::Invalid => "invalid",
            Kind::Conflict => "conflict",
            Kind::Environment => "environment",
            Kind::Internal => "internal",
            Kind::Forbidden => "forbidden",
            Kind::TooLarge => "too_large",
            Kind::Unsupported => "unsupported",
            Kind::MethodNotAllowed => "method_not_allowed",
            Kind::Unauthenticated => "unauthenticated",
        }
    }
}

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "core")]
/// Every failure of the core is internal to orquesta. A file being absent is not `NotFound` either:
/// the core does not know whether the path was named by the person or built by orquesta. Whoever
/// knows reads with `FileRead::if_exists` and answers with its own `NotFound` (8r, A9).
pub enum Error {
    /// A disk operation on `path`.
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Internal)]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A YAML that could not be read or serialized, with the path when it is known.
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Internal)]
    Yaml {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    /// A JSON that could not be read, with its path.
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Internal)]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    /// A disk operation with the context the caller builds.
    #[error("{context}: {source}")]
    #[es("{context}: {source}")]
    #[kind(Internal)]
    IoContext {
        context: String,
        #[source]
        source: std::io::Error,
    },
    /// A serialization with the context the caller builds.
    #[error("{context}: {source}")]
    #[es("{context}: {source}")]
    #[kind(Internal)]
    YamlContext {
        context: String,
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },
    /// The raw I/O error, without context or path: used by whoever already builds its own message.
    #[error("{source}")]
    #[es("{source}")]
    #[kind(Internal)]
    SourceIo {
        #[source]
        source: std::io::Error,
    },
}

impl Error {
    /// The I/O error it carries inside, for whoever builds its own message with the path and the
    /// source (for example, the `Failure` of a check). What is not I/O becomes `Other`.
    pub fn in_io(self) -> std::io::Error {
        match self {
            Error::Io { source, .. }
            | Error::IoContext { source, .. }
            | Error::SourceIo { source } => source,
            other => std::io::Error::other(other.to_string()),
        }
    }

    pub fn io_context(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::IoContext {
            context: context.into(),
            source,
        }
    }

    pub fn yaml_context(context: impl Into<String>, source: serde_saphyr::SerializeError) -> Self {
        Self::YamlContext {
            context: context.into(),
            source: Box::new(source),
        }
    }
}
