//! The paths of `.orquesta/`: a single place knows the file names.
//!
//! `Project` hangs from the project root and `Job` from the folder of a job. They are
//! lightweight structs over a `PathBuf`: they do not touch the disk, they only build paths.

use crate::id::JobId;
use crate::{Discard, Discardable};
use std::path::{Path, PathBuf};

/// The name of the project's state directory.
pub const DIR: &str = ".orquesta";

pub const BASELINES: &str = "baselines.yaml";
pub const SERVICES: &str = "services.yaml";
pub const POLICY: &str = "policy.yaml";
pub const ROLES: &str = "roles";
pub const TEMPLATES: &str = "templates";
pub const DIAGRAMS: &str = "diagrams.yaml";
pub const TEMPORARY_DIAGRAMS: &str = ".orquesta/temporary-diagrams";
/// What every directory orquesta writes its own output to starts with (`.orquesta-review`,
/// `.orquesta-research`, ...): such a path never counts as work on the project.
pub const OUTPUT_PREFIX: &str = ".orquesta-";
pub const REVIEW: &str = ".orquesta-review";
/// Where a research step writes by default (`.orquesta-research/<topic>/`).
pub const RESEARCH: &str = ".orquesta-research";
pub const DOCKERFILE: &str = "Dockerfile";
pub const APPROVALS: &str = "approvals.jsonl";
pub const PREPARATION: &str = "preparation";
pub const LAST_PREPARATION: &str = "last.yaml";
pub const HOOKS: &str = "hooks";
pub const AGENTS: &str = "agents.json";
pub const GITIGNORE: &str = ".gitignore";
pub const WORKSPACE: &str = "workspace.yaml";

pub const STATE: &str = "state.json";
pub const COMBINATION: &str = "combination.yaml";
/// The scope a proposer derives from the request, beside its combination.
pub const SCOPE: &str = "scope.yaml";
pub const APPROVED_COMBINATION: &str = "combination.approved.yaml";
pub const LOCK_STATE: &str = "state.lock";
pub const QUESTIONS: &str = "questions";
pub const WHY: &str = "why.md";
pub const YAML_QUESTIONS: &str = "questions.yaml";
pub const DECISION: &str = "decision.yaml";
pub const NOTES: &str = "notes";
pub const ATTACHMENTS: &str = "attachments";
pub const REVIEW_OUT: &str = "review-out";
pub const COMMIT: &str = "commit";
pub const CHANGES: &str = "changes";
pub const GROW: &str = "grow";
pub const GROWTH: &str = "growth";
pub const PROPOSAL: &str = "proposal";
pub const ORIGINS: &str = "origins";
pub const APPROVED: &str = "approved.json";
pub const INSTRUMENT: &str = "instrument.yaml";
pub const IN_PROGRESS: &str = "in-progress";
pub const PAUSE: &str = "pause";
pub const STOP: &str = "stop";

pub const REJECTION: &str = "rejection-";
pub const OUTPUT: &str = "output-";
pub const ORIGINAL: &str = "original-";
pub const STEP_APPROVED: &str = "approved-";
pub const STEP_DIAGRAMS: &str = "diagrams-";
pub const UPSTREAM_CHANGES: &str = "upstream-changes.diff";
pub const LOOSE_REVIEW: &str = "review.md";

/// Whether a project-relative path lives in one of orquesta's own output directories. `./` is ignored,
/// so `./.orquesta-review/x` and `.orquesta-review/x` are the same path.
pub fn is_output(path: &str) -> bool {
    Path::new(path)
        .components()
        .find(|c| *c != std::path::Component::CurDir)
        .is_some_and(|c| c.as_os_str().to_string_lossy().starts_with(OUTPUT_PREFIX))
}

/// The log of a check in the folder it runs from: `{etiqueta}.log`.
pub fn check_log(dir: impl AsRef<Path>, label: &str) -> PathBuf {
    dir.as_ref().join(format!("{label}.log"))
}

