fn id(s: &str) -> JobId {
    JobId::new(s).unwrap()
}

use super::*;
use std::fs;

fn line_of(p: &Pending) -> History {
    History {
        asked: p.asked.clone(),
        why: p.why.clone(),
        steps: p.requests(),
        outcome: HistoryOutcome::Pending,
        reason: None,
        unix: 1,
    }
}

/// Review 11, C2.3: two writers at the same time do not overwrite a pending request.
#[test]
fn simultaneous_pending_requests_are_not_lost() {
    let root = tempfile::tempdir().unwrap();
    let barrier = std::sync::Barrier::new(16);
    std::thread::scope(|s| {
        for n in 0..16 {
            let (root, barrier) = (root.path(), &barrier);
            s.spawn(move || {
                let p: Pending = serde_json::from_value(serde_json::json!({
                    "asked": format!("p{n}"), "why": "x", "steps": []
                }))
                .unwrap();
                barrier.wait();
                save_pending(
                    &orquesta_core::Owner::for_test(),
                    root,
                    &id("t"),
                    &p,
                    &line_of(&p),
                )
                .unwrap();
            });
        }
    });
    assert_eq!(read_pending(root.path(), &id("t")).unwrap().len(), 16);
}

/// Review 11, R1: `grow/` is mounted with write access in the container. A link that the agent
/// plants there cannot lead the host to write outside.
#[test]
fn history_does_not_follow_link_planted_by_agent() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("zshrc");
    fs::write(&victim, "# mio\n").unwrap();
    let id = id("t");
    let d = Project::new(root.path()).job(&id).grow();
    fs::create_dir_all(&d).unwrap();
    for name in ["historial.jsonl", "pendiente.yaml"] {
        std::os::unix::fs::symlink(&victim, d.join(name)).unwrap();
    }
    let p: Pending = serde_json::from_value(serde_json::json!({
        "asked": "c1", "why": "x", "steps": []
    }))
    .unwrap();
    resolve_pending(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id,
        &p,
        HistoryOutcome::Discarded,
        None,
    )
    .unwrap();
    save_pending(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id,
        &p,
        &line_of(&p),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&victim).unwrap(), "# mio\n");
}

#[test]
fn resolve_twice_same_pending_leaves_one_line() {
    let root = tempfile::tempdir().unwrap();
    let p: Pending = serde_json::from_value(serde_json::json!({
        "asked": "c1", "why": "needed", "steps": []
    }))
    .unwrap();
    resolve_pending(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        &p,
        HistoryOutcome::Discarded,
        None,
    )
    .unwrap();
    resolve_pending(
        &orquesta_core::Owner::for_test(),
        root.path(),
        &id("t"),
        &p,
        HistoryOutcome::Discarded,
        None,
    )
    .unwrap();
    assert_eq!(history(root.path(), &id("t")).len(), 1);
}

const AUTHOR: &str = "  - name: author
    harness: claude
    model: m
    session: new
    task: do
    writes: [docs/]
";
const REVIEW: &str = "  - name: review
    harness: claude
    model: m
    session: new
    task: review
    shape: review
    writes: [.orquesta-review/review/]
";
const READ: &str = "why: research is needed
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: research
    writes: [.orquesta-research/]
";
const WRITE: &str = "why: writing is needed
steps:
  - name: write-more
    harness: claude
    model: m
    session: new
    task: write
    writes: [docs/more/]
";

fn plan(steps: &str) -> Combination {
    crate::combination::read(Path::new("."), &format!("steps:\n{steps}")).unwrap()
}

fn request(text: &str) -> Request {
    read_request(text).unwrap()
}

fn started(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn context_in<'a>(root: &'a Path, asked: &'a str, started: &'a BTreeSet<String>) -> GrowInputs<'a> {
    GrowInputs {
        root,
        asked,
        started,
        unchanged: false,
        previous_alone: 0,
        with_max_cost: false,
        harness: Harness::Claude,
        model: "m",
        id: Box::leak(Box::new(id("t"))),
    }
}

fn context<'a>(asked: &'a str, started: &'a BTreeSet<String>) -> GrowInputs<'a> {
    context_in(Path::new("."), asked, started)
}

fn names(c: &Combination) -> Vec<&str> {
    c.steps().iter().map(|p| p.name.as_str()).collect()
}

