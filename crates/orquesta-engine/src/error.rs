//! The engine's error: which operation failed, with the data that names it.

/// The result of the engine's operations.
pub type R<T> = Result<T, Error>;

pub use orquesta_core::Kind;

/// Why one aggregator with a `wrap` variant per module: it is the single place that maps every module's
/// error to a `Kind` (HTTP status, exit code) and a message in both locales, and `ErrorKind` checks that
/// every variant has them. A new module adds one line here by design; the `From` impls let `?` cross
/// modules without a mapping at each call site.
#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine")]
pub enum Error {
    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Domain(#[from] orquesta_domain::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Environment(#[from] orquesta_env::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Check(Box<orquesta_env::check::Failure>),
    #[error(transparent)]
    #[kind(wrap)]
    Store(#[from] crate::store::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Ask(#[from] crate::ask::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Baselines(#[from] crate::baselines::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Cases(#[from] crate::cases::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Decisions(#[from] crate::decisions::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Preparation(#[from] crate::preparation::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Job(Box<crate::job::error::Error>),
    #[error(transparent)]
    #[kind(wrap)]
    Links(#[from] crate::links::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Workspace(#[from] crate::workspace::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Chains(#[from] crate::chains::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Intents(#[from] crate::intents::error::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Templates(#[from] crate::templates::error::Error),

    /// What is wrong in a growth request, all together: they come from different layers.
    #[error("{}", .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("{}", orquesta_core::join_messages(errors, locale, "; "))]
    #[kind(by = Self::worst_kind)]
    GrowthErrors { errors: Vec<Error> },

    #[error("{context}: {source}")]
    #[es("{context}: {source}")]
    #[kind(wrap = source)]
    Context {
        context: String,
        #[source]
        source: Box<Error>,
    },

    #[error("{source}")]
    #[es("{source}")]
    #[kind(Invalid)]
    JsonSource {
        #[source]
        source: serde_json::Error,
    },

    #[error("could not serialize: {source}")]
    #[es("no se pudo serializar: {source}")]
    #[kind(Internal)]
    Serialization {
        #[source]
        source: serde_json::Error,
    },
}

// The two largest variants go in a box: so `R<T>` does not carry 128 bytes per result.
impl From<orquesta_env::check::Failure> for Error {
    fn from(e: orquesta_env::check::Failure) -> Self {
        Error::Check(Box::new(e))
    }
}

impl From<crate::job::error::Error> for Error {
    fn from(e: crate::job::error::Error) -> Self {
        Error::Job(Box::new(e))
    }
}

impl Error {
    /// An error that gathers several is classified by the worst one.
    fn worst_kind(&self) -> crate::Kind {
        match self {
            Error::GrowthErrors { errors } => crate::Kind::worst(errors.iter().map(Error::kind)),
            // Only its variant uses it (`#[kind(by = …)]`); no other one gets here.
            _ => orquesta_core::Kind::Internal,
        }
    }
}
