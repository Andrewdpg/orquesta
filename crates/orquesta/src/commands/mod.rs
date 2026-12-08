//! The dispatch of the subcommands and the output helpers they share.

pub mod config;
pub mod decisions;
pub mod job;
pub mod plan;
pub mod prepare;
pub mod project_context;
pub mod queries;
pub mod report;

use crate::cli::{Cli, Command, PrepareAction, ProjectAction};
use crate::error::{Error, Output, R};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::Outcome;
use orquesta_domain::decisions::Level;
use std::path::{Path, PathBuf};

/// Commands that change something in the project ensure its id first: they create `project.yaml` the
/// first time, and detect a copy that shares its id with another folder (review 11, F1).
fn changes_project(c: &Command) -> bool {
    !matches!(
        c,
        Command::State(_)
            | Command::Pending(_)
            | Command::Activity(_)
            | Command::Changes(_)
            | Command::Decisions(_)
            | Command::Workspace(_)
            | Command::Ui(_)
            | Command::Server(_)
            | Command::Providers(_)
            | Command::Verdict(_)
            | Command::Shape(_)
            | Command::Init(_)
            | Command::Project { .. }
    )
}

/// Commands that do not belong to a project: they work on the current folder as it is.
fn is_of_dir(c: &Command) -> bool {
    matches!(
        c,
        Command::Workspace(_)
            | Command::Ui(_)
            | Command::Server(_)
            | Command::Providers(_)
            | Command::Verdict(_)
            | Command::Shape(_)
            | Command::Init(_)
    )
}

/// The project root, like git: the first folder, going up from the current one, that has
/// `.orquesta/project.yaml`. If none has it, the current one (where `ensure` creates it).
fn discover_project() -> PathBuf {
    let current = Path::new(".");
    let Some(absolute) = current.canonicalize().discard(Discard::SafeSide) else {
        return current.to_path_buf();
    };
    absolute
        .ancestors()
        .find(|d| {
            d.join(orquesta_core::paths::DIR)
                .join(orquesta_core::state::PROJECT_FILE)
                .is_file()
        })
        .map_or_else(|| current.to_path_buf(), Path::to_path_buf)
}

pub fn execute(cli: Cli, language: orquesta_core::Locale) -> R<Output> {
    let discovered_root = if is_of_dir(&cli.command) {
        PathBuf::from(".")
    } else {
        discover_project()
    };
    let root = discovered_root.as_path();
    let local = cli.local || std::env::var_os("ORQUESTA_LOCAL").is_some_and(|v| v == "1");
    if changes_project(&cli.command) {
        let id = orquesta_env::project::ensure(root)?;
        // The state's owner performs the actions and the writes (12b-3, 12b-5, 12b-6).
        if let Some(s) = crate::client::dispatch(
            &cli.command,
            root,
            &id,
            local,
            cli.confirm_shared_tree,
            language,
        )? {
            return Ok(s);
        }
    }
    match cli.command {
        Command::Decisions(a) => decisions::list(root, a, language),
        Command::Prepare {
            action: PrepareAction::Accept { .. },
        } => prepare::accept(root, language),
        Command::Changes(a) => queries::changes(root, a, language),
        Command::Open(a) => job::open(root, a),
        Command::State(a) => queries::state(root, a, language),
        Command::Pending(a) => queries::pending(root, a, language),
        Command::Activity(a) => queries::activity(root, a, language),
        Command::Workspace(a) => queries::workspace(root, a, language),
        Command::Ui(a) => config::ui(root, a, language),
        Command::Server(a) => config::server(a, language),
        Command::Roles(a) => config::roles(root, a, language),
        Command::Templates(a) => config::templates(root, a, language),
        Command::Services(a) => prepare::services(root, a, language),
        Command::Providers(a) => config::providers(a, language),
        Command::Verdict(a) => config::verdict(a, language),
        Command::Shape(a) => config::shape(a, language),
        Command::Init(a) => config::init(a, language),
        // The owner already performed the store's actions and writes (`client::dispatch`).
        Command::NewJob(_)
        | Command::Review(_)
        | Command::Fix(_)
        | Command::FollowUp(_)
        | Command::CatchUp(_)
        | Command::AddStep(_)
        | Command::Module(_)
        | Command::Scope(_)
        | Command::AdoptScope(_)
        | Command::ScopeAck(_)
        | Command::AcceptBase(_)
        | Command::Rounds(_)
        | Command::Link(_)
        | Command::Decide(_)
        | Command::ResearchQuestion(_)
        | Command::Propose(_)
        | Command::Edit(_)
        | Command::Prepare { .. }
        | Command::Approve(_)
        | Command::Reject(_)
        | Command::RunJob(_)
        | Command::CheckBaselines(_)
        | Command::Pause(_)
        | Command::Resume(_)
        | Command::Close(_)
        | Command::Reopen(_)
        | Command::Chain(_)
        // Why: `changes_project` and `client::dispatch` send these to the owner before this match runs.
        | Command::Worktree { .. } => unreachable!("the owner dispatches it: `client::dispatch`"),
        Command::Project { action } => {
            let id = match action {
                ProjectAction::Copy => orquesta_env::project::split_copy(root)?,
                ProjectAction::Id => orquesta_env::project::ensure(root)?,
                ProjectAction::Context { add, remove } => {
                    return project_context::run(root, &add, &remove);
                }
            };
            println!("{id}");
            Ok(Output::ok())
        }
    }
}