#[test]
fn a_read_request_interleaves_after_the_one_that_asked() {
    let started = started(&["author"]);
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(READ);
    let cr = apply(&c, &p, &context("author", &started)).unwrap();
    assert_eq!(names(&cr.plan), ["author", "research", "review"]);
    assert_eq!(cr.added, ["research"]);
    assert!(cr.alone);

    let c = plan(
        "  - name: author
    harness: claude
    model: m
    session: new
    task: do
    writes: [docs/]
    depends_on: []
  - name: review
    harness: claude
    model: m
    session: new
    task: review
    shape: review
    writes: [.orquesta-review/review/]
    depends_on: [author]
",
    );
    let cr = apply(&c, &p, &context("author", &started)).unwrap();
    assert_eq!(names(&cr.plan), ["author", "research", "review"]);
    let deps = orquesta_domain::dag::build(&cr.plan).dependencies;
    assert!(deps["research"].contains(&"author".to_string()));
    assert!(deps["review"].contains(&"research".to_string()));
}

#[test]
fn before_adding_wait_in_another_branch() {
    let c = plan(
        "  - name: a
    harness: claude
    model: m
    session: new
    task: a
    writes: [.orquesta-a/]
    depends_on: []
  - name: requester
    harness: claude
    model: m
    session: new
    task: requester
    writes: [.orquesta-requester/]
    depends_on: []
  - name: target
    harness: claude
    model: m
    session: new
    task: target
    writes: [.orquesta-target/]
    depends_on: []
",
    );
    let p = request(
        "why: needed before
steps:
  - name: added
    harness: claude
    model: m
    session: new
    task: added
    writes: [.orquesta-added/]
    insert_before: [target]
",
    );
    let ini = started(&["requester"]);
    let cr = apply(&c, &p, &context("requester", &ini)).unwrap();
    let deps = orquesta_domain::dag::build(&cr.plan).dependencies;
    assert!(deps["added"].contains(&"requester".to_string()));
    assert!(deps["target"].contains(&"added".to_string()));
}

#[test]
fn before_started_step_does_not_satisfy() {
    let c = plan(
        "  - name: requester
    harness: claude
    model: m
    session: new
    task: requester
    writes: [.orquesta-requester/]
    depends_on: []
  - name: destino
    harness: claude
    model: m
    session: new
    task: destino
    writes: [.orquesta-destino/]
    depends_on: []
",
    );
    let p = request(
        "why: needed before
steps:
  - name: added
    harness: claude
    model: m
    session: new
    task: added
    writes: [.orquesta-added/]
    insert_before: [destino]
",
    );
    let ini = started(&["requester", "destino"]);
    let e = apply(&c, &p, &context("requester", &ini)).unwrap_err();
    assert!(
            e.message(orquesta_core::Locale::En).contains("`destino` already started: cannot insert a step before it; fixing it is a step that writes and goes as a proposal"),
            "{e}"
        );
}

#[test]
fn keep_going_asked_only_by_author() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(&READ.replace("research is needed", "research is needed\nkeep_going: true"));
    let ini = started(&["author", "review"]);
    let e = apply(&c, &p, &context("review", &ini)).unwrap_err();
    assert!(e.to_string().contains("sigo"), "{e}");
}

#[test]
fn keep_going_cannot_be_asked_by_other_job() {
    let c = plan(&format!(
        "{AUTHOR}  - name: other
    harness: claude
    model: m
    session: new
    task: other
    writes: [.orquesta-other/]
{REVIEW}"
    ));
    let p = request(&READ.replace("research is needed", "research is needed\nkeep_going: true"));
    let ini = started(&["author", "other"]);
    let e = apply(&c, &p, &context("other", &ini)).unwrap_err();
    assert!(e.to_string().contains("sigo"), "{e}");
}

#[test]
fn a_review_that_writes_is_not_alone() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(
        "why: writing is needed
steps:
  - name: fake-review
    harness: claude
    model: m
    session: new
    task: write
    shape: review
    writes: [docs/more/]
",
    );
    let ini = started(&["author"]);
    let cr = apply(&c, &p, &context("author", &ini)).unwrap();
    assert!(cr.plan.steps().iter().any(|q| q.name == "fake-review"));
    assert!(!cr.alone);
}

