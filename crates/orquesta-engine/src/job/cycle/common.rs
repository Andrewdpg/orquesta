use super::super::approval::approve_combination_in;
use super::super::lock::LockGuard;
use super::super::persistence::with_section;
use super::super::scheduler::run_combination;
use super::super::steps::{author, job_plan};
use super::super::types::Halt;
use orquesta_core::JobId;

use crate::R;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{
    AgentDecl, Combination, DeclaredShape, Session, StepData, StepKind,
};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use std::fs;
use std::path::{Path, PathBuf};

/// Project directories the author can write. Relative to the root, inside and outside of
/// `.orquesta` and `.git`; what does not exist yet is accepted and the mount creates it.
pub(crate) fn normalize_writes(root: &Path, values: Option<&[String]>) -> R<Option<Vec<String>>> {
    let Some(values) = values else {
        return Ok(None);
    };
    if values.is_empty() {
        return Err(crate::job::cycle::error::Error::NoWrites.into());
    }
    let root = root.canonicalize().map_err(|source| {
        crate::Error::from(orquesta_core::Error::Io {
            path: root.to_path_buf(),
            source,
        })
    })?;
    let mut out = Vec::new();
    for v in values {
        let p = Path::new(v);
        let rel = if p.is_absolute() {
            p.strip_prefix(&root)
                .map_err(|_| crate::job::error::Error::OutsideProject { value: v.clone() })?
        } else {
            p
        };
        let mut norm = PathBuf::new();
        for c in rel.components() {
            match c {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    return Err(
                        crate::job::error::Error::OutsideProject { value: v.clone() }.into(),
                    );
                }
                std::path::Component::Normal(x) if x == ".git" => {
                    return Err(
                        crate::job::cycle::error::Error::WritesInGit { value: v.clone() }.into(),
                    );
                }
                std::path::Component::Normal(x) if x == orquesta_core::paths::DIR => {
                    return Err(crate::job::cycle::error::Error::WritesInOrquesta {
                        value: v.clone(),
                    }
                    .into());
                }
                std::path::Component::Normal(x) => norm.push(x),
                _ => {
                    return Err(
                        crate::job::error::Error::OutsideProject { value: v.clone() }.into(),
                    );
                }
            }
        }
        if norm.as_os_str().is_empty() {
            return Err(crate::job::cycle::error::Error::WritesRoot { value: v.clone() }.into());
        }
        let abs = root.join(&norm);
        match fs::metadata(&abs) {
            Ok(md) if !md.is_dir() => {
                return Err(
                    crate::job::cycle::error::Error::WritesFile { value: v.clone() }.into(),
                );
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(crate::job::cycle::error::Error::PathIo {
                    value: v.clone(),
                    source,
                }
                .into());
            }
        }
        out.push(norm.to_string_lossy().into_owned());
    }
    Ok(Some(out))
}

/// Files or directories from outside the project: they are resolved against the current directory and
/// canonicalized so the container mounts them at the same path. Inside the project they make no
/// sense: they are already visible.
pub(crate) fn normalize_context(root: &Path, values: Option<&[String]>) -> R<Vec<String>> {
    let Some(values) = values else {
        return Ok(vec![]);
    };
    if values.is_empty() {
        return Err(crate::job::cycle::error::Error::NoContext.into());
    }
    let root = root.canonicalize().map_err(|source| {
        crate::Error::from(orquesta_core::Error::Io {
            path: root.to_path_buf(),
            source,
        })
    })?;
    let mut out = Vec::new();
    for v in values {
        let p = Path::new(v).canonicalize().map_err(|source| {
            crate::job::cycle::error::Error::PathIo {
                value: v.clone(),
                source,
            }
        })?;
        if p.starts_with(&root) {
            return Err(crate::job::error::Error::ContextInside { value: v.clone() }.into());
        }
        out.push(p.to_string_lossy().into_owned());
    }
    Ok(out)
}

pub(crate) const FIX_TASK: &str = "An independent reviewer reviewed your work. Fix it based on the review. Do not accept it blindly: check each finding against the code and the documents before applying it, and discard with a reason whatever is not true or does not apply.";

pub(super) fn author_step(
    harness: Harness,
    model: &str,
    task: &str,
    writes: Option<Vec<String>>,
    reads: Vec<String>,
) -> StepData {
    StepData {
        name: "author".into(),
        depends_on: None,
        writes,
        produces: vec![],
        reads,
        focus: None,
        decision: None,
        freezes: vec![],
        before: vec![],
        after: vec![],
        shape: DeclaredShape::Free,
        kind: StepKind::Agent(AgentDecl {
            harness,
            model: model.into(),
            session: Session::New,
            task: task.into(),
            role: None,
        }),
    }
}

/// The harness and the model of a review that the command did not choose: the `review` role of the
/// policy or, without it, the author's.
pub(crate) fn review_model(root: &Path, harness: Harness, model: &str) -> (Harness, String) {
    match orquesta_env::models::read(root).for_role("review") {
        Some(r) => (r.harness.unwrap_or(harness), r.model.clone()),
        None => (harness, model.to_string()),
    }
}

/// What the author's session sees and writes. A job without a plan writes the whole project, like one
/// without `writes`; an unreadable plan is an error: it never falls back to the broader permission.
pub(crate) fn author_mounts(root: &Path, id: &JobId) -> R<Mounts> {
    let Some(c) = job_plan(root, id)? else {
        return Ok(Mounts::with(Writes::WholeProject));
    };
    Ok(match author(&c) {
        Some(a) => Mounts {
            reads: a.reads.iter().map(PathBuf::from).collect(),
            ..Mounts::with(Writes::from_declaration(a.writes.as_deref()))
        },
        None => Mounts::with(Writes::WholeProject),
    })
}

