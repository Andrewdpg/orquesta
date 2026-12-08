//! The workspace view: the manifest and what each project has to show. Reading the manifest and
//! the state of each project still belong to the engine.
//!
//! Why this reads from disk and calls views and the engine (presentation is allowed both in the crate
//! graph of `architecture.rs`): the DTO is built here so that the CLI and the server share a single
//! assembly of it.

use super::activity::Activity;
use super::job::Row;
use super::pending::Pending;
use orquesta_core::Locale;
use orquesta_domain::baselines::Last;
use orquesta_engine::templates::{self, Kind};
use orquesta_engine::workspace::{self, DeclaredProject, R};
use orquesta_engine::{Discard, Discardable};
use orquesta_engine::{baselines, preparation};
use orquesta_views::{activity, pending};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct WorkspaceSummary {
    pub projects: usize,
    pub jobs: u64,
    pub pending: u64,
    pub activity: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectSummary {
    pub jobs: usize,
    pub pending: usize,
    pub activity: usize,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReleaseSummary {
    pub projects: usize,
    pub jobs: u64,
    pub pending: u64,
    pub pending_gates: usize,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Gate {
    pub id: String,
    pub name: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Release {
    pub name: String,
    pub projects: Vec<String>,
    pub gates: Vec<Gate>,
    pub summary: ReleaseSummary,
    pub checklist_complete: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Preparation {
    pub dockerfile: bool,
    pub services: bool,
    pub baselines: bool,
    pub last_run: Option<Last>,
    /// Why the preparation state could not be read, if it could not: without this the view would
    /// show it empty, as if the project had nothing.
    pub error: Option<String>,
}

impl Preparation {
    fn empty() -> Self {
        Self {
            dockerfile: false,
            services: false,
            baselines: false,
            last_run: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(untagged)]
pub enum RowView {
    Row(Box<Row>),
    Error { project: String, error: String },
}

impl RowView {
    fn module(&self) -> Option<&str> {
        match self {
            Self::Row(f) => f.module.as_deref(),
            Self::Error { .. } => None,
        }
    }

    fn error(&self) -> Option<&str> {
        match self {
            Self::Error { error, .. } => Some(error),
            Self::Row(_) => None,
        }
    }

    fn job(&self) -> Option<&str> {
        match self {
            Self::Row(f) => Some(&f.job),
            Self::Error { .. } => None,
        }
    }

    fn stage(&self) -> Option<&str> {
        match self {
            Self::Row(f) => Some(&f.stage),
            Self::Error { .. } => None,
        }
    }

    fn runs(&self) -> Option<usize> {
        match self {
            Self::Row(f) => Some(f.runs),
            Self::Error { .. } => None,
        }
    }

    fn cost_usd(&self) -> Option<f64> {
        match self {
            Self::Row(f) => Some(f.cost_usd),
            Self::Error { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(untagged)]
pub enum PendingView {
    Pending(Box<Pending>),
    Error { project: String, error: String },
}

impl PendingView {
    fn error(&self) -> Option<&str> {
        match self {
            Self::Error { error, .. } => Some(error),
            Self::Pending(_) => None,
        }
    }

    fn job(&self) -> Option<&str> {
        match self {
            Self::Pending(p) => Some(&p.job),
            Self::Error { .. } => None,
        }
    }

    fn title(&self) -> Option<&str> {
        match self {
            Self::Pending(p) => Some(&p.title),
            Self::Error { .. } => None,
        }
    }

    fn reason(&self) -> Option<&str> {
        match self {
            Self::Pending(p) => Some(&p.reason),
            Self::Error { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(untagged)]
pub enum ActivityView {
    Activity(Activity),
    Error { project: String, error: String },
}

/// A project whose folder is a linked git worktree: a subproject of its main repo.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Worktree {
    /// The main repo's project id when this installation knows it, otherwise the main repo's path.
    pub of: String,
    /// The checked-out branch; `null` when HEAD is detached.
    pub branch: Option<String>,
}

fn worktree_of(path: &Path) -> Option<Worktree> {
    workspace::worktree_of(path).map(|(of, branch)| Worktree { of, branch })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Project {
    /// The stable id (`.orquesta/project.yaml`): the API addresses the project with it.
    pub id: String,
    /// The local id from the manifest, for the person.
    pub alias: String,
    pub name: String,
    pub root: String,
    pub error: Option<String>,
    pub jobs: Vec<RowView>,
    pub pending: Vec<PendingView>,
    pub activity: Vec<ActivityView>,
    pub summary: ProjectSummary,
    pub modules: Vec<String>,
    pub notices: Vec<orquesta_domain::baselines::Notice>,
    pub preparation: Preparation,
    pub worktree: Option<Worktree>,
    /// Folders and files outside the project that every job of it may read (the person's list).
    pub context: Vec<String>,
    /// The chain templates of the project (`.orquesta/chains/`), valid or with the reason they are not.
    pub chains: Vec<ChainView>,
    /// The model a job of the project starts with: its policy's default, or the built-in one.
    pub default_model: String,
}

/// A job of a journey template: its name and the intent it starts with.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ChainJobView {
    pub name: String,
    pub intent: String,
    pub options: Vec<String>,
    /// The earlier jobs (by name) it starts from; empty if it starts from none.
    pub after: Vec<String>,
}

/// A journey template as the page shows it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ChainView {
    pub name: String,
    pub description: String,
    /// The jobs it creates, in order (their names; the ids add the journey's name).
    pub jobs: Vec<ChainJobView>,
    /// Why it cannot be used, if it cannot.
    pub error: Option<String>,
    /// The YAML of the template, to show it; empty when it could not be read.
    pub source: String,
    /// What the file says as plain data, to edit it without knowing the format, also when it is
    /// invalid. `null` if there is no readable file.
    #[ts(type = "unknown")]
    pub definition: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Workspace {
    pub name: String,
    pub root: String,
    /// What the workspace gives every job of its projects to read (`context` of the manifest, resolved).
    pub context: Vec<String>,
    pub summary: WorkspaceSummary,
    pub projects: Vec<Project>,
    pub releases: Vec<Release>,
}

/// The shape consumed by `orquesta workspace --json` and the UI.
pub fn view(root: &Path, locale: Locale) -> R<Workspace> {
    let m = workspace::read(root)?;
    let active: Vec<&DeclaredProject> = m.projects.iter().filter(|p| !p.archived).collect();
    let projects: Vec<Project> = active.iter().map(|p| project(root, p, locale)).collect();
    let projects_by_id: HashMap<&str, &Project> = active
        .iter()
        .zip(projects.iter())
        .map(|(p, v)| (p.id.as_str(), v))
        .collect();
    // The manifest names a release's projects by their local id; the view, by the stable one.
    let stable = |local: &String| {
        projects_by_id
            .get(local.as_str())
            .map_or_else(|| local.clone(), |p| p.id.clone())
    };
    let summary = WorkspaceSummary {
        projects: projects.len(),
        jobs: projects.iter().map(|p| p.summary.jobs as u64).sum(),
        pending: projects.iter().map(|p| p.summary.pending as u64).sum(),
        activity: projects.iter().map(|p| p.summary.activity as u64).sum(),
    };
    let releases: Vec<Release> = m
        .releases
        .iter()
        .map(|r| {
            let included: Vec<&Project> = r
                .projects
                .iter()
                .filter_map(|id| projects_by_id.get(id.as_str()).copied())
                .collect();
            let jobs: u64 = included.iter().map(|p| p.summary.jobs as u64).sum();
            let pending: u64 = included.iter().map(|p| p.summary.pending as u64).sum();
            let pending_gates = r.gates.iter().filter(|c| !c.done).count();
            Release {
                name: r.name.clone(),
                projects: r.projects.iter().map(stable).collect(),
                gates: r
                    .gates
                    .iter()
                    .map(|c| Gate {
                        id: c.id.clone(),
                        name: c.name.clone(),
                        done: c.done,
                    })
                    .collect(),
                summary: ReleaseSummary {
                    projects: included.len(),
                    jobs,
                    pending,
                    pending_gates,
                },
                checklist_complete: pending_gates == 0,
            }
        })
        .collect();
    Ok(Workspace {
        name: m.name.clone(),
        root: m
            .root
            .clone()
            .unwrap_or_else(|| workspace::base(root).display().to_string()),
        context: m
            .context
            .iter()
            .map(|c| {
                workspace::resolve(root, c)
                    .discard(Discard::View)
                    .map_or_else(|| c.clone(), |p| p.display().to_string())
            })
            .collect(),
        summary,
        projects,
        releases,
    })
}

/// The folder and the stable id of the project, or, if it cannot be read, the id, the root and the reason.
fn locate_project(
    root: &Path,
    p: &DeclaredProject,
    locale: Locale,
) -> Result<(PathBuf, String), [String; 3]> {
    let Some((path, exists)) =
        workspace::resolve_with_existence(root, &p.root).discard(Discard::View)
    else {
        return Err([
            p.id.clone(),
            p.root.clone(),
            locale
                .pick(
                    "cannot resolve the project path",
                    "no se puede resolver la ruta del proyecto",
                )
                .into(),
        ]);
    };
    let (id, copy_of) = workspace::stable_id(&path);
    let error = match copy_of {
        Some(other) => locale.pick(
            format!(
                "it is a copy of `{}`: `orquesta project copy` gives it its own id",
                other.display()
            ),
            format!(
                "es una copia de `{}`: `orquesta project copy` le da un id propio",
                other.display()
            ),
        ),
        None if !exists => locale.pick(
            format!("the root `{}` does not exist", path.display()),
            format!("no existe la raíz `{}`", path.display()),
        ),
        None => return Ok((path, id)),
    };
    Err([id, path.display().to_string(), error])
}

fn project(root: &Path, p: &DeclaredProject, locale: Locale) -> Project {
    let (path, id) = match locate_project(root, p, locale) {
        Ok(u) => u,
        Err([id, root, error]) => return empty_project(p, id, root, error),
    };
    let rows = orquesta_views::rows::state(&path);
    let jobs: Vec<RowView> = rows
        .iter()
        .map(|f| match f {
            Ok(f) => RowView::Row(Box::new(Row::from_engine(f).with_project(&id))),
            Err(e) => RowView::Error {
                project: id.clone(),
                error: e.message(locale),
            },
        })
        .collect();
    let pending = match pending::pending_of(&path, &rows) {
        Ok(l) => l
            .iter()
            .map(|x| {
                PendingView::Pending(Box::new(Pending::from_engine(x, locale).with_project(&id)))
            })
            .collect(),
        Err(e) => vec![PendingView::Error {
            project: id.clone(),
            error: e.message(locale),
        }],
    };
    let activity = match activity::activity_of(&path, &rows) {
        Ok(l) => l
            .iter()
            .map(|x| ActivityView::Activity(Activity::from_engine(x, locale).with_project(&id)))
            .collect(),
        Err(e) => vec![ActivityView::Error {
            project: id.clone(),
            error: e.message(locale),
        }],
    };
    let summary = ProjectSummary {
        jobs: jobs.len(),
        pending: pending.len(),
        activity: activity.len(),
    };
    let modules: Vec<String> = jobs
        .iter()
        .filter_map(|t| t.module())
        .map(String::from)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let preparation = preparation_of(&path, locale);
    Project {
        id,
        alias: p.id.clone(),
        name: p.name.clone(),
        root: path.display().to_string(),
        error: None,
        jobs,
        pending,
        activity,
        summary,
        modules,
        notices: baselines::notices(&path),
        preparation,
        worktree: worktree_of(&path),
        // Only shown: a list that cannot be read appears empty, and the step that needs it says why.
        context: orquesta_engine::project_context::read(&path)
            .discard(Discard::View)
            .unwrap_or_default(),
        chains: chains_of(&path, locale),
        default_model: orquesta_engine::job::queries::model_policy(&path)
            .default_model()
            .to_string(),
    }
}

/// The templates of the project for the page; a folder that cannot be listed shows none.
fn chains_of(path: &Path, locale: Locale) -> Vec<ChainView> {
    orquesta_engine::chains::list(path)
        .discard(Discard::View)
        .unwrap_or_default()
        .into_iter()
        .map(|(name, chain)| match chain {
            Ok(c) => ChainView {
                name,
                description: c.description,
                jobs: c
                    .jobs
                    .into_iter()
                    .map(|j| ChainJobView {
                        name: j.name,
                        intent: j.intent,
                        options: j.options,
                        after: j.after,
                    })
                    .collect(),
                error: None,
                definition: templates::definition(&c.source),
                source: c.source,
            },
            Err(e) => {
                let source = templates::own_source(path, Kind::Journey, &name)
                    .discard(Discard::View)
                    .flatten()
                    .unwrap_or_default();
                ChainView {
                    definition: templates::definition(&source),
                    name,
                    description: String::new(),
                    jobs: Vec::new(),
                    error: Some(e.message(locale)),
                    source,
                }
            }
        })
        .collect()
}

/// A project that cannot be read: no jobs, with the reason in `error`.
fn empty_project(p: &DeclaredProject, id: String, root: String, error: String) -> Project {
    let worktree = worktree_of(Path::new(&root));
    Project {
        id,
        alias: p.id.clone(),
        name: p.name.clone(),
        root,
        error: Some(error),
        jobs: Vec::new(),
        pending: Vec::new(),
        activity: Vec::new(),
        summary: ProjectSummary {
            jobs: 0,
            pending: 0,
            activity: 0,
        },
        modules: Vec::new(),
        notices: Vec::new(),
        preparation: Preparation::empty(),
        worktree,
        context: Vec::new(),
        chains: Vec::new(),
        default_model: orquesta_domain::models::DEFAULT_MODEL.to_string(),
    }
}

/// The preparation state of the project; if it cannot be read, it comes out empty.
fn preparation_of(path: &Path, locale: Locale) -> Preparation {
    match preparation::state(path) {
        Ok(e) => Preparation {
            dockerfile: e.dockerfile.is_some(),
            services: e.services.text.is_some(),
            baselines: e.baselines.text.is_some(),
            last_run: e.last_run,
            error: None,
        },
        Err(e) => Preparation {
            error: Some(e.message(locale)),
            ..Preparation::empty()
        },
    }
}

/// One project of the terminal text: its header, its jobs and its pending items.
fn project_text(p: &Project, locale: Locale, out: &mut String) {
    out.push_str(&format!("\n{} · {} · {}\n", p.name, p.alias, p.root));
    if let Some(e) = &p.error {
        out.push_str(&format!("  error: {e}\n"));
        return;
    }
    for t in &p.jobs {
        if let Some(e) = t.error() {
            out.push_str(&locale.pick(
                format!("  job with an error: {e}\n"),
                format!("  tarea con error: {e}\n"),
            ));
            continue;
        }
        let runs = t.runs().unwrap_or(0);
        out.push_str(&format!(
            "  {} · {} · {} · {runs} {} · US${:.2}\n",
            t.job().unwrap_or("?"),
            t.stage().unwrap_or("?"),
            t.module().unwrap_or("-"),
            match (runs == 1, locale) {
                (true, Locale::En) => "run",
                (false, Locale::En) => "runs",
                (true, Locale::Es) => "corrida",
                (false, Locale::Es) => "corridas",
            },
            t.cost_usd().unwrap_or(0.0)
        ));
    }
    for x in &p.pending {
        if let Some(e) = x.error() {
            out.push_str(&locale.pick(
                format!("  pending with an error: {e}\n"),
                format!("  pendiente con error: {e}\n"),
            ));
            continue;
        }
        out.push_str(&format!(
            "  {} · {} · {} — {}\n",
            locale.pick("pending", "pendiente"),
            x.job().unwrap_or("?"),
            x.title().unwrap_or("?"),
            x.reason().unwrap_or("")
        ));
    }
}

/// Text for the terminal. The UI consumes the JSON; this is for a person or an agent.
pub fn text(root: &Path, locale: Locale) -> R<String> {
    let m = workspace::read(root)?;
    let v = view(root, locale)?;
    let mut out = String::new();
    out.push_str(&format!("{} · workspace · {}\n", m.name, v.root));
    out.push_str(&locale.pick(
        format!(
            "{} projects · {} jobs · {} pending\n",
            v.summary.projects, v.summary.jobs, v.summary.pending
        ),
        format!(
            "{} proyectos · {} tareas · {} pendientes\n",
            v.summary.projects, v.summary.jobs, v.summary.pending
        ),
    ));
    for p in &v.projects {
        project_text(p, locale, &mut out);
    }
    for r in &v.releases {
        let gates: Vec<String> = r
            .gates
            .iter()
            .map(|c| format!("{}{}", c.name, if c.done { " ✓" } else { " ·" }))
            .collect();
        out.push_str(&locale.pick(
            format!(
                "\nrelease {} · checklist · {} projects · {} pending\n  {}\n",
                r.name,
                r.summary.projects,
                r.summary.pending,
                gates.join(" · ")
            ),
            format!(
                "\nrelease {} · checklist · {} proyectos · {} pendientes\n  {}\n",
                r.name,
                r.summary.projects,
                r.summary.pending,
                gates.join(" · ")
            ),
        ));
    }
    Ok(out)
}