#[test]
fn an_answer_that_writes_is_not_alone() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(
        "why: writing is needed
steps:
  - name: answer
    harness: claude
    model: m
    session: new
    task: write
    shape: answer
    writes: [docs/more/]
",
    );
    let ini = started(&["author"]);
    let cr = apply(&c, &p, &context("author", &ini)).unwrap();
    assert!(!cr.alone);
}

#[test]
fn growth_in_dag_adds_its_review() {
    let c = plan(
        "  - name: author
    harness: claude
    model: m
    session: new
    task: author
    writes: [.orquesta-author/]
    depends_on: []
  - name: requester
    harness: claude
    model: m
    session: new
    task: requester
    writes: [.orquesta-requester/]
    depends_on: [author]
  - name: branch
    harness: claude
    model: m
    session: new
    task: branch
    writes: [.orquesta-branch/]
    depends_on: [author]
  - name: review-branch
    harness: claude
    model: m
    session: new
    task: review
    shape: review
    writes: [.orquesta-review/review-branch/]
    depends_on: [branch]
",
    );
    let p = request(WRITE);
    let ini = started(&["author", "requester"]);
    let cr = apply(&c, &p, &context("requester", &ini)).unwrap();
    assert!(!cr.alone);
    let deps = orquesta_domain::dag::build(&cr.plan).dependencies;
    let review = cr
        .plan
        .steps()
        .iter()
        .find(|q| {
            q.shape == DeclaredShape::Review
                && orquesta_domain::dag::reaches(&deps, &q.name, "write-more")
        })
        .expect("the new step has a review downstream");
    assert!(cr.added.contains(&review.name));
    assert_eq!(floor::check(&cr.plan), Ok(()));
}

#[test]
fn apply_uses_root_to_resolve_context() {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("project");
    fs::create_dir(&root).unwrap();
    let external = base.path().join("external");
    fs::create_dir(&external).unwrap();
    let c = crate::combination::read(&root, &format!("steps:\n{AUTHOR}{REVIEW}")).unwrap();
    let p = request(
        "why: context is needed
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: research
    writes: [.orquesta-research/]
    context: [../external]
",
    );
    let ini = started(&["author"]);
    let cr = apply(&c, &p, &context_in(&root, "author", &ini)).unwrap();
    let step = cr
        .plan
        .steps()
        .iter()
        .find(|q| q.name == "research")
        .unwrap();
    let expected = external
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(step.reads, [expected]);
}

#[test]
fn keep_going_adds_follow_up_and_its_review() {
    let external = tempfile::tempdir().unwrap();
    let c = plan(&format!("{AUTHOR}{REVIEW}"))
        .edit_steps(|steps| {
            let data = orquesta_domain::combination::StepData {
                reads: vec![external.path().to_string_lossy().into_owned()],
                ..orquesta_domain::combination::StepData::clone(&steps[0])
            };
            steps[0] = orquesta_domain::combination::Step::validate(data, &[], &[]).unwrap();
            Ok(())
        })
        .unwrap();
    let p = request(&READ.replace("research is needed", "research is needed\nkeep_going: true"));
    let ini = started(&["author"]);
    let cr = apply(&c, &p, &context("author", &ini)).unwrap();
    assert_eq!(
        names(&cr.plan),
        ["author", "research", "follow-up-author", "review"]
    );
    assert_eq!(cr.added, ["research", "follow-up-author"]);
    let s = cr
        .plan
        .steps()
        .iter()
        .find(|q| q.name == "follow-up-author")
        .unwrap();
    assert_eq!(s.agent().unwrap().session, Session::Author);
    assert_eq!(s.writes, Some(vec!["docs/".to_string()]));
    assert_eq!(s.reads, cr.plan.steps()[0].reads);
    assert!(!s.reads.is_empty());
    assert!(s.agent().unwrap().task.contains("research"));
    assert!(
        cr.plan.steps().last().unwrap().shape == DeclaredShape::Review,
        "the follow-up must end up reviewed"
    );
}

#[test]
fn without_changes_and_read_only_forces_keep_going() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(READ);
    let ini = started(&["author"]);
    let mut cx = context("author", &ini);
    cx.unchanged = true;
    let cr = apply(&c, &p, &cx).unwrap();
    assert!(cr.plan.steps().iter().any(|q| q.name == "follow-up-author"));
    assert!(cr.alone);
}

