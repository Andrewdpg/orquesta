//! The environment error: each variant says which operation failed and keeps the usual message.

use std::path::PathBuf;
use std::process::ExitStatus;

/// The result of environment operations.
pub type R<T> = Result<T, Error>;

#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "env")]
pub enum Error {
    #[error(transparent)]
    #[kind(wrap)]
    Core(#[from] orquesta_core::Error),
    #[error(transparent)]
    #[kind(wrap)]
    Domain(#[from] orquesta_domain::Error),

    #[error("the HOME variable is not set")]
    #[es("no está definida la variable HOME")]
    #[kind(Environment)]
    HomeUndefined,

    #[error(
        "`{}` is not accepted in this version: it may have come with the repo. Review it and accept it with `orquesta prepare accept` or from the Preparation section",
        .path.display()
    )]
    #[es(
        "`{}` no está aceptado en esta versión: puede haber llegado con el repo. Revísalo y acéptalo con `orquesta prepare accept` o desde la sección Preparación",
        .path.display()
    )]
    #[kind(Conflict)]
    ConfigNotAccepted { path: PathBuf },

    #[error("`{}`: the id `{id}` is not valid (letters, numbers, and hyphens)", .path.display())]
    #[es("`{}`: el id `{id}` no es válido (letras, números y guiones)", .path.display())]
    #[kind(Invalid)]
    InvalidProjectId { path: PathBuf, id: String },
    #[error(
        "`{}` has the same project id (`{id}`) as `{}`: it looks like a copy. To give it its own state, run `orquesta project copy` on it",
        .root.display(),
        .other.display()
    )]
    #[es(
        "`{}` tiene el mismo id de proyecto (`{id}`) que `{}`: parece una copia. Para que tenga su propio estado, corre `orquesta project copy` en ella",
        .root.display(),
        .other.display()
    )]
    #[kind(Conflict)]
    ProjectCopied {
        id: String,
        root: PathBuf,
        other: PathBuf,
    },

    // --- credentials ---
    #[error(
        "{} has permissions {mode:o} and cannot be read: run `chmod 600 {}`",
        .path.display(),
        .path.display()
    )]
    #[es(
        "{} tiene permisos {mode:o} y no se lee: corre `chmod 600 {}`",
        .path.display(),
        .path.display()
    )]
    #[kind(Internal)]
    CredentialPermissions { path: PathBuf, mode: u32 },
    #[error("invalid value for {key}: empty or with line breaks")]
    #[es("valor inválido para {key}: vacío o con saltos de línea")]
    #[kind(Invalid)]
    InvalidCredentialValue { key: String },
    #[error("{}: no directory", .path.display())]
    #[es("{}: sin directorio", .path.display())]
    #[kind(Invalid)]
    NoDirectory { path: PathBuf },
    #[error("cannot execute {program}: {source}")]
    #[es("no se pudo ejecutar {program}: {source}")]
    #[kind(Environment)]
    CouldNotExecute {
        program: String,
        #[source]
        source: std::io::Error,
    },

    // --- config ---
    #[error("`{}` malformed: {source}", .path.display())]
    #[es("`{}` mal formado: {source}", .path.display())]
    #[kind(Invalid)]
    MalformedConfig {
        path: PathBuf,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("missing harness: pass it with --harness or declare it in `{}`", .path.display())]
    #[es("falta el arnés: pásalo con --harness o decláralo en `{}`", .path.display())]
    #[kind(Invalid)]
    MissingHarness { path: PathBuf },
    #[error("missing model: pass it with --model or declare it in `{}`", .path.display())]
    #[es("falta el modelo: pásalo con --model o decláralo en `{}`", .path.display())]
    #[kind(Invalid)]
    MissingModel { path: PathBuf },
    #[error(
        "missing harness and model: pass them with --harness and --model, or declare them in `{}`",
        .path.display()
    )]
    #[es(
        "faltan el arnés y el modelo: pásalos con --harness y --model, o decláralos en `{}`",
        .path.display()
    )]
    #[kind(Invalid)]
    MissingHarnessAndModel { path: PathBuf },

    // --- init ---
    #[error("{}: {source}", .path.display())]
    #[es("{}: {source}", .path.display())]
    #[kind(Internal)]
    PathUnresolvable {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{}: cannot be resolved", .path.display())]
    #[es("{}: no se pudo resolver", .path.display())]
    #[kind(Internal)]
    PathUnresolved { path: PathBuf },
    #[error(
        "will not write to {}: the project is mounted in the orquesta containers and that configuration would block its agents; use `claude --settings <archivo>` with a file outside the project or /etc/claude-code/managed-settings.json",
        .target.display()
    )]
    #[es(
        "no escribo en {}: el proyecto se monta en los contenedores de orquesta y esa configuración bloquearía a sus agentes; usa `claude --settings <archivo>` con un archivo fuera del proyecto o /etc/claude-code/managed-settings.json",
        .target.display()
    )]
    #[kind(Invalid)]
    TargetInClaude { target: PathBuf },

    // --- environment roles ---
    #[error("the reason for `{name}` is empty: state which incident justifies it")]
    #[es("el motivo de `{name}` está vacío: cuenta qué incidente lo justifica")]
    #[kind(Invalid)]
    EmptyReason { name: String },
    #[error("no agent named `{name}` is available; see `orquesta roles disponibles`")]
    #[es("no hay ningún agente disponible llamado `{name}`; mira `orquesta roles disponibles`")]
    #[kind(NotFound)]
    AgentUnavailable { name: String },
    #[error("`{name}` is already in the catalog ({})", .target.display())]
    #[es("`{name}` ya está en el catálogo ({})", .target.display())]
    #[kind(Conflict)]
    AgentAlreadyInCatalog { name: String, target: PathBuf },
    #[error("{} already has `reason: {previous}`; copy it by hand if you want to keep it", .path.display())]
    #[es("{} ya trae `reason: {previous}`; copialo a mano si quieres conservarlo", .path.display())]
    #[kind(Conflict)]
    AgentHasReason { path: PathBuf, previous: String },

    // --- environment templates ---
    #[error(
        "`{name}` is already in the catalog ({}); delete it by hand if you want to replace it",
        .target.display()
    )]
    #[es(
        "`{name}` ya está en el catálogo ({}); borrala a mano si quieres reemplazarla",
        .target.display()
    )]
    #[kind(Conflict)]
    TemplateAlreadyExists { name: String, target: PathBuf },
    #[error("template `{name}` does not exist in {}: {source}", .path.display())]
    #[es("no hay plantilla `{name}` en {}: {source}", .path.display())]
    #[kind(NotFound)]
    TemplateNotFound {
        name: String,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    // --- services ---
    #[error(
        "service `{service}`: `desde` and `en` must use absolute paths (`{}` → `{}`)",
        .from.display(),
        .to.display()
    )]
    #[es(
        "servicio `{service}`: `desde` y `en` van con ruta absoluta (`{}` → `{}`)",
        .from.display(),
        .to.display()
    )]
    #[kind(Invalid)]
    AbsolutePathRequired {
        service: String,
        from: PathBuf,
        to: PathBuf,
    },
    #[error("{location} malformed: {source}")]
    #[es("{location} mal formado: {source}")]
    #[kind(Invalid)]
    MalformedServices {
        location: String,
        #[source]
        source: Box<serde_saphyr::DeserializeError>,
    },
    #[error("service `{name}`: the name must use lowercase letters, numbers, and hyphens")]
    #[es("servicio `{name}`: el nombre va con minúsculas, números y guiones")]
    #[kind(Invalid)]
    InvalidServiceName { name: String },
    #[error("service `{name}`: `image` and `port`, or only a `host_port` other than 0")]
    #[es("servicio `{name}`: `image` y `port`, o solo un `host_port` distinto de 0")]
    #[kind(Invalid)]
    ServiceShape { name: String },
    #[error("service `{name}` is repeated in {location}")]
    #[es("servicio `{name}` repetido en {location}")]
    #[kind(Invalid)]
    RepeatedService { name: String, location: String },
    #[error(
        "service `{name}`: entry {position} of `entorno` is not a variable name; give only the name, and the value stays in your environment"
    )]
    #[es(
        "servicio `{name}`: la entrada {position} de `entorno` no es un nombre de variable; va el nombre y el valor queda en tu entorno"
    )]
    #[kind(Invalid)]
    EnvEntryNotVariable { name: String, position: usize },
    #[error("service `{service}`: `{}`: {source}", .path.display())]
    #[es("servicio `{service}`: `{}`: {source}", .path.display())]
    #[kind(Invalid)]
    FileNotCanonical {
        service: String,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "service `{service}`: `{}` is inside the project ({}); what the operator gives the agent cannot be where the agent writes",
        .path.display(),
        .root.display()
    )]
    #[es(
        "servicio `{service}`: `{}` está dentro del proyecto ({}); lo que el operador le da al agente no puede quedar donde el agente escribe",
        .path.display(),
        .root.display()
    )]
    #[kind(Invalid)]
    FileInsideProject {
        service: String,
        path: PathBuf,
        root: PathBuf,
    },
    #[error("`{from}` cannot be copied: it must be a path inside the project, without `..`")]
    #[es("`{from}` no se puede copiar: tiene que ser una ruta dentro del proyecto, sin `..`")]
    #[kind(Invalid)]
    ServiceFileSource { from: String },
    #[error("`{}` is a symlink: it is not copied, because the agent can write where it points", .path.display())]
    #[es("`{}` es un enlace simbólico: no se copia, porque el agente puede escribir hacia dónde apunta", .path.display())]
    #[kind(Invalid)]
    ServiceFileSymlink { path: PathBuf },
    #[error("no services are declared in {}", .path.display())]
    #[es("no hay servicios declarados en {}", .path.display())]
    #[kind(NotFound)]
    NoServices { path: PathBuf },
    #[error("service `{name}` does not exist in .orquesta/services.yaml")]
    #[es("no hay un servicio `{name}` en .orquesta/services.yaml")]
    #[kind(NotFound)]
    UnknownService { name: String },
    #[error("cannot execute docker: {source}")]
    #[es("no se pudo ejecutar docker: {source}")]
    #[kind(Environment)]
    DockerNotRunnable {
        #[source]
        source: std::io::Error,
    },
    #[error("`docker {args}` exited with {state}:\n{output}")]
    #[es("`docker {args}` salió con {state}:\n{output}")]
    #[kind(Environment)]
    DockerFailed {
        args: String,
        state: ExitStatus,
        output: String,
    },
    #[error("`{variable}` missing from your environment: requested by service `{service}`")]
    #[es("falta `{variable}` en tu entorno: la pide el servicio `{service}`")]
    #[kind(Invalid)]
    MissingVariable { variable: String, service: String },
    #[error("service `{service}` does not declare `restaurar`")]
    #[es("el servicio `{service}` no declara `restaurar`")]
    #[kind(Invalid)]
    NoRestore { service: String },
    #[error("{}: {source}", .root.display())]
    #[es("{}: {source}", .root.display())]
    #[kind(Internal)]
    RootNotCanonical {
        root: PathBuf,
        #[source]
        source: std::io::Error,
    },

    // --- git ---
    #[error("cannot run git for {purpose}: {source}")]
    #[es("no se pudo correr git para {purpose}: {source}")]
    #[kind(Environment)]
    GitNotRunnable {
        purpose: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{purpose} requires the project to be a git repo: {stderr}")]
    #[es("{purpose} necesita que el proyecto sea un repo git: {stderr}")]
    #[kind(Invalid)]
    NotARepo { purpose: String, stderr: String },

    #[error("cannot copy `{}` to the run space: {source}", .path.display())]
    #[es("no se pudo copiar `{}` al espacio de la corrida: {source}", .path.display())]
    #[kind(Environment)]
    CopyFailedIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot copy `{}` to the run space: {detail}", .path.display())]
    #[es("no se pudo copiar `{}` al espacio de la corrida: {detail}", .path.display())]
    #[kind(Environment)]
    CopyFailed { path: PathBuf, detail: String },

    #[error("the cost meter cannot listen: {source}")]
    #[es("el medidor de costo no pudo escuchar: {source}")]
    #[kind(Environment)]
    MeterNotListening {
        #[source]
        source: std::io::Error,
    },

    #[error("the cost meter cannot use curl: {source}")]
    #[es("el medidor de costo no pudo usar curl: {source}")]
    #[kind(Environment)]
    MeterWithoutCurl {
        #[source]
        source: std::io::Error,
    },

    #[error("cannot integrate what the step left: {0}")]
    #[es("no se integra lo que dejó el paso: {0}")]
    #[kind(wrap)]
    DiffRejected(crate::git::integration::Rejection),
    #[error(transparent)]
    #[kind(wrap)]
    Worktree(#[from] crate::git::new_worktree::Error),

    // --- structure ---
    #[error("{}: {cause}", .path.display())]
    #[es("{}: {cause}", .path.display())]
    #[kind(wrap = cause)]
    PathWithCause { path: PathBuf, cause: Box<Error> },
    #[error("`part_of: {name}` does not name a template in the catalog (`orquesta templates`)")]
    #[es("`part_of: {name}` no nombra una plantilla del catálogo (`orquesta templates`)")]
    #[kind(Invalid)]
    UnknownPartOf { name: String },
    #[error("{location}: cannot write the {format} diagram to `{target}`: {cause}")]
    #[es("{location}: no se pudo escribir el diagrama {format} a `{target}`: {cause}")]
    #[kind(wrap = cause)]
    DiagramNotWritten {
        location: String,
        format: String,
        target: String,
        cause: Box<Error>,
    },
    #[error("{}: {source}", .path.display())]
    #[es("{}: {source}", .path.display())]
    #[kind(Internal)]
    WriteFailed {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    // --- contenedor ---
    #[error("cannot build {image}: {source}")]
    #[es("no se pudo construir {image}: {source}")]
    #[kind(Environment)]
    ImageNotBuilt {
        image: String,
        #[source]
        source: std::io::Error,
    },
    #[error("docker build of {image}: {source}")]
    #[es("docker build de {image}: {source}")]
    #[kind(Environment)]
    BuildUnexpected {
        image: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot pass the Dockerfile to docker: {source}")]
    #[es("no se pudo pasar el Dockerfile a docker: {source}")]
    #[kind(Environment)]
    DockerfileNotSent {
        #[source]
        source: std::io::Error,
    },
    #[error("docker build of {image} exited with {state}:\n{output}")]
    #[es("docker build de {image} salió con {state}:\n{output}")]
    #[kind(Environment)]
    BuildFailed {
        image: String,
        state: ExitStatus,
        output: String,
    },
    #[error("cannot build the project image: {source}")]
    #[es("no se pudo construir la imagen del proyecto: {source}")]
    #[kind(Environment)]
    ProjectImageNotBuilt {
        #[source]
        source: std::io::Error,
    },
    #[error("docker build of {} exited with {}:\n{}", .path.display(), .state, .output)]
    #[es("docker build de {} salió con {}:\n{}", .path.display(), .state, .output)]
    #[kind(Environment)]
    ProjectBuildFailed {
        path: PathBuf,
        state: ExitStatus,
        output: String,
    },
    #[error("`{}` is a file: `writes` takes folders, and the agent can only write inside them", .path.display())]
    #[es("`{}` es un archivo: `writes` lleva carpetas, y el agente solo escribe dentro de ellas", .path.display())]
    #[kind(Invalid)]
    WritesNeedFolder { path: PathBuf },
    #[error("{}: {source}", .path.display())]
    #[es("{}: {source}", .path.display())]
    #[kind(Internal)]
    WriteAtPath {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{}: {source}", .path.display())]
    #[es("{}: {source}", .path.display())]
    #[kind(Internal)]
    Canonicalize {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("`{}` is outside the project", .path.display())]
    #[es("`{}` está fuera del proyecto", .path.display())]
    #[kind(Invalid)]
    OutsideProject { path: PathBuf },
    #[error(
        "this run can write the project, and these links point outside it, so inside the container they point to nothing:\n{links}\nReplace each link with a real folder (from the project page, or delete the link: the environment recreates it, e.g. `pnpm install` makes `node_modules`) or move what it points to inside the project"
    )]
    #[es(
        "esta ejecución puede escribir el proyecto, y estos enlaces apuntan fuera de él, así que dentro del contenedor no apuntan a nada:\n{links}\nCambia cada enlace por una carpeta real (desde la página del proyecto, o borra el enlace: el entorno la recrea, p. ej. `pnpm install` crea `node_modules`) o mueve lo que apunta dentro del proyecto"
    )]
    #[kind(Invalid)]
    LinksOutsideProject { links: String },
    #[error("`{link}` is not a link that leaves the project")]
    #[es("`{link}` no es un enlace que sale del proyecto")]
    #[kind(Invalid)]
    LinkNotReported { link: String },
    #[error("`{link}` points to `{}`, which holds the project or lies inside a `.git`: it is not made readable", .target.display())]
    #[es("`{link}` apunta a `{}`, que contiene el proyecto o está dentro de un `.git`: no se deja leer", .target.display())]
    #[kind(Invalid)]
    LinkNotReadable { link: String, target: PathBuf },
    #[error("`{}`: nothing is mounted inside a `.git`", .path.display())]
    #[es("`{}`: no se monta nada dentro de un `.git`", .path.display())]
    #[kind(Invalid)]
    MountInGit { path: PathBuf },
    #[error("`{}` goes through a symbolic link (`{}`): not mounted", .p.display(), .current.display())]
    #[es("`{}` pasa por un enlace simbólico (`{}`): no se monta", .p.display(), .current.display())]
    #[kind(Invalid)]
    Symlink { p: PathBuf, current: PathBuf },
    #[error("`{}` is a file but not a `gitdir: <path>` pointer: git does not work with it", .git.display())]
    #[es("`{}` es un archivo pero no un puntero `gitdir: <ruta>`: git no funciona con él", .git.display())]
    #[kind(Invalid)]
    GitdirMalformed { git: PathBuf },
    #[error(
        "`{}` points to `{}`, which does not exist: the worktree's repo was moved or deleted. Run `git worktree repair` from the main repo, or recreate the worktree",
        .git.display(), .gitdir.display()
    )]
    #[es(
        "`{}` apunta a `{}`, que no existe: el repo del worktree se movió o se borró. Corre `git worktree repair` desde el repo principal, o vuelve a crear el worktree",
        .git.display(), .gitdir.display()
    )]
    #[kind(Invalid)]
    GitdirMissing { git: PathBuf, gitdir: PathBuf },
    #[error(
        "`{}` points to `{}`, which is not a git worktree registered at that path (its `gitdir` and `commondir` do not lead back): not mounted. Run `git worktree repair` from the main repo",
        .git.display(), .gitdir.display()
    )]
    #[es(
        "`{}` apunta a `{}`, que no es un worktree de git registrado en esa ruta (sus `gitdir` y `commondir` no llevan de vuelta): no se monta. Corre `git worktree repair` desde el repo principal",
        .git.display(), .gitdir.display()
    )]
    #[kind(Invalid)]
    GitdirNotLinked { git: PathBuf, gitdir: PathBuf },
    #[error("{}: `subagents.parallel` must be 1 or more", .path.display())]
    #[es("{}: `subagents.parallel` tiene que ser 1 o más", .path.display())]
    #[kind(Invalid)]
    InvalidParallel { path: PathBuf },
    #[error("{}: {source}", .path.display())]
    #[es("{}: {source}", .path.display())]
    #[kind(Internal)]
    Metadata {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    // --- harnesses ---
    #[error(
        "{variable} missing from the environment and the credential store: run `orquesta providers connect claude`"
    )]
    #[es(
        "falta {variable} en el entorno y en el almacén de credenciales: corre `orquesta providers connect claude`"
    )]
    #[kind(NotFound)]
    MissingClaudeCredential { variable: String },
    #[error(
        "agy credential missing from `{}`: run `orquesta providers connect agy`",
        .path.display()
    )]
    #[es(
        "falta la credencial de agy en `{}`: corre `orquesta providers connect agy`",
        .path.display()
    )]
    #[kind(NotFound)]
    MissingAgyCredential { path: PathBuf },
    #[error("/dev/tty: {source}")]
    #[es("/dev/tty: {source}")]
    #[kind(Environment)]
    Tty {
        #[source]
        source: std::io::Error,
    },
    #[error("cannot execute sh to read the token: {source}")]
    #[es("no se pudo ejecutar sh para leer el token: {source}")]
    #[kind(Environment)]
    ShNotRunnable {
        #[source]
        source: std::io::Error,
    },
    #[error("token read was cut off ({state})")]
    #[es("la lectura del token se cortó ({state})")]
    #[kind(Environment)]
    TokenReadCut { state: ExitStatus },
    #[error("the login code is empty or has line breaks")]
    #[es("el código de login está vacío o tiene saltos de línea")]
    #[kind(Invalid)]
    InvalidLoginCode,
    #[error("login no longer receives the code: it ended or was cancelled")]
    #[es("el login ya no recibe el código: terminó o se canceló")]
    #[kind(NotFound)]
    LoginWithoutInput,
    #[error("cannot write the code to the login: {source}")]
    #[es("no se pudo escribir el código en el login: {source}")]
    #[kind(Environment)]
    LoginRejectsCode {
        #[source]
        source: std::io::Error,
    },
    #[error("a {harness} credential already exists in the store: disconnect it before importing")]
    #[es("ya hay una credencial de {harness} en el almacén: desconectala antes de importar")]
    #[kind(Conflict)]
    AlreadyConnected { harness: String },
    #[error("cannot connect {harness}: {reason}")]
    #[es("no se pudo conectar {harness}: {reason}")]
    #[kind(Environment)]
    LoginFailed { harness: String, reason: String },
    #[error("the {harness} test failed: {reason}")]
    #[es("la prueba de {harness} falló: {reason}")]
    #[kind(Environment)]
    TestFailed { harness: String, reason: String },
    #[error("{harness} cannot connect with {shape}")]
    #[es("{harness} no se conecta con {shape}")]
    #[kind(Invalid)]
    LoginOtherShape {
        harness: String,
        shape: &'static str,
    },
    #[error("{harness} does not know the provider `{provider}`: use one of {options}")]
    #[es("{harness} no conoce el proveedor `{provider}`: usa uno de {options}")]
    #[kind(Invalid)]
    UnknownProvider {
        harness: String,
        provider: String,
        options: String,
    },
}

