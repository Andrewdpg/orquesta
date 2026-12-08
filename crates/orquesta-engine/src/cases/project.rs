//! Use cases relative to projects and modules of the workspace.

use orquesta_core::JobId;
use std::path::{Path, PathBuf};

use orquesta_domain::decisions::{Mark, Output, id_number};
use orquesta_domain::links::Origin;
use orquesta_env::environment::Environment;

use crate::R;
use crate::job;
use crate::links;
use crate::workspace;

/// Resolves the raw `part_of` values (`job` or `job@/path`) and checks that they exist. The HTTP
/// layer calls it before launching, so an invalid origin halts as before; the cases that receive
/// `part_of` resolve it again when executing.
pub fn resolve_origins(root: &Path, raw_values: &[String]) -> R<Vec<Origin>> {
    links::resolve_part_of(root, raw_values)
}

pub struct Module {
    pub job: JobId,
    pub module: Option<String>,
}

impl Module {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::module(
            environment.owner(),
            &environment.root,
            &self.job,
            self.module.as_deref(),
            &environment.origin,
        )
    }
}

/// Sets what the job covers: paths in, out, and read-only context (all project-relative).
pub struct SetScope {
    pub job: JobId,
    pub inside: Vec<String>,
    pub outside: Vec<String>,
    pub context: Vec<String>,
}

impl SetScope {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::set_scope(
            environment.owner(),
            &environment.root,
            &self.job,
            (&self.inside, &self.outside, &self.context),
            &environment.origin,
        )
    }
}

/// Adopts a scope and closes the listed questions as out of scope. The scope is saved first and stays
/// saved if a question fails; a question that is no longer open is skipped, and any other error stops.
pub struct AdoptScope {
    pub job: JobId,
    pub inside: Vec<String>,
    pub outside: Vec<String>,
    pub context: Vec<String>,
    /// `Q-n` ids of the job's questions.
    pub questions: Vec<String>,
}

impl AdoptScope {
    pub fn execute(self, environment: &Environment) -> R<()> {
        SetScope {
            job: self.job.clone(),
            inside: self.inside,
            outside: self.outside,
            context: self.context,
        }
        .execute(environment)?;
        let decided = crate::decisions::current(&environment.root, &self.job)?;
        for question in &self.questions {
            let closed = decided
                .iter()
                .any(|d| d.mark != Mark::Open && id_number(&d.id) == id_number(question));
            if closed {
                continue;
            }
            crate::decisions::decide(
                environment.owner(),
                &environment.root,
                &self.job,
                question,
                Output::OutOfScope,
            )?;
        }
        Ok(())
    }
}

/// Keeps the listed steps as they are under the job's current scope (see `job::ack_scope`).
pub struct AckScope {
    pub job: JobId,
    pub steps: Vec<String>,
}

impl AckScope {
    pub fn execute(self, environment: &Environment) -> R<()> {
        job::ack_scope(
            environment.owner(),
            &environment.root,
            &self.job,
            &self.steps,
            &environment.origin,
        )
    }
}

pub struct Link {
    pub job: JobId,
    /// The raw `part_of` values; the case resolves them when executing.
    pub origins: Vec<String>,
    /// "Keep as is": the already linked origins among `origins` take their current approval as seen.
    pub keep_base: bool,
}

impl Link {
    pub fn execute(self, environment: &Environment) -> R<()> {
        let origins = links::resolve_part_of(&environment.root, &self.origins)?;
        job::link_existing(
            environment.owner(),
            &environment.root,
            &self.job,
            &origins,
            self.keep_base,
            &environment.origin,
        )
    }
}

/// Creates or registers a project of the workspace.
pub struct CreateProject {
    pub name: String,
    pub path: Option<String>,
}

impl CreateProject {
    /// Returns the stable id: the project is born addressable.
    pub fn execute(self, environment: &Environment) -> R<String> {
        let (_, root) =
            workspace::create_project(&environment.root, &self.name, self.path.as_deref())?;
        Ok(orquesta_env::project::ensure(&root)?)
    }
}

/// Creates a git worktree of the environment's project for a module: a sibling folder on `branch`
/// (created from `base` if it is new), with its own project id, registered in every open workspace
/// that declares the project, under the branch's name.
pub struct CreateWorktree {
    pub branch: String,
    pub base: Option<String>,
}

/// What [`CreateWorktree`] leaves: the new project's stable id, its folder and how many workspaces
/// it was registered in (none: it exists, but no workspace shows it).
pub struct WorktreeCreated {
    pub id: String,
    pub root: PathBuf,
    pub workspaces: usize,
}

impl CreateWorktree {
    pub fn execute(self, environment: &Environment) -> R<WorktreeCreated> {
        let project = &environment.root;
        let root =
            orquesta_env::git::new_worktree::add(project, &self.branch, self.base.as_deref())?;
        let id = orquesta_env::project::ensure(&root)?;
        let workspaces = workspace::declaring(project)?;
        let path = root.display().to_string();
        for ws in &workspaces {
            workspace::create_project(ws, self.branch.trim(), Some(&path))?;
        }
        Ok(WorktreeCreated {
            id,
            root,
            workspaces: workspaces.len(),
        })
    }
}

/// Archives a project of the workspace without deleting its folder.
pub struct ArchiveProject {
    pub project: String,
}

impl ArchiveProject {
    pub fn execute(self, environment: &Environment) -> R<()> {
        Ok(workspace::archive_project(
            &environment.root,
            &self.project,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decisions;
    use orquesta_domain::decisions::{Level, Mark, Output, Question};
    use orquesta_domain::harness::Harness;
    use orquesta_domain::job::{Job, RunStage};
    use std::sync::Arc;

    fn question(n: &str) -> Question {
        Question {
            id: Some(n.into()),
            question: "What?".into(),
            level: Level::Short,
            options: vec![],
            depends: "the spec".into(),
            inherits: None,
            is_discovered: None,
            answers: None,
        }
    }

    #[test]
    fn adopt_scope_sets_the_scope_and_closes_the_open_questions_skipping_closed_ones() {
        let d = tempfile::tempdir().unwrap();
        let owner = orquesta_core::Owner::for_test();
        let id = JobId::new("t").unwrap();
        let job = Job::new(
            Harness::Claude,
            "m".into(),
            "task".into(),
            String::new(),
            RunStage::Run,
        );
        crate::job::persistence::save(&owner, d.path(), &id, &job).unwrap();
        let qs = vec![question("Q-1"), question("Q-2"), question("Q-3")];
        decisions::register(&owner, d.path(), &id, "author", qs, false).unwrap();
        decisions::decide(&owner, d.path(), &id, "Q-2", Output::Answer("yes".into())).unwrap();
        let env = Environment::new(
            d.path(),
            orquesta_env::origin::Origin::cli(),
            Arc::new(owner),
        );
        AdoptScope {
            job: id.clone(),
            inside: vec!["docs".into()],
            outside: vec![],
            context: vec![],
            questions: vec!["Q-1".into(), "Q-2".into()],
        }
        .execute(&env)
        .unwrap();
        let ds = decisions::load(d.path(), &id).unwrap();
        assert_eq!(ds[0].mark, Mark::OutOfScope);
        assert_eq!(ds[1].mark, Mark::Answered);
        assert!(orquesta_domain::decisions::blocks(&ds[2], None));
        let job = crate::job::load(d.path(), &id).unwrap();
        assert_eq!(job.scope.revision, 1);
    }
}