/// The folder where the texts of a check's sources are cached.
pub fn sources(dir: impl AsRef<Path>) -> PathBuf {
    dir.as_ref().join("sources")
}

/// The log of the batch of sources: `{etiqueta}-sources.log`.
pub fn sources_log(dir: impl AsRef<Path>, label: &str) -> PathBuf {
    dir.as_ref().join(format!("{label}-sources.log"))
}

/// The name of the log of an environment check of the baselines.
pub fn environment_log_name(label: &str, name: &str) -> String {
    format!("{label}-env-{name}")
}

/// The name of the log of a check of the baselines.
pub fn base_log_name(label: &str, name: &str) -> String {
    format!("{label}-{name}")
}

/// The label of a research: `research-<step>-<part>`.
pub fn research_name(step: &str, part: &str) -> String {
    format!("research-{step}-{part}")
}

/// The project root: every file or folder under `.orquesta/` comes from here.
#[derive(Debug, Clone)]
pub struct Project {
    root: PathBuf,
}

impl Project {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn orquesta(&self) -> PathBuf {
        self.root.join(DIR)
    }

    /// The folder of the jobs: outside the project, in the app's data folder (see
    /// [`crate::state`]).
    pub fn jobs(&self) -> PathBuf {
        crate::state::from_project_or_local(&self.root, "jobs")
    }

    /// The folders and files outside the project that every job of it may read (the person's list, kept
    /// in the app's data folder: a path of this machine does not belong in the repo).
    pub fn context_file(&self) -> PathBuf {
        crate::state::from_project_or_local(&self.root, "context.yaml")
    }

    /// Where the person's copies of files for services live (see `services::copy_into_home`): outside
    /// the project, where the agent does not write.
    pub fn service_files(&self) -> PathBuf {
        crate::state::from_project_or_local(&self.root, "service-files")
    }

    /// The job `id` of this project. It requires an [`JobId`]: an unvalidated text does not
    /// build paths.
    pub fn job(&self, id: &JobId) -> OpenJob {
        OpenJob::new(&self.root, id.clone())
    }

    /// The same path, relative to the project root. It is how the evidence is shown.
    pub fn relative(&self, path: &Path) -> PathBuf {
        path.strip_prefix(&self.root)
            .discard(Discard::NotTheShape)
            .unwrap_or(path)
            .to_path_buf()
    }

    pub fn baselines(&self) -> PathBuf {
        self.orquesta().join(BASELINES)
    }

    pub fn services(&self) -> PathBuf {
        self.orquesta().join(SERVICES)
    }

    pub fn policy(&self) -> PathBuf {
        self.orquesta().join(POLICY)
    }

    pub fn roles(&self) -> PathBuf {
        self.orquesta().join(ROLES)
    }

    pub fn templates(&self) -> PathBuf {
        self.orquesta().join(TEMPLATES)
    }

    pub fn diagrams(&self) -> PathBuf {
        self.orquesta().join(DIAGRAMS)
    }

    pub fn dockerfile(&self) -> PathBuf {
        self.orquesta().join(DOCKERFILE)
    }

    /// Host state, outside the project (see [`crate::state`]).
    pub fn approvals(&self) -> PathBuf {
        crate::state::from_project_or_local(&self.root, APPROVALS)
    }

    /// Host state, outside the project (see [`crate::state`]).
    pub fn preparation(&self) -> PathBuf {
        crate::state::from_project_or_local(&self.root, PREPARATION)
    }

    pub fn last_preparation(&self) -> PathBuf {
        self.preparation().join(LAST_PREPARATION)
    }

    pub fn image_preparation_log(&self) -> PathBuf {
        self.preparation().join("test-image.log")
    }

    pub fn services_preparation_log(&self) -> PathBuf {
        self.preparation().join("test-services.log")
    }

    pub fn service_preparation_log(&self, name: &str) -> PathBuf {
        self.preparation().join(format!("test-service-{name}.log"))
    }