/// A validation that the boundary makes on the output of an external process (a diagram validator).
/// It carries the text as the process or the boundary returned it; it is not a catch-all error for the crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError(pub String);

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for ValidationError {
    fn from(text: String) -> Self {
        Self(text)
    }
}

/// Why a batch source gave no text: its command failed, or the batch never reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    /// The command exited with `code`; `tail` is the end of its stderr (or stdout).
    Exited { code: i32, tail: String },
    /// The container was cut off before the source reported.
    NoReport,
}

impl orquesta_core::Message for SourceError {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        use orquesta_core::Locale::{En, Es};
        match (self, locale) {
            (Self::Exited { code, tail }, En) => format!("exited {code}; last lines:\n{tail}"),
            (Self::Exited { code, tail }, Es) => format!("salió {code}; últimas líneas:\n{tail}"),
            (Self::NoReport, En) => {
                "the source did not report its text in the batch: the container was cut off".into()
            }
            (Self::NoReport, Es) => {
                "la fuente no reportó su texto en el lote: el contenedor se cortó".into()
            }
        }
    }
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&orquesta_core::Message::message(
            self,
            orquesta_core::Locale::En,
        ))
    }
}

/// How a command ended: with an exit code, or cut by a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    Signal,
}

impl From<Option<i32>> for Exit {
    fn from(code: Option<i32>) -> Self {
        code.map_or(Self::Signal, Self::Code)
    }
}

impl orquesta_core::Message for Exit {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        match self {
            Self::Code(n) => n.to_string(),
            Self::Signal => locale.pick("by a signal", "por una señal").into(),
        }
    }
}

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&orquesta_core::Message::message(
            self,
            orquesta_core::Locale::En,
        ))
    }
}

/// What a check failure says before its own text (nothing, most of the time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preamble {
    None,
    /// The instrument passed without the implementation: it measures nothing.
    InstrumentPassesWithoutImplementation,
}

impl orquesta_core::Message for Preamble {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        match self {
            Self::None => String::new(),
            Self::InstrumentPassesWithoutImplementation => locale
                .pick(
                    "the instrument passes without the implementation: it measures nothing. ",
                    "el instrumento pasa sin implementación: no mide nada. ",
                )
                .into(),
        }
    }
}

impl std::fmt::Display for Preamble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&orquesta_core::Message::message(
            self,
            orquesta_core::Locale::En,
        ))
    }
}
