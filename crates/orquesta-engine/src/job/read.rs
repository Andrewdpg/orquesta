use orquesta_domain::job::Job;

use crate::R;
use crate::store::{self, Plan};
use orquesta_core::JobId;
use orquesta_core::paths::OpenJob;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{Combination, StepView};
use orquesta_domain::verb::Verb;
use orquesta_domain::{combination, floor, structure};
use std::path::Path;

/// The step without the log's `NN-`: it is the name seen in a decision.
pub(super) fn log_step(name: &str) -> &str {
    name.split_once('-').map_or(name, |(_, p)| p)
}

/// The input validation of a job id, with the engine's error. It is what the edges use when the id
/// comes from outside.
pub fn verify_id(id: &str) -> R<JobId> {
    JobId::new(id).map_err(|_| crate::job::error::Error::InvalidId { id: id.to_string() }.into())
}

/// The job `id`, from a consistent read of its document (without the lock).
pub fn load(root: &Path, id: &JobId) -> R<Job> {
    Ok(store::load(root, id)?)
}

pub(super) fn read_structure(
    text: &str,
    diagrams: &structure::Diagrams,
) -> R<structure::Structure> {
    Ok(structure::read(text, diagrams)?)
}

/// The plan the person approved, if there is one. It does not look at the proposal: what was not
/// approved does not run. Having none approved is `None`; one that exists but cannot be read is an
/// error: it decides which questions halt, and "no plan" is not the same as "unreadable plan" (8r, A5).
pub fn approved_plan(root: &Path, id: &JobId) -> R<Option<Combination>> {
    let Some(text) = crate::store::plan(&Project::new(root).job(id), crate::store::Plan::Approved)?
    else {
        return Ok(None);
    };
    Ok(Some(crate::combination::read(root, &text)?))
}

pub(in crate::job) fn require(p: Verb, t: &Job, id: &JobId) -> R<()> {
    if t.kind.is_preparation() && !p.valid_in_preparation() {
        return Err(crate::job::error::Error::IsPreparation { id: id.to_string() }.into());
    }
    if t.allows(&p).discard(Discard::NotTheShape).is_some() {
        Ok(())
    } else {
        let (p, e) = (p.cycle_name().to_string(), t.stage().name().to_string());
        Err(crate::job::error::Error::StageDisallows {
            step: p,
            id: id.to_string(),
            stage: e,
        }
        .into())
    }
}

/// Interprets a job's plan. The error names the document and the plan.
pub(in crate::job) fn interpret_plan(
    root: &Path,
    t: &OpenJob,
    p: Plan,
    text: &str,
) -> R<Combination> {
    crate::combination::read(root, text).map_err(|source| {
        crate::job::error::Error::PlanUnreadable {
            path: store::path(t).join(p.name()),
            source: Box::new(source),
        }
        .into()
    })
}

/// The approved combination, if there is one.
pub(in crate::job) fn read_approved(root: &Path, t: &OpenJob) -> R<Option<Combination>> {
    store::plan(t, Plan::Approved)?
        .map(|text| interpret_plan(root, t, Plan::Approved, &text))
        .transpose()
}

/// The approval step at the cursor and the step whose output it approves, from the approved
/// combination. It reads the approved combination and, if it was left unreadable, copies the last
/// approved one. This is what allows approving an output waiting for approval without a broken file
/// leaving the job with no output.
pub fn require_approved(root: &Path, t: &OpenJob) -> R<Combination> {
    read_approved(root, t)?.ok_or_else(|| {
        crate::job::error::Error::NoApproved {
            id: t.id().to_string(),
        }
        .into()
    })
}

/// A step that can change the tree the baselines measure. Divergences and reviews write only to their
/// `.orquesta-*` directories, so they do not count.
pub(crate) fn is_writer(p: &combination::Step) -> bool {
    p.approval_of().is_none() && !floor::is_read(p)
}

#[cfg(test)]
mod tests {
    use crate::decisions as decisions_engine;
    use crate::job::cycle::common::require_no_open_short_question;
    use crate::job::lock::take_in_progress;
    use crate::job::persistence::save;
    use crate::job::{set_max_cost, validate_max_cost};
    use orquesta_domain::decisions;
    use orquesta_env::origin::Origin;
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use orquesta_domain::job::Stage;
    use std::fs;

    use crate::job::reopen_under_decisions;
    use orquesta_domain::harness::Harness;

