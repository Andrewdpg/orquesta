use super::super::lock::take_in_progress;
use super::super::prompts::PROMPT_UP_TO_DATE;
use super::super::questions::instructions_by_decision;
use super::super::read::load;
use super::super::types::Halt;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::time::now_unix;
use orquesta_domain::job::Stage;
use orquesta_domain::verb::Verb;

use super::super::persistence::require_job;
use super::resume::{AuthorStepRequest, add_author_step};
use crate::R;
use crate::decisions as decisions_engine;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::run::Run;
use orquesta_env::environment::Environment;
use std::path::Path;

/// The step's task: what it received, with the new and the previous answer, the diff of each origin
/// approved again, and where the `SUPUESTO` marks of the questions touched are.
fn up_to_date_task(root: &Path, id: &JobId, n: &crate::links::News) -> R<String> {
    let mut task = PROMPT_UP_TO_DATE.to_string();
    // As its rules see them: an open inherited one with this job's assumption carries that assumption.
    let current = decisions_engine::current(root, id)?;
    // The marks are in this job's files: those of an inherited one lead to the owner.
    // Without a git repo there is nowhere to look for marks: it is the same as not having them.
    let marks = decisions_engine::current_marks(root, id)
        .discard(Discard::Accessory)
        .unwrap_or_default();
    for pid in &n.questions {
        let Some(mut d) = current.iter().find(|d| &d.id == pid).cloned() else {
            continue;
        };
        let owner = match pid.split_once('/') {
            Some((o, p)) => {
                d.id = p.to_string();
                o
            }
            None => id,
        };
        task.push_str(&instructions_by_decision(owner, &d));
        if let Some(locations) = marks.get(pid) {
            let l: Vec<String> = locations.iter().map(|(a, n)| format!("{a}:{n}")).collect();
            task.push_str(&format!("\nMarks of {pid}: {}", l.join(", ")));
        }
    }
    Ok(task)
}

/// The diff of each origin approved again. It reaches the step whole, but as an attachment beside the
/// job: in the task it would be copied into the three versions of the plan.
fn up_to_date_attachment(n: &crate::links::News) -> String {
    n.origins
        .iter()
        .map(|o| format!("Approved changes in `{}`:\n{}", o.job, o.diff()))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A single step in a new session reviews everything that reached the job (answers, changes and
/// origins approved again) and fixes what it affects.
pub fn catch_up(
    root: &Path,
    id: &JobId,
    seen: bool,
    environment: &Environment,
) -> Result<Run, Halt> {
    require_job(root, id)?;
    if load(root, id)?.kind.is_preparation() && !Verb::CatchUp.valid_in_preparation() {
        return Err(crate::job::error::Error::IsPreparation { id: id.to_string() }.into());
    }
    let lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::CatchUp,
        &environment.origin,
    )?;
    // What is approved in an origin while the step runs is left for the next one: the mark is the one
    // from before running, not the one from when it ends.
    let from = now_unix();
    let n = crate::links::news(root, id)?;
    if n.questions.is_empty() && n.origins.is_empty() {
        if !n.inaccessible.is_empty() {
            return Err(crate::links::error::Error::UnreadableOrigin {
                id: id.to_string(),
                origins: n.inaccessible.join(", "),
            }
            .into());
        }
        return Err(
            crate::job::cycle::error::Error::UpToDateWithoutNews { id: id.to_string() }.into(),
        );
    }
    let task = up_to_date_task(root, id, &n)?;
    let attachment = up_to_date_attachment(&n);
    let stage = load(root, id)?.stage();
    if stage == Stage::Closed {
        return Err(crate::job::cycle::error::Error::JobClosed { id: id.to_string() }.into());
    }
    super::super::rounds::grant_for_news(environment.owner(), root, id)?;
    let run = add_author_step(
        root,
        id,
        lock,
        AuthorStepRequest {
            name: "catch-up",
            task: &task,
            attachment: &attachment,
            seen,
            reopens: stage == Stage::Approved,
        },
        environment,
    )?;
    // The followed ones were already cleared when the author's prompt was assembled: clearing them
    // here would erase the ones that arrived while the step ran.
    for p in n.questions.iter().filter(|p| !p.contains('/')) {
        decisions_engine::mark_fixed(environment.owner(), root, id, p)?;
    }
    crate::links::take_up_to_date(environment.owner(), root, id, from)?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use orquesta_domain::decisions;
    use std::fs;
    use std::process::Command;

    fn repo_git(d: &Path) {
        fs::create_dir_all(d).unwrap();
        let state = Command::new("git")
            .arg("-C")
            .arg(d)
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(state.success());
    }

    #[test]
    fn up_to_date_task_names_marks_of_inherited_in_dependent() {
        let d = tempfile::tempdir().unwrap();
        let y = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n";
        let (origin, dep) = (d.path().join("o"), d.path().join("d"));
        let w = |root: &Path, id: &str, extra: &str| {
            let dir = orquesta_core::paths::Project::new(root).jobs().join(id);
            crate::store::test_support::write_to(&dir, "job.yaml", &format!("{y}{extra}"));
        };
        w(&origin, "t1", "");
        w(
            &dep,
            "dep",
            &format!(
                "part_of: [{{root: {}, project: p, job: t1}}]\n",
                origin.display()
            ),
        );
        decisions_engine::register(
            &orquesta_core::Owner::for_test(),
            &origin,
            &id("t1"),
            "author",
            vec![decisions::Question {
                id: Some("Q-1".into()),
                question: "How many?".into(),
                level: decisions::Level::Free,
                options: vec![],
                depends: "x".into(),
                inherits: None,
                is_discovered: None,
                answers: None,
            }],
            false,
        )
        .unwrap();
        decisions_engine::decide(
            &orquesta_core::Owner::for_test(),
            &origin,
            &id("t1"),
            "Q-1",
            decisions::Output::Answer("3".into()),
        )
        .unwrap();
        repo_git(&dep);
        // The same mark in the owner's project does not belong to this job.
        repo_git(&origin);
        fs::write(origin.join("o.md"), "ASSUMPTION(t1/Q-1)\n").unwrap();
        fs::write(dep.join("x.md"), "a\nASSUMPTION(t1/Q-1): three\n").unwrap();
        let n = crate::links::News {
            questions: vec!["t1/Q-1".into()],
            origins: Vec::new(),
            inaccessible: Vec::new(),
        };
        let task = up_to_date_task(&dep, &id("dep"), &n).unwrap();
        assert!(task.contains("Marks of t1/Q-1: x.md:2"), "{task}");
        assert!(!task.contains("o.md"), "{task}");
    }

    #[test]
    fn getting_up_to_date_is_rejected_in_a_preparation_job() {
        let d = tempfile::tempdir().unwrap();
        let dir = orquesta_core::paths::Project::new(d.path())
            .jobs()
            .join("prep");
        crate::store::test_support::write_to(
            &dir,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\npreparation: true\n",
        );
        let environment = orquesta_env::environment::Environment::new(
            d.path(),
            orquesta_env::origin::Origin::cli(),
            std::sync::Arc::new(orquesta_core::Owner::for_test()),
        );
        let e = catch_up(d.path(), &id("prep"), false, &environment).unwrap_err();
        assert!(
            matches!(&e, Halt::Failure(err) if matches!(
                &**err,
                crate::Error::Job(t) if matches!(**t, crate::job::error::Error::IsPreparation { .. })
            )),
            "{e}"
        );
    }
}