    pub fn baselines_preparation_log(&self) -> PathBuf {
        self.preparation().join("test-baselines.log")
    }

    pub fn hooks(&self) -> PathBuf {
        self.orquesta().join(HOOKS)
    }

    pub fn gitignore(&self) -> PathBuf {
        self.root.join(GITIGNORE)
    }

    pub fn workspace(&self) -> PathBuf {
        self.root.join(WORKSPACE)
    }
}

/// A job named by a valid id within a project. It is the only thing that gives the paths of a job
/// (`job.yaml`, the combination and what each step leaves): it is not built from a folder nor
/// from raw text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenJob {
    root: PathBuf,
    id: JobId,
    dir: PathBuf,
}

impl OpenJob {
    pub fn new(root: impl AsRef<Path>, id: JobId) -> Self {
        let root = root.as_ref().to_path_buf();
        let dir = Project::new(&root).jobs().join(id.as_str());
        Self { root, id, dir }
    }

    /// The project root of the job.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn id(&self) -> &JobId {
        &self.id
    }

    pub fn dir(&self) -> PathBuf {
        self.dir.clone()
    }

    /// The run space of the run `name` (a copy of the project and its snapshot): outside the
    /// job's folder, which the agent mounts, and outside the project.
    pub fn space(&self, name: &str) -> PathBuf {
        crate::state::from_project(&self.root)
            .unwrap_or_else(std::env::temp_dir)
            .join("spaces")
            .join(self.id.as_str())
            .join(name)
    }

    /// The job's state document (see `orquesta_engine::store`).
    pub fn state(&self) -> PathBuf {
        self.dir.join(STATE)
    }

    pub fn lock_state(&self) -> PathBuf {
        self.dir.join(LOCK_STATE)
    }

    /// The folder with the questions and the decision of a step.
    pub fn questions(&self, step: &str) -> PathBuf {
        self.dir.join(QUESTIONS).join(step)
    }

    pub fn yaml_questions(&self, step: &str) -> PathBuf {
        self.questions(step).join(YAML_QUESTIONS)
    }

    /// The text a step receives after its task without it living in the plan: the plan is copied three
    /// times and rewritten on every transaction, so a 150 KB diff does not belong there.
    pub fn attachment(&self, step: &str) -> PathBuf {
        self.dir.join(ATTACHMENTS).join(format!("{step}.md"))
    }

    /// Where a reviewer's report really lands: a folder of the host, mounted over the project path the
    /// plan names, so the report never goes through the person's tree.
    pub fn review_out(&self, step: &str) -> PathBuf {
        self.dir.join(REVIEW_OUT).join(step)
    }

    pub fn notes(&self) -> PathBuf {
        self.dir.join(NOTES)
    }

    pub fn note(&self, step: &str) -> PathBuf {
        self.notes().join(format!("{step}.md"))
    }

    /// What the step asks of the project's environment (`orquesta_domain::needs`): beside its note, which
    /// is where an author step is allowed to write.
    pub fn needs_of(&self, step: &str) -> PathBuf {
        self.notes().join(format!("{step}.needs.yaml"))
    }

    pub fn commit(&self) -> PathBuf {
        self.dir.join(COMMIT)
    }

    pub fn commit_of(&self, step: &str) -> PathBuf {
        self.commit().join(format!("{step}.yaml"))
    }

    /// What the host measured of the cost of the run `run` (see `orquesta_engine` `measurement`).
    pub fn measured(&self, run: &str) -> PathBuf {
        self.dir.join("measured").join(format!("{run}.json"))
    }

    pub fn changes(&self) -> PathBuf {
        self.dir.join(CHANGES)
    }

    pub fn change(&self, run: &str) -> PathBuf {
        self.changes().join(format!("{run}.json"))
    }

    pub fn grow(&self) -> PathBuf {
        self.dir.join(GROW)
    }

    /// Host state about the growth: the pending request and its history. It lives in
    /// `growth/`, which no container mounts; `grow/` is the agent's folder.
    pub fn host_growth(&self) -> PathBuf {
        self.dir.join(GROWTH)
    }

    pub fn proposal(&self) -> PathBuf {
        self.dir.join(PROPOSAL)
    }

    pub fn origins(&self) -> PathBuf {
        self.dir.join(ORIGINS)
    }

    pub fn approved(&self) -> PathBuf {
        self.dir.join(APPROVED)
    }

    pub fn instrument(&self) -> PathBuf {
        self.dir.join(INSTRUMENT)
    }

    pub fn in_progress(&self) -> PathBuf {
        self.dir.join(IN_PROGRESS)
    }

    pub fn pause_file(&self) -> PathBuf {
        self.dir.join(PAUSE)
    }

    pub fn stop(&self) -> PathBuf {
        self.dir.join(STOP)
    }

    pub fn log(&self, run: &str) -> PathBuf {
        self.dir.join(format!("{run}.jsonl"))
    }

    pub fn log_err(&self, run: &str) -> PathBuf {
        self.dir.join(format!("{run}.err"))
    }

    pub fn prompt(&self, run: &str) -> PathBuf {
        self.dir.join(format!("{run}.prompt.md"))
    }

    pub fn rejection(&self, step: &str) -> PathBuf {
        self.dir.join(format!("{REJECTION}{step}.txt"))
    }

    pub fn review(&self, step: &str) -> PathBuf {
        self.dir.join(format!("review-{step}.md"))
    }

    pub fn loose_review(&self) -> PathBuf {
        self.dir.join(LOOSE_REVIEW)
    }

    pub fn research_notices(&self, step: &str) -> PathBuf {
        self.dir
            .join(format!("{}.txt", research_name(step, "notices")))
    }

    pub fn research_people(&self, step: &str) -> PathBuf {
        self.dir
            .join(format!("{}.txt", research_name(step, "people")))
    }

    pub fn output(&self, step: &str) -> PathBuf {
        self.dir.join(format!("{OUTPUT}{step}"))
    }

    pub fn original(&self, step: &str) -> PathBuf {
        self.dir.join(format!("{ORIGINAL}{step}"))
    }

    pub fn step_approved(&self, step: &str) -> PathBuf {
        self.dir.join(format!("{STEP_APPROVED}{step}"))
    }

    pub fn diagrams(&self, step: &str) -> PathBuf {
        self.dir.join(format!("{STEP_DIAGRAMS}{step}.yaml"))
    }

    pub fn growth(&self, step: &str) -> PathBuf {
        self.grow().join(format!("{step}.yaml"))
    }

    pub fn upstream_changes(&self) -> PathBuf {
        self.dir.join(UPSTREAM_CHANGES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_hang_from_the_root_and_the_job() {
        let p = Project::new(Path::new("/proyecto"));
        assert_eq!(p.orquesta(), Path::new("/proyecto/.orquesta"));
        // The known output directories are all under the prefix.
        assert!(is_output(REVIEW) && is_output(RESEARCH));
        assert!(is_output("./.orquesta-review/a") && !is_output("src/.orquesta-x"));
        assert!(!is_output(DIR) && !is_output(".orquestax"));
        assert_eq!(
            p.baselines(),
            Path::new("/proyecto/.orquesta/baselines.yaml")
        );
        // Jobs live outside the project, in the app's data folder (step 5).
        let jobs = crate::state::base()
            .unwrap()
            .join("projects")
            .join(crate::state::project_id(Path::new("/proyecto")))
            .join("jobs");
        assert_eq!(p.jobs(), jobs);
        assert_eq!(
            p.job(&JobId::new("t1").unwrap()).state(),
            jobs.join("t1/state.json")
        );
        assert_eq!(
            p.job(&JobId::new("t1").unwrap()).yaml_questions("author"),
            jobs.join("t1/questions/author/questions.yaml")
        );
    }
}
