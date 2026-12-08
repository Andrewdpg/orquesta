use crate::job::instructions::{mark_instructions, question_instructions, reviewer_instructions};
fn id(s: &str) -> JobId {
    JobId::new(s).unwrap()
}

use super::*;

fn discoverable(root: &Path) {
    decisions_engine::register(
        &orquesta_core::Owner::for_test(),
        root,
        &id("t"),
        "author",
        vec![decisions::Question {
            id: Some("Q-1".into()),
            question: "What average?".into(),
            level: decisions::Level::Short,
            options: vec![],
            depends: "the requirements".into(),
            inherits: None,
            is_discovered: Some("the regulations".into()),
            answers: None,
        }],
        false,
    )
    .unwrap();
    let d = root.join(crate::job::steps::discovery_dir("t", "Q-1"));
    fs::create_dir_all(&d).unwrap();
    fs::write(
        d.join("decision.yaml"),
        "id: Q-1\ndecision: \"3.5\"\nwhy: art. 4\n",
    )
    .unwrap();
}

fn author_prompt() -> String {
    question_instructions(
        Path::new("/x"),
        &id("t"),
        ".orquesta/jobs/t/questions/a",
        &[],
        true,
        None,
    )
}

#[test]
fn prompt_lists_open_inherited() {
    let d = tempfile::tempdir().unwrap();
    let y = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n";
    let w = |id: &str, extra: &str| {
        let dir = orquesta_core::paths::Project::new(d.path()).jobs().join(id);
        crate::store::test_support::write_to(&dir, "job.yaml", &format!("{y}{extra}"));
    };
    w("t1", "");
    w(
        "dep",
        &format!(
            "part_of: [{{root: {}, project: p, job: t1}}]\n",
            d.path().display()
        ),
    );
    discoverable_in(d.path(), &id("t1"));
    let p = question_instructions(d.path(), &id("dep"), ".orquesta/x", &[], true, None);
    assert!(
        p.contains("inherits: <job>/Q-n") && p.contains("- t1/Q-1: What average?"),
        "{p}"
    );
}

#[test]
fn inherited_marks_are_searched_in_dependent_with_owner() {
    let d = tempfile::tempdir().unwrap();
    let y = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n";
    let (origin, dep) = (d.path().join("o"), d.path().join("d"));
    let w = |root: &Path, id: &str, extra: &str| {
        fs::create_dir_all(root).unwrap();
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
    discoverable_in(&origin, &id("t1"));
    decisions_engine::decide(
        &orquesta_core::Owner::for_test(),
        &dep,
        &id("dep"),
        "t1/Q-1",
        decisions::Output::Answer("3".into()),
    )
    .unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dep)
            .status()
            .unwrap()
            .success()
    );
    fs::write(dep.join("x.md"), "ASSUMPTION(t1/Q-1): three\n").unwrap();
    let ds = decisions_engine::current(&dep, &id("dep")).unwrap();
    let m = mark_instructions(&dep, "dep", &ds, None, true);
    assert!(m.contains("- t1/Q-1 (answered): x.md:1"), "{m}");
    let p = question_instructions(&dep, &id("dep"), ".orquesta/x", &ds, true, None);
    assert!(p.contains("ASSUMPTION(<job>/Q-n)"), "{p}");
}

fn discoverable_in(root: &Path, id: &JobId) {
    decisions_engine::register(
        &orquesta_core::Owner::for_test(),
        root,
        id,
        "author",
        vec![decisions::Question {
            id: Some("Q-1".into()),
            question: "What average?".into(),
            level: decisions::Level::Short,
            options: vec![],
            depends: "x".into(),
            inherits: None,
            is_discovered: None,
            answers: None,
        }],
        false,
    )
    .unwrap();
}

#[test]
fn author_prompt_does_not_order_to_proceed_with_assumptions() {
    let p = author_prompt();
    assert!(!p.contains("Carry on with"), "{p}");
    assert!(p.contains("# short | partial | free"), "{p}");
    assert!(p.contains("answers"), "{p}");
    assert!(
        p.contains("Do not carry on with an assumption the person did not choose"),
        "{p}"
    );
    assert!(p.contains("Every doubt you leave open"), "{p}");
}