pub(crate) fn read_plan(root: &Path, id: &JobId) -> R<Combination> {
    let t = Project::new(root).job(id);
    let p = crate::store::path(&t).join(crate::store::Plan::Draft.name());
    let text = crate::store::plan(&t, crate::store::Plan::Draft)?
        .ok_or_else(|| crate::job::plan::error::Error::NoPlan { id: id.to_string() })?;
    crate::combination::read(root, &text).map_err(|source| {
        crate::job::error::Error::PlanUnreadable {
            path: p.clone(),
            source: Box::new(source),
        }
        .into()
    })
}

/// Writes the edited plan, re-approves it (a person added to it) and runs it. The lock comes in taken
/// from the caller, which also read the plan under it; it is released before running because the
/// scheduler takes the same lock for the whole run. `clean_baselines` only goes on a step that
/// writes: a review does not measure the pending baselines of a previous batch.
pub(crate) fn publish_and_run(
    root: &Path,
    id: &JobId,
    c: &Combination,
    clean_baselines: bool,
    lock: LockGuard,
    environment: &Environment,
) -> Result<Run, Halt> {
    let text = serde_saphyr::to_string(c).map_err(|source| {
        crate::job::cycle::error::Error::PlanNotSerialized {
            id: id.to_string(),
            source: Box::new(source),
        }
    })?;
    // A single transaction: the derived plan and the approval.
    with_section(environment.owner(), root, id, |s| {
        s.propose_plan(&text);
        if clean_baselines {
            super::super::progress::forget_pending_baselines(s);
        }
        let mut t = s.load_job()?;
        t.propose();
        t.remove_rejection();
        approve_combination_in(s, root, id, &mut t, false).map(|_| ())
    })
    .map_err(Halt::failure)?;
    drop(lock);
    run_combination(root, id, None, environment)
}

/// An open `short` question halts the verbs that keep working.
pub(in crate::job) fn require_no_open_short_question(root: &Path, id: &JobId) -> R<()> {
    let ds = crate::decisions::current(root, id)?;
    let approved = crate::job::read::approved_plan(root, id)?;
    let short = orquesta_domain::decisions::open_short(&ds, approved.as_ref());
    if short.is_empty() {
        return Ok(());
    }
    let ids = short
        .iter()
        .map(|d| d.id.clone())
        .collect::<Vec<_>>()
        .join(", ");
    Err(crate::job::error::Error::OpenShortQuestion {
        id: id.to_string(),
        ids,
    }
    .into())
}

#[cfg(test)]
mod tests {
    use crate::job::steps::plan_reads;
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;

    #[test]
    fn an_unreadable_plan_does_not_open_writes_to_whole_project() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        crate::store::test_support::write_to(&d, "combination.yaml", "steps: [roto");
        let r = author_mounts(root.path(), &id("t"));
        assert!(r.is_err(), "plan ilegible dio montajes: {r:?}");
        assert!(plan_reads(root.path(), &id("t")).is_err());
    }

    #[test]
    fn a_job_without_plan_keeps_writing_to_whole_project() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(Project::new(root.path()).job(&id("t")).dir()).unwrap();
        let m = author_mounts(root.path(), &id("t")).unwrap();
        assert_eq!(m.writes, Writes::WholeProject);
        assert!(plan_reads(root.path(), &id("t")).unwrap().is_empty());
    }

    /// A step that the reading would reject does not enter through the engine's path: before,
    /// `Combination::from_steps` only validated the graph and accepted `nombre: ../../fuera` with a
    /// `writes` that left `.orquesta-review` (review 8, A2).
    #[test]
    fn a_step_that_read_rejects_does_not_enter_via_engine() {
        let author = super::author_step(
            orquesta_domain::harness::Harness::Claude,
            "m",
            "t",
            None,
            vec![],
        );
        let author = orquesta_domain::combination::Step::validate(author, &[], &[]).unwrap();
        let c = orquesta_domain::combination::Combination::from_steps(vec![author]).unwrap();
        let bad = crate::job::steps::review_step(
            "t",
            "../../fuera".into(),
            orquesta_domain::harness::Harness::Claude,
            "m",
            vec![],
            None,
        );
        assert!(crate::job::steps::add(c, bad).is_err());
    }

    /// What the engine builds (author, review, follow-up) is read again with the usual reading: no path
    /// of the engine publishes a plan that is not read afterwards.
    #[test]
    fn what_the_engine_builds_is_read_again() {
        use orquesta_domain::harness::Harness;
        let author =
            super::author_step(Harness::Claude, "m", "t", Some(vec!["src/".into()]), vec![]);
        let author = orquesta_domain::combination::Step::validate(author, &[], &[]).unwrap();
        let c = orquesta_domain::combination::Combination::from_steps(vec![author]).unwrap();
        let review = crate::job::steps::review_step(
            "t",
            "review".into(),
            Harness::Claude,
            "m",
            vec![],
            None,
        );
        let c = crate::job::steps::add(c, review).unwrap();
        let new_step = crate::job::steps::job_step(crate::job::steps::JobStepDeclaration {
            name: crate::job::steps::unique_name(&c, "follow"),
            session: orquesta_domain::combination::Session::Author,
            task: "sigue".into(),
            writes: Some(vec!["src/".into()]),
            reads: vec![],
            harness: Harness::Claude,
            model: "m",
            shape: orquesta_domain::combination::DeclaredShape::Free,
        });
        let c = crate::job::steps::add(c, new_step).unwrap();
        let text = serde_saphyr::to_string(&c).unwrap();
        let reread = crate::combination::read(std::path::Path::new("."), &text).unwrap();
        assert_eq!(reread, c);
    }
}
