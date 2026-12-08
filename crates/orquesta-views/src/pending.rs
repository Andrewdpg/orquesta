//! What is waiting on a person. It is derived from the job; it keeps no state of its own.
//!
//! It is the model that `orquesta pending` uses and, later, the UI: a single place decides what can be
//! done, with what evidence and what consequence. Without this, each surface would have to repeat the
//! rules of `orquesta_domain::verb::Verb::allowed_in` and would fall out of sync.
//!
//! Why the texts (`Text::new(en, es)`) live here and not in presentation: a pending item's reason and
//! consequence are what the CLI (`orquesta pending`) and the UI both say, in the same words and from the
//! same derivation; presentation only reshapes them for JSON. Moving them would split one explanation
//! across two crates that must stay in step.

use orquesta_core::{Discard, Discardable};
use orquesta_core::{JobId, Text};
use orquesta_domain::job::Stage;
use orquesta_domain::verb::Verb;
use orquesta_engine::job::{self, Row};
use std::path::Path;

mod sources;

pub use sources::{pending, pending_of};

/// A preparation job only admits the verbs that are valid in preparation. It is a rule of the job,
/// the same for every client; the use case validates the stage.
pub fn admits_kind(root: &Path, job: &JobId, verb: &Verb) -> orquesta_engine::R<()> {
    if let Some(t) = job::load(root, job).discard(Discard::Accessory)
        && t.kind.is_preparation()
        && !verb.valid_in_preparation()
    {
        return Err(job::Error::IsPreparation {
            id: job.to_string(),
        }
        .into());
    }
    Ok(())
}

/// What a person has to do for something to move forward.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    /// The job that asks for it.
    pub job: String,
    /// The label the job is grouped and filtered by, if it has one.
    pub module: Option<String>,
    /// The job's stage when the pending item was derived. The UI uses it so as not to confuse a halted
    /// gate with a combination ready to run: both ask for `run`.
    pub stage: Stage,
    pub action: Verb,
    /// Why it is waiting: the stage and the concrete fact that left it there.
    pub reason: Text,
    /// What to look at before deciding, relative to the project root.
    pub evidence: Vec<String>,
    /// What happens if it is done.
    pub consequence: Text,
    /// The other legal outcomes, so that the decision does not hide alternatives.
    pub alternatives: Vec<Alternative>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alternative {
    pub action: Verb,
    pub consequence: Text,
    /// The person has to confirm that they saw the baselines in red; the presentation adds the mark.
    pub seen: bool,
}

pub(super) fn base(
    f: &Row,
    action: Verb,
    reason: Text,
    evidence: Vec<String>,
    consequence: Text,
) -> Pending {
    Pending {
        job: f.id.to_string(),
        module: f.job.module.clone(),
        stage: f.job.stage(),
        action,
        reason,
        evidence,
        consequence,
        alternatives: vec![],
    }
}

pub(super) fn with(mut p: Pending, alternatives: Vec<Alternative>) -> Pending {
    p.alternatives = alternatives;
    p
}

pub(super) fn alt(action: Verb, consequence: Text) -> Alternative {
    Alternative {
        action,
        consequence,
        seen: false,
    }
}

pub(super) fn alt_seen(action: Verb, consequence: Text) -> Alternative {
    Alternative {
        action,
        consequence,
        seen: true,
    }
}