    #[test]
    fn cost_cap_requires_engine_wherever_it_comes_from() {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(validate_max_cost(Some(bad)).is_err(), "{bad}");
        }
        validate_max_cost(Some(2.5)).unwrap();
        validate_max_cost(None).unwrap();

        let root = tempfile::tempdir().unwrap();
        let t = crate::store::test_support::job_from_yaml(
            "harness: claude\nmodel: m\ntask: t\nstage: ready\nauthor_session: s\n",
        );
        super::super::persistence::save(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            &t,
        )
        .unwrap();
        let e = set_max_cost(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Some(-1.0),
            &Origin::cli(),
        )
        .unwrap_err();
        assert_eq!(e.kind(), crate::Kind::Invalid);
        assert_eq!(load(root.path(), &id("t")).unwrap().max_cost(), None);
    }

    #[test]
    fn an_unreadable_job_is_not_reported_as_nonexistent() {
        let root = tempfile::tempdir().unwrap();
        let not_there = load(root.path(), &id("t")).unwrap_err();
        assert_eq!(not_there.kind(), crate::Kind::NotFound);
        assert!(
            not_there
                .message(orquesta_core::Locale::En)
                .contains("does not exist"),
            "{not_there}"
        );
        // A directory where `state.json` goes: it exists, but it cannot be read as a file.
        fs::create_dir_all(crate::store::path(&Project::new(root.path()).job(&id("t")))).unwrap();
        let illegible = load(root.path(), &id("t")).unwrap_err();
        assert_eq!(illegible.kind(), crate::Kind::Internal);
        assert!(illegible.to_string().contains("state.json"), "{illegible}");
    }

    #[test]
    fn an_inherited_open_short_blocks_proceeding_and_is_named() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        let trab = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n";
        for (name, extra) in [
            ("t1", String::new()),
            (
                "t2",
                format!(
                    "part_of: [{{root: {}, project: p, job: t1}}]\n",
                    r.display()
                ),
            ),
        ] {
            crate::store::test_support::write_to(
                &Project::new(r).job(&id(name)).dir(),
                "job.yaml",
                &format!("{trab}{extra}"),
            );
        }
        crate::store::test_support::write_old(
            &Project::new(r).job(&id("t1")),
            "decisions.yaml",
            "- {id: Q-1, question: q, level: free, depends: x, step: author, mark: open, unix: 1}\n",
        );
        // Not declared means free: it blocks nothing.
        require_no_open_short_question(r, &id("t2")).unwrap();
        crate::store::test_support::write_old(
            &Project::new(r).job(&id("t2")),
            "inherited.yaml",
            &format!(
                "- {{id: t1/Q-1, root: {}, level: short, step: author, depends: x}}\n",
                r.display()
            ),
        );
        let v = decisions_engine::current(r, &id("t2")).unwrap();
        assert_eq!(decisions::open_short(&v, None)[0].id, "t1/Q-1");
        let e = require_no_open_short_question(r, &id("t2")).unwrap_err();
        assert!(e.to_string().contains("t1/Q-1"), "{e}");
    }

    #[test]
    fn a_decision_does_not_reopen_archived_job_while_running() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        fs::create_dir_all(Project::new(r).job(&id("running")).dir()).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "t".into(),
                String::new(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = true;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        save(&orquesta_core::Owner::for_test(), r, &id("running"), &t).unwrap();
        let yaml = crate::store::path(&Project::new(r).job(&id("running")));
        let before = fs::read_to_string(&yaml).unwrap();

        let lock = take_in_progress(
            &orquesta_core::Owner::for_test(),
            r,
            &id("running"),
            crate::job::Operation::Run,
            &Origin::cli(),
        )
        .unwrap();
        reopen_under_decisions(
            &orquesta_core::Owner::for_test(),
            r,
            &id("running"),
            "decision",
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&yaml).unwrap(),
            before,
            "with a live run the state is not touched"
        );
        drop(lock);

        reopen_under_decisions(
            &orquesta_core::Owner::for_test(),
            r,
            &id("running"),
            "decision",
        )
        .unwrap();
        let t = load(r, &id("running")).unwrap();
        assert_eq!(t.stage(), Stage::Run);
        assert!(!t.archived);
    }

    #[test]
    fn an_id_cannot_leave_the_jobs_dir() {
        for bad in ["", ".", "..", "../x", "a/b", "a b"] {
            assert!(verify_id(bad).is_err(), "{bad:?}");
        }
        assert!(verify_id("acme-162_v2.1").is_ok());
    }
}
