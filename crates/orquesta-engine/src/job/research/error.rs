//! The errors of `job::research`: what happened, with the data that names it.

use orquesta_core::{Locale, Message};

/// A concrete problem that left a research without passing its check.
#[derive(Debug)]
pub enum ResearchError {
    PathNotFound {
        area: String,
        number: usize,
        path: String,
    },
    QuoteMissing {
        area: String,
        number: usize,
        quote: String,
        source: String,
    },
    SourceFailed {
        area: String,
        number: usize,
        source: String,
        reason: orquesta_env::error::SourceError,
    },
    BatchMismatch {
        area: String,
        texts: usize,
        sources: usize,
    },
    Batch {
        failure: Box<orquesta_env::check::Failure>,
    },
}

impl Message for ResearchError {
    fn message(&self, locale: Locale) -> String {
        let pick = |english: String, spanish: String| match locale {
            Locale::En => english,
            Locale::Es => spanish,
        };
        match self {
            Self::PathNotFound { area, number, path } => pick(
                format!(
                    "area `{area}`, H-{number}: the path `{path}` does not exist in the project"
                ),
                format!(
                    "area `{area}`, H-{number}: the path `{path}` does not exist in the project"
                ),
            ),
            Self::QuoteMissing {
                area,
                number,
                quote,
                source,
            } => pick(
                format!(
                    "area `{area}`, H-{number}: the quote «{quote}» does not appear in the text of `{source}` converted with markitdown"
                ),
                format!(
                    "area `{area}`, H-{number}: the quote «{quote}» does not appear in the text of `{source}` converted with markitdown"
                ),
            ),
            Self::SourceFailed {
                area,
                number,
                source,
                reason,
            } => pick(
                format!(
                    "area `{area}`, H-{number}: `{source}` could not be downloaded or turned into text: {}",
                    reason.message(locale)
                ),
                format!(
                    "area `{area}`, H-{number}: could not download or convert to text `{source}`: {}",
                    reason.message(locale)
                ),
            ),
            Self::BatchMismatch {
                area,
                texts,
                sources,
            } => pick(
                format!(
                    "area `{area}`: the batch of sources returned {texts} texts for {sources} sources"
                ),
                format!(
                    "area `{area}`: the source batch returned {texts} texts for {sources} sources"
                ),
            ),
            Self::Batch { failure } => failure.message(locale),
        }
    }
}

impl std::fmt::Display for ResearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message(Locale::En))
    }
}

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.research")]
pub enum Error {
    #[error("{reason}")]
    #[es("{reason}")]
    #[kind(Internal)]
    AreaCheck { reason: String },
    #[error("{}", .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es("{}", orquesta_core::join_messages(errors, locale, "; "))]
    #[kind(Invalid)]
    ResearchErrors { errors: Vec<ResearchError> },
    #[error("step `{name}`: is not a research step")]
    #[es("paso `{name}`: no es un paso de investigación")]
    #[kind(Invalid)]
    NotResearch { name: String },
    #[error("step `{name}`: its map step is missing")]
    #[es("paso `{name}`: no está el paso de su mapa")]
    #[kind(Invalid)]
    NoMapStep { name: String },
    #[error("step `{name}`: `{map}` does not propose a map")]
    #[es("paso `{name}`: `{map}` no propone un mapa")]
    #[kind(Invalid)]
    StepProposesNoMap { name: String, map: String },
    #[error("step `{name}`: `researches` without `writes`")]
    #[es("paso `{name}`: `researches` sin `writes`")]
    #[kind(Invalid)]
    ResearchWithoutWrites { name: String },
}