/// How to edit a job's plan: it lives in the app's state, not in a project file
/// (review 11, step 5).
pub(crate) fn how_to_edit_plan(id: &str) -> String {
    format!("`orquesta edit {id}`")
}

pub(crate) fn read(path: &str, what: crate::error::Readable) -> R<String> {
    orquesta_core::file::read_text(path)
        .require_with(|source| orquesta_core::Error::SourceIo { source })
        .map_err(|source| Error::Read {
            what,
            path: path.to_string(),
            source,
        })
}

pub(crate) fn level(value: Option<String>) -> R<Option<Level>> {
    value
        .map(|v| Level::from_text(&v).map_err(Error::from))
        .transpose()
}

pub(crate) fn parallel(value: Option<String>) -> R<Option<usize>> {
    value
        .map(|v| {
            v.parse::<usize>()
                .map_err(|source| Error::Parallel { source })
        })
        .transpose()
}

pub(crate) fn port(value: Option<String>) -> R<Option<u16>> {
    value
        .map(|v| v.parse::<u16>().map_err(|source| Error::Port { source }))
        .transpose()
}

pub(crate) fn baselines_text(r: &Outcome, locale: orquesta_core::Locale) -> String {
    match r {
        Outcome::Pass => locale.pick("pass", "pasan").into(),
        Outcome::NotMet { reason, .. } => locale.pick(
            format!("not met: {}", reason.get(orquesta_core::Locale::En)),
            format!("no cumplen: {}", reason.get(orquesta_core::Locale::Es)),
        ),
        Outcome::CouldNot { reason, .. } => locale.pick(
            format!("could not run: {}", reason.get(orquesta_core::Locale::En)),
            format!(
                "no se pudieron correr: {}",
                reason.get(orquesta_core::Locale::Es)
            ),
        ),
    }
}

pub(crate) fn baselines_code(r: &Outcome) -> i32 {
    match r {
        Outcome::Pass => 0,
        Outcome::NotMet { .. } => crate::error::exit::GATE,
        Outcome::CouldNot { .. } => crate::error::exit::ENVIRONMENT,
    }
}

// Why: `Free` on purpose: this is the person typing `@file` in their own terminal and they may read what
// they like; only the UI, which a browser drives, reads with `RestrictedToRoot`.
pub(crate) fn read_task(t: &str) -> R<String> {
    orquesta_engine::cases::read_task(orquesta_engine::cases::ReadScope::Free, t).map_err(|e| {
        match e {
            orquesta_engine::Error::Cases(orquesta_engine::cases::Error::CannotRead {
                path,
                source,
            }) => Error::Read {
                what: crate::error::Readable::Task,
                path: path.display().to_string(),
                source: orquesta_core::Error::SourceIo { source },
            },
            _ => Error::from(Box::new(e)),
        }
    })
}

pub(crate) use orquesta_core::ago;

pub(crate) fn list(v: Option<Vec<String>>) -> Option<Vec<String>> {
    v.map(|xs| {
        xs.into_iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    })
}