#[test]
fn a_writing_step_is_not_alone_and_carries_review() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(WRITE);
    let ini = started(&["author", "review"]);
    let cr = apply(&c, &p, &context("review", &ini)).unwrap();
    assert_eq!(
        names(&cr.plan),
        ["author", "review", "write-more", "review-2"]
    );
    assert!(!cr.alone);
    assert_eq!(cr.plan.steps().last().unwrap().shape, DeclaredShape::Review);
}

#[test]
fn read_room_without_max_cost_is_not_just() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(READ);
    let ini = started(&["author"]);
    let mut cx = context("author", &ini);
    cx.previous_alone = 3;
    assert!(!apply(&c, &p, &cx).unwrap().alone);
}

#[test]
fn with_max_cost_no_count_cap() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(READ);
    let ini = started(&["author"]);
    let mut cx = context("author", &ini);
    cx.previous_alone = 3;
    cx.with_max_cost = true;
    assert!(apply(&c, &p, &cx).unwrap().alone);
}

#[test]
fn without_changes_and_writing_holds() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(WRITE);
    let ini = started(&["author"]);
    let mut cx = context("author", &ini);
    cx.unchanged = true;
    let cr = apply(&c, &p, &cx).unwrap();
    assert!(!cr.alone);
    assert!(cr.retains);
}

#[test]
fn several_errors_come_together() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(
        "why: several
steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: repetido
    writes: [.orquesta-repetido/]
  - name: added
    harness: claude
    model: m
    session: new
    task: added
    writes: [.orquesta-added/]
    insert_before: [review]
",
    );
    let ini = started(&["author", "review"]);
    let e = apply(&c, &p, &context("author", &ini)).unwrap_err();
    assert!(e.to_string().contains("`author`"), "{e}");
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("already started"),
        "{e}"
    );
    assert!(e.to_string().contains("; "), "{e}");
}

#[test]
fn repeated_name_does_not_pass() {
    let c = plan(&format!("{AUTHOR}{REVIEW}"));
    let p = request(
        "why: repetido
steps:
  - name: research
    harness: claude
    model: m
    session: new
    task: one
    writes: [.orquesta-one/]
  - name: research
    harness: claude
    model: m
    session: new
    task: two
    writes: [.orquesta-two/]
",
    );
    let ini = started(&["author"]);
    let e = apply(&c, &p, &context("author", &ini)).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En).contains("research")
            && e.message(orquesta_core::Locale::En).contains("repeated"),
        "{e}"
    );
}

#[test]
fn read_error_joins_with_floor_errors() {
    // A request that breaks the graph (nonexistent dependency) and also leaves an agent step
    // without `writes`: before, both errors were returned together and that has to stay the same.
    let c = plan(
        "  - name: author
    harness: claude
    model: m
    session: new
    task: author
    writes: [.orquesta-author/]
    depends_on: []
  - name: review
    harness: claude
    model: m
    session: new
    task: review
    shape: review
    writes: [.orquesta-review/review/]
    depends_on: [author]
",
    );
    let p = request(
        "why: dos errores
steps:
  - name: nuevo
    harness: claude
    model: m
    session: new
    task: nuevo
    depends_on: [no-existe]
",
    );
    let ini = started(&["author"]);
    let e = apply(&c, &p, &context("author", &ini)).unwrap_err();
    let es = e.message(orquesta_core::Locale::En);
    assert!(es.contains("no-existe"), "{es}");
    assert!(es.contains("rule 2") && es.contains("`nuevo`"), "{es}");
    assert!(es.contains("; "), "{es}");
}

#[test]
fn example_of_growing_reads_as_request() {
    let p = read_request(floor::GROW_EXAMPLE).unwrap();
    assert_eq!(p.steps[0].name, "research-legal");
    assert!(!p.why.trim().is_empty());
    assert!(p.keep_going);
}
#[test]
fn history_result_would_be_same() {
    for (r, text) in [
        (HistoryOutcome::Pending, r#""pending""#),
        (HistoryOutcome::Applied, r#""applied""#),
        (HistoryOutcome::Discarded, r#""discarded""#),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), text);
    }
}