/// What to look at first: what broke or is stuck comes before what only has to be run.
pub(super) fn priority(e: Stage, a: &Verb) -> u8 {
    match (e, a) {
        (Stage::Halted, _) => 0,
        (_, Verb::Check) => 0,
        (Stage::Wait, _) => 1,
        (_, Verb::Decide { .. }) => 1,
        (_, Verb::CatchUp) => 2,
        (Stage::Proposal, _) => 3,
        (Stage::Paused, _) => 4,
        (Stage::Ready, _) => 5,
        (Stage::Run, _) => 6,
        (Stage::Approved, _) => 9,
        (Stage::Closed, _) => 10,
    }
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use orquesta_engine::decisions as engine_decisions;
    use orquesta_engine::job::{self};

    use orquesta_domain::baselines::Outcome;
    use orquesta_domain::decisions;
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn save(root: &Path, id: &JobId, stage: Stage) {
        save_with_baselines(root, id, stage, None);
    }

    fn save_with_baselines(
        root: &Path,
        id: &JobId,
        stage: Stage,
        baselines: Option<orquesta_domain::baselines::Last>,
    ) {
        // Any stage, as the disk would leave it (also `approved` or `closed`).
        // A finished stage carries its approval: without it, it is not a valid job.
        let approval = if stage.finished() {
            "approval: {by: x, unix: 1}\n"
        } else {
            ""
        };
        let mut t = orquesta_store::test_support::job_from_yaml(&format!(
            "harness: claude\nmodel: m\ntask: t\nstage: {}\nauthor_session: s\n{approval}",
            stage.name()
        ));
        t.baselines = baselines;
        let d = orquesta_core::paths::Project::new(root).job(id).dir();
        fs::create_dir_all(&d).unwrap();
        orquesta_store::test_support::save_job(root, id, &t);
    }

    fn decision(
        id: &str,
        mark: orquesta_domain::decisions::Mark,
    ) -> orquesta_domain::decisions::Decision {
        orquesta_domain::decisions::Decision {
            id: id.into(),
            question: "¿Se guardan snapshots?".into(),
            level: orquesta_domain::decisions::Level::Partial,
            options: vec!["snapshot".into(), "live".into()],
            depends: "the notes model".into(),
            is_discovered: None,
            answers: None,
            step: "author".into(),
            mark,
            decision: None,
            why: None,
            by: None,
            unix: 0,
            fix_pending_unix: None,
            continue_pending_unix: None,
            history: vec![],
        }
    }

    fn declare_baselines(root: &Path) {
        let d = root.join(".orquesta");
        fs::create_dir_all(&d).unwrap();
        fs::write(
            d.join("baselines.yaml"),
            "checks:\n  - { name: x, command: 'true' }\n",
        )
        .unwrap();
    }

    #[test]
    fn proposed_combination_asks_to_approve_it() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Proposal);
        orquesta_store::test_support::write_to(
            &orquesta_core::paths::Project::new(d.path())
                .jobs()
                .join("t"),
            "combination.yaml",
            "steps: []",
        );
        let p = pending(d.path()).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].action, Verb::ApproveCombination);
        assert!(p[0].evidence.iter().any(|e| e.ends_with("state.json")));
        assert_eq!(p[0].alternatives[0].action, Verb::RejectCombination);
    }

    #[test]
    fn job_with_live_lock_asks_nothing() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        assert_eq!(pending(d.path()).unwrap().len(), 1);
        let _lock = job::take_in_progress(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t"),
            orquesta_engine::job::Operation::Review,
            &orquesta_env::origin::Origin::cli(),
        )
        .unwrap();
        assert!(pending(d.path()).unwrap().is_empty());
    }

    #[test]
    fn halt_carries_reason_gate_left() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Halted);
        orquesta_store::test_support::modify_job(d.path(), &id("t"), |t| {
            t.halt(orquesta_core::Text::new(
                "the instrument passed too early",
                "el instrumento pasó antes de tiempo",
            ));
        });
        let p = pending(d.path()).unwrap();
        assert_eq!(p[0].action, Verb::Run);
        assert!(
            p[0].reason
                .get(orquesta_core::Locale::En)
                .contains("the instrument passed too early")
        );
        assert!(p[0].evidence.iter().any(|e| e.ends_with("state.json")));
    }

    #[test]
    fn approved_asks_to_close() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Approved);
        let p = pending(d.path()).unwrap();
        assert_eq!(p[0].action, Verb::Close);
    }

    #[test]
    fn order_puts_first_what_is_stuck() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("a-listo"), Stage::Ready);
        save(d.path(), &id("b-frenado"), Stage::Halted);
        save(d.path(), &id("c-propuesto"), Stage::Proposal);
        let ids: Vec<String> = pending(d.path())
            .unwrap()
            .into_iter()
            .map(|p| p.job)
            .collect();
        assert_eq!(ids, vec!["b-frenado", "c-propuesto", "a-listo"]);
    }

    #[test]
    fn baselines_that_could_not_run_ask_to_check() {
        let d = tempfile::tempdir().unwrap();
        let last_run = orquesta_domain::baselines::Last {
            outcome: Outcome::CouldNot {
                reason: orquesta_core::Text::new("java is missing", "falta java"),
                check: None,
            },
            unix: 0,
            already_red: None,
        };
        save_with_baselines(d.path(), &id("t"), Stage::Run, Some(last_run));
        declare_baselines(d.path());
        let p = pending(d.path()).unwrap();
        assert_eq!(p[0].action, Verb::Check);
        assert!(
            p[0].reason
                .get(orquesta_core::Locale::En)
                .contains("java is missing"),
            "{:?}",
            p[0].reason
        );
        assert!(
            p[0].alternatives
                .iter()
                .any(|a| a.action == Verb::ApproveJob)
        );
    }

    #[test]
    fn red_baselines_ask_to_proceed_with_alternatives() {
        let d = tempfile::tempdir().unwrap();
        let last_run = orquesta_domain::baselines::Last {
            outcome: Outcome::NotMet {
                reason: orquesta_core::Text::new("the tests fail", "los tests fallan"),
                check: None,
            },
            unix: 0,
            already_red: None,
        };
        save_with_baselines(d.path(), &id("t"), Stage::Run, Some(last_run));
        declare_baselines(d.path());
        let p = pending(d.path()).unwrap();
        assert_eq!(p[0].action, Verb::Continue);
        assert!(p[0].alternatives.iter().any(|a| a.action == Verb::Check));
        assert!(p[0].alternatives.iter().any(|a| a.action == Verb::Review));
        let approve = p[0]
            .alternatives
            .iter()
            .find(|a| a.action == Verb::ApproveJob)
            .expect("missing the approve alternative");
        assert!(approve.seen);
    }

    #[test]
    fn red_baselines_plan_asking_review_still_offers_it() {
        let d = tempfile::tempdir().unwrap();
        let last_run = orquesta_domain::baselines::Last {
            outcome: Outcome::NotMet {
                reason: orquesta_core::Text::new("the tests fail", "los tests fallan"),
                check: None,
            },
            unix: 0,
            already_red: None,
        };
        save_with_baselines(d.path(), &id("t"), Stage::Run, Some(last_run));
        orquesta_store::test_support::write_to(
            &orquesta_core::paths::Project::new(d.path())
                .jobs()
                .join("t"),
            "combination.yaml",
            "steps:\n  - {name: author, harness: claude, model: m, session: new, task: t, writes: [docs/]}\n",
        );
        declare_baselines(d.path());
        let p = pending(d.path()).unwrap();
        assert_eq!(p[0].action, Verb::Continue);
        assert!(
            p[0].alternatives.iter().any(|a| a.action == Verb::Review),
            "{p:?}"
        );
    }

    #[test]
    fn red_baselines_when_fixed_also_offer_review() {
        let d = tempfile::tempdir().unwrap();
        let last_run = orquesta_domain::baselines::Last {
            outcome: Outcome::NotMet {
                reason: orquesta_core::Text::new("the tests fail", "los tests fallan"),
                check: None,
            },
            unix: 0,
            already_red: None,
        };
        save_with_baselines(d.path(), &id("t"), Stage::Run, Some(last_run));
        declare_baselines(d.path());
        let p = pending(d.path()).unwrap();
        assert_eq!(p[0].action, Verb::Continue);
        assert!(p[0].alternatives.iter().any(|a| a.action == Verb::Review));
    }

    fn with_question(
        root: &Path,
        level: orquesta_domain::decisions::Level,
    ) -> orquesta_domain::decisions::Decision {
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Open);
        p.level = level;
        orquesta_store::test_support::save_decisions(root, &id("t"), &[p.clone()]);
        p
    }

    #[test]
    fn open_question_is_pending_to_decide() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Open);
        p.unix = now - 3600;
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &[p]);

        let ps = pending(d.path()).unwrap();
        let p = ps
            .iter()
            .find(|p| matches!(p.action, Verb::Decide { .. }))
            .expect("missing the pending decision");
        assert_eq!(
            p.action,
            Verb::Decide {
                question: "Q-1".into()
            }
        );
        assert!(
            p.reason
                .get(orquesta_core::Locale::En)
                .contains("open for 1h"),
            "{:?}",
            p.reason
        );
        assert!(
            p.reason
                .get(orquesta_core::Locale::En)
                .contains("¿Se guardan snapshots?"),
            "{:?}",
            p.reason
        );
        assert!(
            ps.iter().any(|p| p.action == Verb::ApproveJob),
            "a partial one does not block the normal step: {ps:?}"
        );
        let outputs = [
            Verb::DecideAnswer {
                question: "Q-1".into(),
            },
            Verb::DecideDelegate {
                question: "Q-1".into(),
            },
            Verb::DecideResearch {
                question: "Q-1".into(),
            },
            Verb::DecideBlock {
                question: "Q-1".into(),
            },
            Verb::DecideAssumption {
                question: "Q-1".into(),
            },
        ];
        for output in outputs {
            assert!(
                p.alternatives.iter().any(|a| a.action == output),
                "missing the output `{output:?}`: {:?}",
                p.alternatives
            );
        }
    }

    #[test]
    fn open_short_does_not_hide_plan_review() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Proposal);
        with_question(d.path(), orquesta_domain::decisions::Level::Short);
        let ps = pending(d.path()).unwrap();
        assert!(
            ps.iter().any(|p| matches!(p.action, Verb::Decide { .. })),
            "{ps:?}"
        );
        assert!(
            ps.iter().any(|p| p.action == Verb::ApproveCombination),
            "the short one does not hide the plan: {ps:?}"
        );
    }

    #[test]
    fn free_form_is_not_pending_from_start() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        with_question(d.path(), orquesta_domain::decisions::Level::Free);
        let ps = pending(d.path()).unwrap();
        assert!(
            !ps.iter().any(|p| matches!(p.action, Verb::Decide { .. })),
            "{ps:?}"
        );
    }

    #[test]
    fn new_resolution_does_not_ask_to_fix() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        with_question(d.path(), orquesta_domain::decisions::Level::Partial);
        engine_decisions::decide(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t"),
            "Q-1",
            decisions::Output::Answer("snapshot".into()),
        )
        .unwrap();
        let ps = pending(d.path()).unwrap();
        let up_to_date: Vec<_> = ps.iter().filter(|p| p.action == Verb::CatchUp).collect();
        assert_eq!(up_to_date.len(), 1, "{ps:?}");
        assert!(
            up_to_date[0]
                .reason
                .get(orquesta_core::Locale::En)
                .contains("Q-1"),
            "{:?}",
            up_to_date[0].reason
        );
    }

    #[test]
    fn resolved_decision_asks_to_catch_up_even_if_author_interrupted() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Assumption);
        p.decision = Some("snapshot".into());
        p.continue_pending_unix = Some(2);
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &[p]);
        let ps = pending(d.path()).unwrap();
        let follow_up = ps
            .iter()
            .find(|p| p.action == Verb::CatchUp)
            .expect("there is a pending catch-up");
        assert!(
            follow_up
                .reason
                .get(orquesta_core::Locale::En)
                .contains("Q-1"),
            "{:?}",
            follow_up.reason
        );
        assert!(
            !ps.iter().any(|p| p.action == Verb::Review),
            "does not offer to review an interrupted author: {ps:?}"
        );
    }

    #[test]
    fn interrupted_step_resumes_instead_of_adding_follow_up() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Halted);
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Assumption);
        p.decision = Some("snapshot".into());
        p.continue_pending_unix = Some(2);
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &[p]);
        let ps = pending(d.path()).unwrap();
        assert!(!ps.iter().any(|p| p.action == Verb::CatchUp), "{ps:?}");
        assert!(ps.iter().any(|p| p.action == Verb::Run), "{ps:?}");
    }

    #[test]
    fn changed_decision_asks_to_fix() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Answered);
        p.decision = Some("new".into());
        p.fix_pending_unix = Some(2);
        p.history = vec![orquesta_domain::decisions::Change {
            mark: orquesta_domain::decisions::Mark::Assumption,
            decision: Some("vieja".into()),
            by: None,
            unix: 1,
            level: None,
        }];
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &[p]);

        let ps = pending(d.path()).unwrap();
        assert!(ps.iter().any(|p| p.action == Verb::CatchUp), "{ps:?}");
        assert!(
            !ps.iter().any(|p| p.action == Verb::Fix),
            "a decision fix replaces the normal fix: {ps:?}"
        );
    }

    #[test]
    fn changed_free_form_asks_to_fix() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Answered);
        p.level = orquesta_domain::decisions::Level::Free;
        p.decision = Some("new".into());
        p.fix_pending_unix = Some(2);
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &[p]);
        let ps = pending(d.path()).unwrap();
        assert!(ps.iter().any(|p| p.action == Verb::CatchUp), "{ps:?}");
        assert!(!ps.iter().any(|p| p.action == Verb::Fix), "{ps:?}");
    }

    #[test]
    fn ten_answers_and_one_change_give_one_pending() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Run);
        let mut ds: Vec<_> = (1..=9)
            .map(|n| {
                let mut p = decision(
                    &format!("Q-{n}"),
                    orquesta_domain::decisions::Mark::Answered,
                );
                p.decision = Some("x".into());
                p.continue_pending_unix = Some(2);
                p
            })
            .collect();
        let mut c = decision("Q-10", orquesta_domain::decisions::Mark::Answered);
        c.decision = Some("y".into());
        c.fix_pending_unix = Some(2);
        ds.push(c);
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &ds);
        let ps = pending(d.path()).unwrap();
        let up_to_date = ps.iter().filter(|p| p.action == Verb::CatchUp).count();
        assert_eq!(up_to_date, 1, "{ps:?}");
        assert_eq!(ps.len(), 1, "replaces the normal follow-up: {ps:?}");
    }

    #[test]
    fn approved_job_with_updates_has_pending() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Approved);
        let mut p = decision("Q-1", orquesta_domain::decisions::Mark::Answered);
        p.decision = Some("x".into());
        p.continue_pending_unix = Some(2);
        orquesta_store::test_support::save_decisions(d.path(), &id("t"), &[p]);
        let ps = pending(d.path()).unwrap();
        assert!(ps.iter().any(|p| p.action == Verb::CatchUp), "{ps:?}");
    }

    #[test]
    fn halted_by_question_asks_to_decide_before_running() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), &id("t"), Stage::Halted);
        orquesta_store::test_support::modify_job(d.path(), &id("t"), |t| {
            t.halt(orquesta_core::Text::new(
                "waiting for the decision on Q-1: review",
                "esperan la decisión de Q-1: review",
            ));
        });
        orquesta_store::test_support::save_decisions(
            d.path(),
            &id("t"),
            &[decision("Q-1", orquesta_domain::decisions::Mark::Open)],
        );
        let ps = pending(d.path()).unwrap();
        assert!(matches!(ps[0].action, Verb::Decide { .. }), "{ps:?}");
        assert!(ps.iter().any(|p| p.action == Verb::Run), "{ps:?}");
    }

    fn decision_with_unix(
        id: &str,
        mark: orquesta_domain::decisions::Mark,
        unix: u64,
    ) -> orquesta_domain::decisions::Decision {
        let mut d = decision(id, mark);
        d.unix = unix;
        d
    }

    fn repo_git(root: &Path) {
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(root)
                .status()
                .unwrap()
                .success()
        );
    }

    fn origin(root: &Path, t: &str) -> orquesta_domain::links::Origin {
        orquesta_domain::links::Origin {
            root: root.to_string_lossy().into_owned(),
            project: "p".into(),
            job: t.into(),
            seen: None,
        }
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn snapshot(root: &Path, id: &JobId, unix: u64, files: &[(&str, &str)]) {
        use orquesta_core::paths::Project;
        let f = orquesta_engine::links::OriginSnapshot {
            unix,
            files: files
                .iter()
                .map(|(a, t)| {
                    (
                        a.to_string(),
                        orquesta_engine::links::Content::Text(t.to_string()),
                    )
                })
                .collect(),
        };
        for (a, t) in files {
            write(root, a, t);
        }
        let p = Project::new(root).job(id).approved();
        fs::write(p, serde_json::to_string(&f).unwrap()).unwrap();
    }

    fn trab(
        root: &Path,
        id: &JobId,
        origins: &[orquesta_domain::links::Origin],
        up_to_date: u64,
        approved: Option<u64>,
    ) {
        let dir = orquesta_core::paths::Project::new(root).job(id).dir();
        fs::create_dir_all(&dir).unwrap();
        let mut y =
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n".to_string();
        if !origins.is_empty() {
            y.push_str(&format!(
                "part_of: {}\n",
                serde_json::to_string(origins).unwrap()
            ));
        }
        orquesta_store::test_support::write_to(&dir, "job.yaml", &y);
        let mut t = orquesta_engine::job::load(root, id).unwrap();
        t.up_to_date_unix = up_to_date;
        if let Some(unix) = approved {
            t.approve(orquesta_domain::job::Approval {
                by: "x".into(),
                unix,
                failing_baselines: None,
                unconfirmed: Vec::new(),
            });
        }
        orquesta_store::test_support::save_job(root, id, &t);
    }

    fn with_origin_up_to_date() -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().canonicalize().unwrap();
        repo_git(&r);
        trab(&r, &id("t1"), &[], 1, Some(10));
        snapshot(&r, &id("t1"), 10, &[("doc.md", "old\n")]);
        trab(&r, &id("t2"), &[origin(&r, "t1")], 1, None);
        orquesta_engine::links::take_up_to_date(
            &orquesta_core::Owner::for_test(),
            &r,
            &id("t2"),
            10,
        )
        .unwrap();
        (d, r)
    }

    #[test]
    fn own_questions_to_apply_are_new() {
        let (_d, r) = with_origin_up_to_date();
        let mut d = decision_with_unix("Q-1", orquesta_domain::decisions::Mark::Answered, 20);
        d.continue_pending_unix = Some(20);
        orquesta_store::test_support::save_decisions(&r, &id("t2"), &[d]);
        assert_eq!(
            orquesta_engine::links::news(&r, &id("t2"))
                .unwrap()
                .questions,
            vec!["Q-1".to_string()]
        );
    }

    #[test]
    fn chosen_assumption_over_inherited_asks_to_catch_up() {
        use orquesta_domain::decisions::{Effect, Mark, Output};
        let (_d, r) = with_origin_up_to_date();
        let mut open = decision_with_unix("Q-1", Mark::Open, 5);
        open.decision = None;
        orquesta_store::test_support::save_decisions(&r, &id("t1"), &[open]);
        assert!(
            orquesta_engine::links::news(&r, &id("t2"))
                .unwrap()
                .questions
                .is_empty()
        );
        let e = engine_decisions::decide(
            &orquesta_core::Owner::for_test(),
            &r,
            &id("t2"),
            "t1/Q-1",
            Output::Assumption("s".into()),
        )
        .unwrap();
        assert_eq!(e, Effect::Continue);
        assert_eq!(
            orquesta_engine::links::news(&r, &id("t2"))
                .unwrap()
                .questions,
            vec!["t1/Q-1".to_string()]
        );
        let ps = pending(&r).unwrap();
        assert!(
            ps.iter()
                .any(|p| p.job == "t2" && p.action == Verb::CatchUp),
            "{ps:?}"
        );
        orquesta_engine::links::take_up_to_date(
            &orquesta_core::Owner::for_test(),
            &r,
            &id("t2"),
            u64::MAX / 2,
        )
        .unwrap();
        let e = engine_decisions::decide(
            &orquesta_core::Owner::for_test(),
            &r,
            &id("t2"),
            "t1/Q-1",
            Output::Assumption("s".into()),
        )
        .unwrap();
        assert_eq!(e, Effect::Nothing);
        assert!(
            orquesta_engine::links::news(&r, &id("t2"))
                .unwrap()
                .questions
                .is_empty()
        );
    }

    #[test]
    fn unreadable_origin_stays_visible() {
        let (_d, r) = with_origin_up_to_date();
        let up_to_date = |r: &Path| {
            pending(r)
                .unwrap()
                .into_iter()
                .find(|p| p.job == "t2" && p.action == Verb::CatchUp)
        };
        assert!(up_to_date(&r).is_none());
        fs::remove_dir_all(orquesta_core::paths::Project::new(&r).job(&id("t1")).dir()).unwrap();
        let p = up_to_date(&r).expect("the lost origin is visible");
        assert!(
            p.reason
                .get(orquesta_core::Locale::En)
                .contains("cannot read the origin `t1`")
                && p.reason
                    .get(orquesta_core::Locale::En)
                    .contains(&r.display().to_string()),
            "{:?}",
            p.reason
        );
    }
}