#[test]
fn author_prompt_explains_when_discovered() {
    let p = author_prompt();
    assert!(p.contains("with what it has mounted"), "{p}");
    assert!(p.contains("Jira without credentials"), "{p}");
}

#[test]
fn reviewer_receives_marks_without_assumption_and_new_findings() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(r)
            .status()
            .unwrap()
            .success()
    );
    fs::write(r.join("a.md"), "x ASSUMPTION(t/Q-4)\n").unwrap();
    let p = reviewer_instructions(r, &id("t"), "d", &[], None);
    assert!(p.contains("Q-4 in a.md:1 (no decision)"), "{p}");
    assert!(p.contains("without its `Q-n`"), "{p}");
    assert!(p.contains("whose level does not fit"), "{p}");
    assert!(p.contains("whose source is out of reach"), "{p}");
}

#[test]
fn what_was_researched_stays_researched() {
    let root = tempfile::tempdir().unwrap();
    discoverable(root.path());
    apply_discovery(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        "Q-1",
    )
    .unwrap();
    let d = &decisions_engine::load(root.path(), &id("t")).unwrap()[0];
    assert_eq!(d.mark, decisions::Mark::Researched);
    assert_eq!(d.decision.as_deref(), Some("3.5"));
}

#[test]
fn a_research_without_answer_can_return_who_answers() {
    let root = tempfile::tempdir().unwrap();
    discoverable(root.path());
    let y = root
        .path()
        .join(crate::job::steps::discovery_dir("t", "Q-1"))
        .join("decision.yaml");
    fs::write(
        y,
        "id: Q-1\ndecision: \"\"\nwhy: not written\nanswers: John Smith\n",
    )
    .unwrap();
    apply_discovery(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        "Q-1",
    )
    .unwrap();
    let d = &decisions_engine::load(root.path(), &id("t")).unwrap()[0];
    assert_eq!(d.mark, decisions::Mark::Open);
    assert_eq!(d.is_discovered, None);
    assert_eq!(d.answers.as_deref(), Some("John Smith"));
}

#[test]
fn if_researched_cannot_be_applied_returns_to_person() {
    let root = tempfile::tempdir().unwrap();
    discoverable(root.path());
    return_to_person(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        "Q-1",
        None,
        "the disk broke".into(),
    )
    .unwrap();
    let d = &decisions_engine::load(root.path(), &id("t")).unwrap()[0];
    assert_eq!(d.mark, decisions::Mark::Open);
    assert_eq!(d.is_discovered, None);
    assert_eq!(d.why.as_deref(), Some("the disk broke"));
}

#[test]
fn agent_does_not_overwrite_answer_no_longer_open() {
    let root = tempfile::tempdir().unwrap();
    discoverable(root.path());
    decisions_engine::decide(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        "Q-1",
        decisions::Output::Answer("4.0".into()),
    )
    .unwrap();
    let mut ds = decisions_engine::load(root.path(), &id("t")).unwrap();
    let applied = apply_decision_in(
        &mut ds,
        "t",
        AgentAnswer {
            step: "research",
            mark: decisions::Mark::Researched,
            allowed: &[decisions::Mark::Open],
            pid: "Q-1",
            decision: "3.5".into(),
            why: Some("art. 4".into()),
        },
    )
    .unwrap();
    assert!(!applied);
    assert_eq!(ds[0].mark, decisions::Mark::Answered);
    assert_eq!(ds[0].decision.as_deref(), Some("4.0"));
}

#[test]
fn if_person_answered_earlier_their_answer_wins() {
    let root = tempfile::tempdir().unwrap();
    discoverable(root.path());
    decisions_engine::decide(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        "Q-1",
        decisions::Output::Answer("4.0".into()),
    )
    .unwrap();
    apply_discovery(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        "Q-1",
    )
    .unwrap();
    let d = &decisions_engine::load(root.path(), &id("t")).unwrap()[0];
    assert_eq!(d.mark, decisions::Mark::Answered);
    assert_eq!(d.decision.as_deref(), Some("4.0"));
}
