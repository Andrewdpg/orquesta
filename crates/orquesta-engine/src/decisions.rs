//! Questions and decisions of a job: reading and writing `decisions.yaml` and `inherited.yaml`,
//! taking the lock, looking at the origins and searching for the marks `ASSUMPTION(<trabajo>/Q-n)` in
//! the code. The shapes and the pure rules live in `domain::decisions`.

pub mod error;
pub use error::Error;
mod inherited;
mod marks;
pub(crate) mod persistence;
mod registry;
mod reservation;

pub use inherited::{halts_step, load_inherited};
pub use marks::{current_marks, marks, marks_without_assumption};
pub use persistence::{current, load, read_questions};
pub use registry::decide;
pub(crate) use registry::{mark_fixed, mark_followed, register, require_text};
pub(crate) use reservation::{block_of, reserve_block};

/// A question from an earlier run cannot cut the next one: the step's directory is fixed and what
/// the old agent wrote is still there.
pub(crate) fn clear_questions(questions: Option<&std::path::PathBuf>) {
    use orquesta_core::Discardable;
    if let Some(dir) = questions {
        orquesta_core::file::delete_if_exists(dir.join(orquesta_core::paths::YAML_QUESTIONS))
            .ignore(orquesta_core::Discard::Cleanup); // ignored: cleanup of the previous run; rewritten anyway

        orquesta_core::file::delete_if_exists(dir.join(orquesta_core::paths::DECISION))
            .ignore(orquesta_core::Discard::Cleanup); // ignored: cleanup of the previous run; rewritten anyway
    }
}

#[cfg(test)]
mod tests {
    use orquesta_core::JobId;
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::inherited::save_inherited;
    fn path(root: &Path, id: &JobId) -> PathBuf {
        crate::store::path(&orquesta_core::paths::Project::new(root).job(id))
    }
    use super::*;
    use orquesta_domain::decisions::{
        Decision, Effect, Level, Mark, Output, Question, blocks, in_discovery, open_short,
    };
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// `file` is written as before (`.orquesta/jobs/<id>/…`) and goes to the state folder.
    fn write(root: &Path, file: &str, text: &str) {
        // The job, its decisions and inherited ones go to the state document.
        if let Some((t, name)) = file
            .strip_prefix(".orquesta/jobs/")
            .and_then(|r| r.split_once('/'))
            && ["job.yaml", "decisions.yaml", "inherited.yaml"].contains(&name)
        {
            let t = orquesta_core::paths::Project::new(root).job(&id(t));
            crate::store::test_support::write_old(&t, name, text);
            return;
        }
        let p = match file.strip_prefix(".orquesta/jobs/") {
            Some(rest) => orquesta_core::paths::Project::new(root).jobs().join(rest),
            None => root.join(file),
        };
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn repo(root: &Path) {
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(root)
                .status()
                .unwrap()
                .success()
        );
    }

    fn question(id: Option<&str>, level: Level) -> Question {
        Question {
            id: id.map(String::from),
            question: "Are snapshots kept?".into(),
            level,
            options: Vec::new(),
            depends: "the notes model".into(),
            inherits: None,
            is_discovered: None,
            answers: None,
        }
    }

    /// `dep` comes from `t1`, which has Q-1 and Q-2 open.
    fn with_origin(d: &Path) -> PathBuf {
        let dep = d.join("dep");
        write(
            d,
            ".orquesta/jobs/t1/job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n",
        );
        let mut dos = question(Some("Q-2"), Level::Short);
        dos.question = "Other?".into();
        register(
            &orquesta_core::Owner::for_test(),
            d,
            &id("t1"),
            "author",
            vec![question(Some("Q-1"), Level::Short), dos],
            false,
        )
        .unwrap();
        write(
            &dep,
            ".orquesta/jobs/dep/job.yaml",
            &format!(
                "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\npart_of: [{{root: {}, project: p, job: t1}}]\n",
                d.display()
            ),
        );
        dep
    }

    fn inherits(id: &str, level: Level) -> Question {
        Question {
            id: None,
            question: String::new(),
            level,
            options: Vec::new(),
            depends: "the design".into(),
            inherits: Some(id.into()),
            is_discovered: None,
            answers: None,
        }
    }

