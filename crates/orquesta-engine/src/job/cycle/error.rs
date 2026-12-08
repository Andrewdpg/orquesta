//! The errors of `job::cycle`: what happened, with the data that names them.

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "engine.job.cycle")]
pub enum Error {
    #[error("`{id}` has no author session yet: run the plan before opening it")]
    #[es("`{id}` todavía no tiene sesión del autor: corre el plan antes de abrirlo")]
    #[kind(Invalid)]
    NoAuthorSession { id: String },
    #[error(
        "`{id}` has open questions or unconfirmed assumptions ({ids}): decide them or repeat with --seen to approve anyway"
    )]
    #[es(
        "`{id}` tiene preguntas abiertas o supuestos sin confirmar ({ids}): decidilas o repite con --seen para aprobar igual"
    )]
    #[kind(Invalid)]
    ApprovalWithPending { id: String, ids: String },
    #[error("the plan of `{id}` cannot be approved: {}", .errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    #[es(
        "el plan de `{id}` no se puede aprobar: {}",
        orquesta_core::join_messages(errors, locale, "; ")
    )]
    #[kind(Invalid)]
    PlanNotApproving {
        id: String,
        errors: Vec<orquesta_domain::floor::Error>,
    },
    #[error(
        "`{id}` has the project baselines failing: {reason}; repeat with --seen to approve anyway"
    )]
    #[es(
        "`{id}` tiene las bases del proyecto en rojo: {}; repite con --seen para aprobar igual",
        reason.get(locale)
    )]
    #[kind(Invalid)]
    BaselinesRed {
        id: String,
        reason: orquesta_core::Text,
    },
    #[error("`{id}` is closed: reopen it before bringing it up to date")]
    #[es("`{id}` está cerrado: reábrelo antes de ponerlo al día")]
    #[kind(Invalid)]
    JobClosed { id: String },
    #[error("nothing was delivered to `{id}`: it is already up to date")]
    #[es("a `{id}` no le llegó nada: ya está al día")]
    #[kind(Invalid)]
    UpToDateWithoutNews { id: String },
    #[error("--writes: at least one directory is missing")]
    #[es("--writes: falta al menos un directorio")]
    #[kind(Invalid)]
    NoWrites,
    #[error("`{value}`: cannot write to `.git`")]
    #[es("`{value}`: no se puede escribir en `.git`")]
    #[kind(Invalid)]
    WritesInGit { value: String },
    #[error("`{value}`: cannot write to `.orquesta`")]
    #[es("`{value}`: no se puede escribir en `.orquesta`")]
    #[kind(Invalid)]
    WritesInOrquesta { value: String },
    #[error(
        "`{value}` is the project root: `--writes` restricts nothing; omit it to write everywhere"
    )]
    #[es(
        "`{value}` es la raíz del proyecto: `--writes` no restringe nada; omítelo para escribir en todo"
    )]
    #[kind(Invalid)]
    WritesRoot { value: String },
    #[error("`{value}`: is a file, not a directory; `--writes` needs directories")]
    #[es("`{value}`: es un archivo, no un directorio; `--writes` necesita carpetas")]
    #[kind(Invalid)]
    WritesFile { value: String },
    #[error("`{value}`: {source}")]
    #[es("`{value}`: {source}")]
    #[kind(Invalid)]
    PathIo {
        value: String,
        #[source]
        source: std::io::Error,
    },
    #[error("--context: at least one path is missing")]
    #[es("--context: falta al menos una ruta")]
    #[kind(Invalid)]
    NoContext,
    #[error("could not serialize the plan of `{id}`: {source}")]
    #[es("no se pudo serializar el plan de `{id}`: {source}")]
    #[kind(Internal)]
    PlanNotSerialized {
        id: String,
        #[source]
        source: Box<serde_saphyr::SerializeError>,
    },
}