    #[test]
    fn declaring_inherited_does_not_create_own_question() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "author",
            vec![inherits("t1/Q-2", Level::Short)],
            false,
        )
        .unwrap();
        assert!(load(&dep, &id("dep")).unwrap().is_empty());
        let h = load_inherited(&dep, &id("dep")).unwrap();
        assert_eq!(
            (h[0].id.as_str(), h[0].level, h[0].step.as_str()),
            ("t1/Q-2", Level::Short, "author")
        );
    }

    #[test]
    fn answer_from_dependent_writes_to_owner() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        decide(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "t1/Q-1",
            Output::Answer("x".into()),
        )
        .unwrap();
        let t1 = load(d.path(), &id("t1")).unwrap();
        assert_eq!(t1[0].decision.as_deref(), Some("x"));
        assert!(load(&dep, &id("dep")).unwrap().is_empty());
        assert!(load_inherited(&dep, &id("dep")).unwrap().is_empty());
    }

    #[test]
    fn an_assumption_of_dependent_does_not_touch_owner() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        decide(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "t1/Q-1",
            Output::Assumption("s".into()),
        )
        .unwrap();
        assert_eq!(load(d.path(), &id("t1")).unwrap()[0].mark, Mark::Open);
        let v = current(&dep, &id("dep")).unwrap();
        let p = v.iter().find(|x| x.id == "t1/Q-1").unwrap();
        assert_eq!(
            (p.mark, p.decision.as_deref()),
            (Mark::Assumption, Some("s"))
        );
    }

    #[test]
    fn an_assumption_of_origin_is_inherited() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        decide(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "Q-1",
            Output::Assumption("s".into()),
        )
        .unwrap();
        assert!(load_inherited(&dep, &id("dep")).unwrap().is_empty());
        let v = current(&dep, &id("dep")).unwrap();
        let p = v.iter().find(|x| x.id == "t1/Q-1").unwrap();
        assert_eq!(
            (p.mark, p.decision.as_deref()),
            (Mark::Assumption, Some("s"))
        );
    }

    #[test]
    fn blocking_inherited_changes_level_and_research_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        decide(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "t1/Q-1",
            Output::Block {
                level: Some(Level::Partial),
            },
        )
        .unwrap();
        let h = load_inherited(&dep, &id("dep")).unwrap();
        assert_eq!(
            (h[0].id.as_str(), h[0].level, h[0].step.as_str()),
            ("t1/Q-1", Level::Partial, "")
        );
        let e = decide(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "t1/Q-1",
            Output::Research,
        )
        .unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("investigate it from `t1`"),
            "{e}"
        );
        let e = decide(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "t9/Q-1",
            Output::Delegate,
        )
        .unwrap_err();
        assert!(e.to_string().contains("t9/Q-1"), "{e}");
    }

    #[test]
    fn current_brings_origin_ones_with_dependent_level() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "author",
            vec![inherits("t1/Q-2", Level::Partial)],
            false,
        )
        .unwrap();
        let mut h = load_inherited(&dep, &id("dep")).unwrap();
        h[0].assumption = Some("I assume yes".into());
        save_inherited(&orquesta_core::Owner::for_test(), &dep, &id("dep"), &h).unwrap();
        let v = current(&dep, &id("dep")).unwrap();
        let p = |id: &str| v.iter().find(|x| x.id == id).unwrap();
        // Not declared: free and without a step. Declared: its level, its step and the assumption about the open one.
        assert_eq!(
            (p("t1/Q-1").level, p("t1/Q-1").step.as_str()),
            (Level::Free, "")
        );
        assert_eq!(
            (p("t1/Q-2").level, p("t1/Q-2").step.as_str()),
            (Level::Partial, "author")
        );
        assert_eq!(p("t1/Q-2").mark, Mark::Assumption);
        assert_eq!(p("t1/Q-2").decision.as_deref(), Some("I assume yes"));
        assert!(load(&dep, &id("dep")).unwrap().is_empty());
    }

    #[test]
    fn inherits_from_question_that_does_not_exist_fails() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        let e = register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "author",
            vec![inherits("t1/Q-9", Level::Short)],
            false,
        )
        .unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("does not inherit any question `t1/Q-9`"),
            "{e}"
        );
    }

    #[test]
    fn redeclaring_updates_level() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "author",
            vec![inherits("t1/Q-2", Level::Short)],
            false,
        )
        .unwrap();
        register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "other",
            vec![inherits("t1/Q-2", Level::Free)],
            false,
        )
        .unwrap();
        let h = load_inherited(&dep, &id("dep")).unwrap();
        assert_eq!(
            (h.len(), h[0].level, h[0].step.as_str()),
            (1, Level::Free, "author")
        );
    }

    #[test]
    fn read_questions_accepts_inherits_without_text() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "questions.yaml",
            "- inherits: t1/Q-2\n  level: partial\n  depends: x\n",
        );
        assert_eq!(
            read_questions(d.path()).unwrap()[0].inherits.as_deref(),
            Some("t1/Q-2")
        );
    }

    #[test]
    fn inherits_from_transitive_origin() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        // t1 comes from t0, which has Q-1.
        let y = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n";
        write(d.path(), ".orquesta/jobs/t0/job.yaml", y);
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t0"),
            "author",
            vec![question(Some("Q-1"), Level::Short)],
            false,
        )
        .unwrap();
        write(
            d.path(),
            ".orquesta/jobs/t1/job.yaml",
            &format!(
                "{y}part_of: [{{root: {}, project: p, job: t0}}]\n",
                d.path().display()
            ),
        );
        register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "author",
            vec![inherits("t0/Q-1", Level::Partial)],
            false,
        )
        .unwrap();
        assert_eq!(load_inherited(&dep, &id("dep")).unwrap()[0].id, "t0/Q-1");
    }

    #[test]
    fn a_registry_that_fails_does_not_write_inherited() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        let mut bad = question(Some("Q-1"), Level::Short);
        bad.id = Some("xx".into());
        let r = register(
            &orquesta_core::Owner::for_test(),
            &dep,
            &id("dep"),
            "author",
            vec![inherits("t1/Q-1", Level::Short), bad],
            false,
        );
        assert!(r.is_err());
        assert!(load_inherited(&dep, &id("dep")).unwrap().is_empty());
    }

    #[test]
    fn inherits_with_own_question_fields_is_form_error() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "questions.yaml",
            "- inherits: t1/Q-2\n  level: short\n  depends: x\n  options: [a]\n",
        );
        assert!(
            read_questions(d.path())
                .unwrap_err()
                .to_string()
                .contains("inherits")
        );
    }

    #[test]
    fn halts_step_only_with_open_owner() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        let q = inherits("t1/Q-2", Level::Short);
        let (hid, text) = halts_step(&dep, "dep", &q).unwrap().unwrap();
        assert_eq!((hid.as_str(), text.as_str()), ("t1/Q-2", "Other?"));
        let mut ds = load(d.path(), &id("t1")).unwrap();
        ds.iter_mut().find(|x| x.id == "Q-2").unwrap().mark = Mark::Answered;
        persistence::save(&orquesta_core::Owner::for_test(), d.path(), &id("t1"), &ds).unwrap();
        assert!(halts_step(&dep, "dep", &q).unwrap().is_none());
    }

    #[test]
    fn unreadable_owner_decisions_do_not_let_short_inherited_pass() {
        let d = tempfile::tempdir().unwrap();
        let dep = with_origin(d.path());
        let q = inherits("t1/Q-2", Level::Short);
        // The owner's state is there, but it is not read: before, it gave "does not block".
        let p = path(d.path(), &id("t1"));
        fs::remove_file(&p).unwrap();
        fs::create_dir_all(&p).unwrap();
        assert!(halts_step(&dep, "dep", &q).is_err());
    }

    fn mark(job: &str, id: &str) -> String {
        format!("ASSUMPTION({job}/{id})")
    }

    #[test]
    fn a_free_question_with_answer_is_registered() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("step");
        write(
            &dir,
            "questions.yaml",
            "- id: Q-1\n  question: \"Which area?\"\n  level: free\n  depends: \"the scope\"\n  answers: \" functional area \"\n",
        );
        let ps = read_questions(&dir).unwrap();
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "author",
            ps,
            false,
        )
        .unwrap();
        let x = &load(d.path(), &id("t1")).unwrap()[0];
        assert_eq!(x.level, Level::Free);
        assert_eq!(x.answers.as_deref(), Some("functional area"));
        assert_eq!(x.is_discovered, None);
    }

    #[test]
    fn researching_and_answering_together_is_form_error() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "questions.yaml",
            "- question: \"Something?\"\n  level: free\n  depends: \"x\"\n  is_discovered: \"the doc\"\n  answers: \"y\"\n",
        );
        let e = read_questions(d.path()).unwrap_err();
        assert!(
            e.to_string().contains("is_discovered") && e.to_string().contains("answers"),
            "{e}"
        );
    }

    #[test]
    fn reviewer_can_leave_one_free_and_its_short_drops_to_partial() {
        let d = tempfile::tempdir().unwrap();
        let mut other = question(Some("Q-2"), Level::Short);
        other.question = "Other?".into();
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "reviewer",
            vec![question(Some("Q-1"), Level::Free), other],
            true,
        )
        .unwrap();
        let x = load(d.path(), &id("t1")).unwrap();
        assert_eq!(x[0].level, Level::Free);
        assert_eq!(x[1].level, Level::Partial);
    }

    #[test]
    fn a_free_question_of_reviewer_with_same_id_does_not_overwrite_author() {
        let d = tempfile::tempdir().unwrap();
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "author",
            vec![question(Some("Q-1"), Level::Partial)],
            false,
        )
        .unwrap();
        let mut q = question(Some("Q-1"), Level::Free);
        q.question = "Something else?".into();
        let ids = register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "reviewer",
            vec![q],
            true,
        )
        .unwrap();
        assert_eq!(ids, ["Q-2"]);
        let x = load(d.path(), &id("t1")).unwrap();
        assert_eq!(x[0].level, Level::Partial);
        assert_eq!(x[1].level, Level::Free);
    }

    #[test]
    fn redeclaring_an_open_question_updates_its_data() {
        // A real case: a correction changed `is_discovered` to `answers` on questions that
        // already existed, with the same text. It is not another question: it is the same one, better described.
        let d = tempfile::tempdir().unwrap();
        let mut q = question(Some("Q-1"), Level::Partial);
        q.is_discovered = Some("Jira".into());
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "author",
            vec![q],
            false,
        )
        .unwrap();
        decide(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "Q-1",
            Output::Block {
                level: Some(Level::Free),
            },
        )
        .unwrap();
        let mut q = question(Some("Q-1"), Level::Partial);
        q.depends = "the kit".into();
        q.answers = Some("John Smith".into());
        let ids = register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "fix",
            vec![q],
            false,
        )
        .unwrap();
        assert_eq!(ids, ["Q-1"]);
        let x = load(d.path(), &id("t1")).unwrap();
        assert_eq!(x.len(), 1);
        assert_eq!(x[0].is_discovered, None);
        assert_eq!(x[0].answers.as_deref(), Some("John Smith"));
        assert_eq!(x[0].depends, "the kit");
        // The level was adjusted by the person: the agent does not overwrite it. Nor does it change owner.
        assert_eq!(x[0].level, Level::Free);
        assert_eq!(x[0].step, "author");
    }

    #[test]
    fn redeclaring_a_resolved_question_does_not_touch_it() {
        let d = tempfile::tempdir().unwrap();
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "author",
            vec![question(Some("Q-1"), Level::Partial)],
            false,
        )
        .unwrap();
        decide(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "Q-1",
            Output::Answer("yes".into()),
        )
        .unwrap();
        let mut q = question(Some("Q-1"), Level::Partial);
        q.answers = Some("John Smith".into());
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "fix",
            vec![q],
            false,
        )
        .unwrap();
        let x = load(d.path(), &id("t1")).unwrap();
        assert_eq!(x[0].mark, Mark::Answered);
        assert_eq!(x[0].answers, None);
    }

    #[test]
    fn without_file_there_are_no_questions() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            read_questions(&d.path().join("does-not-exist"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_question_without_depends_does_not_validate() {
        let d = tempfile::tempdir().unwrap();
        write(
            d.path(),
            "questions.yaml",
            "- id: Q-1\n  question: \"Something?\"\n  level: short\n",
        );
        let p = d.path().join("questions.yaml");
        let e = read_questions(d.path()).unwrap_err();
        assert!(e.to_string().contains(&p.display().to_string()), "{e}");
    }

    #[test]
    fn register_assigns_free_ids() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        assert_eq!(
            register(
                &orquesta_core::Owner::for_test(),
                root,
                &id("t1"),
                "author",
                vec![question(Some("Q-1"), Level::Short)],
                false
            )
            .unwrap(),
            ["Q-1"]
        );
        assert_eq!(
            register(
                &orquesta_core::Owner::for_test(),
                root,
                &id("t1"),
                "author",
                vec![question(None, Level::Partial)],
                false
            )
            .unwrap(),
            ["Q-2"]
        );
        let d = load(root, &id("t1")).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].id, "Q-2");
        assert_eq!(d[1].step, "author");
        assert_eq!(d[1].mark, Mark::Open);
    }

    #[test]
    fn other_step_id_passes_to_next_free() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let mut author = question(Some("Q-1"), Level::Short);
        author.question = "from the author".into();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![author],
            false,
        )
        .unwrap();
        let mut reviewer = question(Some("Q-1"), Level::Short);
        reviewer.question = "from the reviewer".into();
        let ids = register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "review",
            vec![reviewer],
            true,
        )
        .unwrap();
        assert_eq!(ids, vec!["Q-2"]);
        let ds = load(root, &id("t1")).unwrap();
        assert_eq!(ds.len(), 2);
        assert_eq!((ds[1].id.as_str(), ds[1].step.as_str()), ("Q-2", "review"));
    }

    #[test]
    fn a_repeated_id_with_other_question_is_error() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let mut first = question(Some("Q-1"), Level::Short);
        first.question = "first".into();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![first],
            false,
        )
        .unwrap();
        let mut second = question(Some("Q-01"), Level::Short);
        second.question = "something else".into();
        let e = register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![second],
            false,
        )
        .unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("job `t1`")
                && e.message(orquesta_core::Locale::En)
                    .contains("step `author`"),
            "{e}"
        );
        let ds = load(root, &id("t1")).unwrap();
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].question, "first");
    }

    #[test]
    fn a_repeated_id_with_same_question_does_not_duplicate() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![question(Some("Q-1"), Level::Short)],
            false,
        )
        .unwrap();
        assert_eq!(
            register(
                &orquesta_core::Owner::for_test(),
                root,
                &id("t1"),
                "author",
                vec![question(Some("Q-01"), Level::Short)],
                false
            )
            .unwrap(),
            ["Q-1"]
        );
        assert_eq!(load(root, &id("t1")).unwrap().len(), 1);
    }

    #[test]
    fn another_steps_open_question_is_not_asked_twice() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let o = orquesta_core::Owner::for_test();
        register(
            &o,
            root,
            &id("t1"),
            "a",
            vec![question(None, Level::Free)],
            false,
        )
        .unwrap();
        let mut again = question(None, Level::Short);
        again.question = "are  snapshots KEPT?".into();
        let ids = register(&o, root, &id("t1"), "b", vec![again], false).unwrap();
        assert_eq!(ids, ["Q-1"]);
        let ds = load(root, &id("t1")).unwrap();
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].level, Level::Short, "the asker is blocked by it");
        assert!(
            ds[0].depends.contains("also asked by step b"),
            "{}",
            ds[0].depends
        );
    }

    #[test]
    fn parallel_steps_get_their_own_block_of_ids() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let o = orquesta_core::Owner::for_test();
        let t = id("t1");
        reserve_block(&o, root, &t, "a").unwrap();
        reserve_block(&o, root, &t, "b").unwrap();
        reserve_block(&o, root, &t, "a").unwrap();
        let (a, b) = (
            block_of(root, &t, "a").unwrap().unwrap(),
            block_of(root, &t, "b").unwrap().unwrap(),
        );
        assert_eq!(a, (1, 10), "idempotent: the rerun keeps its block");
        assert_eq!(b, (11, 20));
        let mut qb = question(None, Level::Free);
        qb.question = "from b".into();
        let mut qa = question(None, Level::Free);
        qa.question = "from a".into();
        assert_eq!(
            register(&o, root, &t, "b", vec![qb], false).unwrap(),
            ["Q-11"]
        );
        assert_eq!(
            register(&o, root, &t, "a", vec![qa], false).unwrap(),
            ["Q-1"]
        );
        let mut late = question(None, Level::Free);
        late.question = "from c".into();
        assert_eq!(
            register(&o, root, &t, "c", vec![late], false).unwrap(),
            ["Q-21"]
        );
    }

    #[test]
    fn a_nearly_identical_question_from_another_step_is_merged() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let o = orquesta_core::Owner::for_test();
        let t = id("t1");
        let mut a = question(None, Level::Free);
        a.question = "Should the scholarship module keep the old snapshots after migration?".into();
        register(&o, root, &t, "a", vec![a], false).unwrap();
        let mut b = question(None, Level::Free);
        b.question = "Should the scholarship module keep old snapshots after the migration".into();
        assert_eq!(
            register(&o, root, &t, "b", vec![b], false).unwrap(),
            ["Q-1"]
        );
        let mut other = question(None, Level::Free);
        other.question =
            "Should the scholarship module drop the old snapshots before migration?".into();
        assert_eq!(
            register(&o, root, &t, "c", vec![other], false).unwrap(),
            ["Q-2"]
        );
    }

    #[test]
    fn a_question_about_the_outside_of_the_scope_is_born_closed() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let o = orquesta_core::Owner::for_test();
        let mut job = orquesta_domain::job::Job::new(
            orquesta_domain::harness::Harness::Claude,
            "m".into(),
            "t".into(),
            String::new(),
            orquesta_domain::job::RunStage::Run,
        );
        job.scope = job
            .scope
            .changed(&[], &["src/mobility".into()], &[])
            .unwrap();
        crate::job::persistence::save(&o, root, &id("t1"), &job).unwrap();
        let mut q = question(None, Level::Short);
        q.question = "Does src/mobility cache snapshots?".into();
        register(&o, root, &id("t1"), "a", vec![q], false).unwrap();
        let ds = load(root, &id("t1")).unwrap();
        assert_eq!(ds[0].mark, Mark::OutOfScope);
        assert!(ds[0].why.as_deref().unwrap().contains("src/mobility"));
    }

    #[test]
    fn automatic_ids_avoid_explicit_batch_ids() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![question(Some("Q-1"), Level::Short)],
            false,
        )
        .unwrap();
        assert_eq!(
            register(
                &orquesta_core::Owner::for_test(),
                root,
                &id("t1"),
                "author",
                vec![
                    question(None, Level::Partial),
                    question(Some("Q-2"), Level::Partial)
                ],
                false
            )
            .unwrap(),
            ["Q-3", "Q-2"]
        );
        let ids: Vec<_> = load(root, &id("t1"))
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(ids, ["Q-1", "Q-3", "Q-2"]);
    }

    fn plan_with(steps: &[&str]) -> orquesta_domain::combination::Combination {
        let t: String = steps
            .iter()
            .map(|p| {
                format!(
                    "  - name: {p}\n    harness: claude\n    model: m\n    session: new\n    task: t\n"
                )
            })
            .collect();
        crate::combination::read(std::path::Path::new("."), &format!("steps:\n{t}")).unwrap()
    }

    fn discoverable() -> Vec<Decision> {
        let d = tempfile::tempdir().unwrap();
        let mut p = question(Some("Q-1"), Level::Short);
        p.is_discovered = Some("the regulations".into());
        register(
            &orquesta_core::Owner::for_test(),
            d.path(),
            &id("t1"),
            "author",
            vec![p],
            false,
        )
        .unwrap();
        load(d.path(), &id("t1")).unwrap()
    }

    #[test]
    fn without_approved_plan_nothing_is_under_research() {
        let ds = discoverable();
        assert!(!in_discovery(&ds[0], None));
        assert!(blocks(&ds[0], None));
    }

    #[test]
    fn in_discovery_only_with_step_in_approved_plan() {
        let ds = discoverable();
        assert!(in_discovery(&ds[0], Some(&plan_with(&["discover-q-1"]))));
        assert!(!in_discovery(&ds[0], Some(&plan_with(&["write"]))));
        assert!(!blocks(&ds[0], Some(&plan_with(&["discover-q-1"]))));
    }

    #[test]
    fn a_free_question_never_blocks_and_an_answered_one_neither() {
        let mut ds = discoverable();
        ds[0].is_discovered = None;
        ds[0].level = Level::Free;
        assert!(!blocks(&ds[0], None));
        ds[0].level = Level::Short;
        ds[0].mark = Mark::Answered;
        assert!(!blocks(&ds[0], None));
        ds[0].mark = Mark::Open;
        ds[0].level = Level::Partial;
        assert!(blocks(&ds[0], None));
        assert!(open_short(&ds, None).is_empty());
    }

    #[test]
    fn a_researchable_short_whose_step_was_removed_is_open_short() {
        let ds = discoverable();
        assert_eq!(open_short(&ds, Some(&plan_with(&["write"]))).len(), 1);
        assert!(open_short(&ds, Some(&plan_with(&["discover-q-1"]))).is_empty());
    }

    #[test]
    fn reviewer_never_cuts() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "audit",
            vec![question(None, Level::Short)],
            true,
        )
        .unwrap();
        let ds = load(root, &id("t1")).unwrap();
        assert_eq!(ds[0].level, Level::Partial);
        assert!(open_short(&ds, None).is_empty());
    }

    #[test]
    fn marks_are_filtered_by_job() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        repo(root);
        let one = format!("fn x() {{}}\n// {}: x\n", mark("a", "Q-1"));
        let dos = format!("# {}: y\n", mark("b", "Q-1"));
        write(root, "one.rs", &one);
        write(root, "two.md", &dos);
        let m = marks(root, "a").unwrap();
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!(m["Q-1"], [("one.rs".to_string(), 2)]);
    }

    #[test]
    fn marks_do_not_repeat_same_line() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        repo(root);
        let line = format!("// {} and {}\n", mark("t1", "Q-1"), mark("t1", "Q-1"));
        write(root, "a.rs", &line);
        let m = marks(root, "t1").unwrap();
        assert_eq!(m["Q-1"], [("a.rs".to_string(), 1)]);
    }

    #[test]
    fn a_mark_of_an_open_question_is_mark_without_assumption() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        repo(root);
        with_one_question(root);
        write(
            root,
            "notes/x.md",
            &format!("a\n<!-- {} -->\n", mark("t1", "Q-1")),
        );
        write(root, "y.rs", &format!("// {}\n", mark("t1", "Q-9")));
        let m = marks_without_assumption(root, &id("t1")).unwrap();
        assert_eq!(
            m,
            ["Q-1 in notes/x.md:2 (open)", "Q-9 in y.rs:1 (no decision)"]
        );
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Assumption("1..n".into()),
        )
        .unwrap();
        let m = marks_without_assumption(root, &id("t1")).unwrap();
        assert_eq!(m, ["Q-9 in y.rs:1 (no decision)"]);
    }

    #[test]
    fn without_git_marks_give_error() {
        let d = tempfile::tempdir().unwrap();
        let e = marks(d.path(), "a").unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("git repo"),
            "{e}"
        );
    }

    fn with_one_question(root: &Path) {
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![question(None, Level::Partial)],
            false,
        )
        .unwrap();
    }

    #[test]
    fn confirm_assumption_asks_to_remove_marks() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        with_one_question(root);
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Assumption("1..n".into()),
        )
        .unwrap();
        let e = decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer("1..n".into()),
        )
        .unwrap();
        assert_eq!(e, Effect::Continue);
    }

    #[test]
    fn contradict_assumption_asks_to_fix() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        with_one_question(root);
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Assumption("1..n".into()),
        )
        .unwrap();
        let e = decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer("n..m".into()),
        )
        .unwrap();
        assert_eq!(e, Effect::Fix);
        assert_eq!(load(root, &id("t1")).unwrap()[0].history.len(), 2);
    }

    #[test]
    fn a_new_resolution_does_not_mark_fix() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        with_one_question(root);
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer("snapshot".into()),
        )
        .unwrap();
        assert_eq!(load(root, &id("t1")).unwrap()[0].fix_pending_unix, None);
    }

    #[test]
    fn a_change_marks_fix_and_marking_fixed_clears_it() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        with_one_question(root);
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer("one".into()),
        )
        .unwrap();
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer("two".into()),
        )
        .unwrap();
        assert!(load(root, &id("t1")).unwrap()[0].fix_pending_unix.is_some());
        mark_fixed(&orquesta_core::Owner::for_test(), root, &id("t1"), "Q-1").unwrap();
        assert_eq!(load(root, &id("t1")).unwrap()[0].fix_pending_unix, None);
    }

    #[test]
    fn a_nonexistent_question_does_not_write() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        with_one_question(root);
        let p = path(root, &id("t1"));
        let before = fs::read(&p).unwrap();
        let e = decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-9",
            Output::Answer("x".into()),
        )
        .unwrap_err();
        assert!(
            e.to_string().contains("t1") && e.to_string().contains("Q-9"),
            "{e}"
        );
        assert_eq!(fs::read(&p).unwrap(), before);
    }

    #[test]
    fn a_job_id_with_path_is_not_accepted() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        write(
            root,
            ".orquesta/escape/decisions.yaml",
            "- id: Q-1\n  question: x\n  level: partial\n  depends: y\n  step: author\n  mark: open\n  unix: 1\n",
        );
        let p = root.join(".orquesta/escape/decisions.yaml");
        let before = fs::read(&p).unwrap();
        // Since phase 8s the id is validated at the edge: the case no longer receives raw text, so the
        // rejection happens when validating, before reaching `Decide`.
        let e = crate::job::verify_id("../escape").unwrap_err();
        assert!(e.to_string().contains("../escape"), "{e}");
        assert_eq!(fs::read(&p).unwrap(), before);
    }

    #[test]
    fn confirm_assumption_ignores_spaces() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        with_one_question(root);
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Assumption("1..n".into()),
        )
        .unwrap();
        let e = decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer(" 1..n ".into()),
        )
        .unwrap();
        assert_eq!(e, Effect::Continue);
        assert_eq!(
            load(root, &id("t1")).unwrap()[0].decision.as_deref(),
            Some("1..n")
        );
    }

    #[test]
    fn blocking_returns_question_to_open() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![question(None, Level::Short)],
            false,
        )
        .unwrap();
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Answer("x".into()),
        )
        .unwrap();
        let e = decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Block {
                level: Some(Level::Partial),
            },
        )
        .unwrap();
        assert_eq!(e, Effect::Nothing);
        let d = load(root, &id("t1")).unwrap();
        assert_eq!(d[0].mark, Mark::Open);
        assert_eq!(d[0].decision, None);
        assert_eq!(d[0].level, Level::Partial);
    }

    #[test]
    fn leaving_it_open_can_change_level_in_any_direction() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "author",
            vec![question(None, Level::Partial)],
            false,
        )
        .unwrap();
        let b = |n| Output::Block { level: Some(n) };
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            b(Level::Free),
        )
        .unwrap();
        let x = load(root, &id("t1")).unwrap();
        assert_eq!(x[0].level, Level::Free);
        assert_eq!(x[0].mark, Mark::Open);
        assert_eq!(x[0].history.last().unwrap().level, Some(Level::Free));
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            b(Level::Short),
        )
        .unwrap();
        let x = load(root, &id("t1")).unwrap();
        assert_eq!(x[0].level, Level::Short);
        assert_eq!(x[0].history.last().unwrap().level, Some(Level::Short));
        // without level, it stays as it is and leaves no new change
        let n = x[0].history.len();
        decide(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t1"),
            "Q-1",
            Output::Block { level: None },
        )
        .unwrap();
        let x = load(root, &id("t1")).unwrap();
        assert_eq!((x[0].level, x[0].history.len()), (Level::Short, n));
    }
}
