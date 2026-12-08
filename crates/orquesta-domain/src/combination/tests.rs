use super::*;
use orquesta_core::{Discard, Discardable};
use std::path::{Path, PathBuf};

struct Root(PathBuf);

impl Root {
    fn path(&self) -> &Path {
        &self.0
    }
}

fn root() -> Root {
    Root(PathBuf::from("/proyecto"))
}

fn read(root: &Path, text: &str) -> crate::R<Combination> {
    read_for_test(root, text)
}

const VALID: &str = "steps:
  - name: instrument
    harness: claude
    model: m
    session: new
    task: write the tests
    writes: [tests/, .orquesta-instrument/]
    instrument: true
  - name: author
    harness: claude
    model: m
    session: new
    task: implement
    measures: instrument
    mutation: cargo mutants {files}
    after:
      - name: lint
        command: cargo clippy
        wait: pass
      - name: exit-two
        command: exit 2
        wait:
          code: 2
";

#[test]
fn combination_in_json_is_also_read() {
    let text = r#"{"steps":[{"name":"author","harness":"claude","model":"m","session":"new","task":"t","writes":["src/"]}]}"#;
    assert!(
        read(root().path(), text)
            .discard(Discard::NotTheShape)
            .is_some()
    );
}

#[test]
fn valid_combination_is_read() {
    let c = read(root().path(), VALID).unwrap();
    assert_eq!(c.steps().len(), 2);
    assert!(
        matches!(c.steps()[0].kind, StepKind::Instrument { .. })
            && c.steps()[1].measurement().unwrap().measured.as_deref() == Some("instrument")
    );
    assert_eq!(c.steps()[1].after[0].name, "lint");
    assert_eq!(c.steps()[1].after[1].wait, crate::check::Wait::Code(2));
}

#[test]
fn rejects_paths_outside_project_or_operator() {
    for bad in [
        "../x",
        "/etc",
        ".orquesta/x",
        ".git",
        "a/../../b",
        "src/.git/config",
    ] {
        let text = VALID.replace("[tests/, .orquesta-instrument/]", &format!("[\"{bad}\"]"));
        let e = read(root().path(), &text).unwrap_err();
        assert!(e.to_string().contains(bad), "{bad}: {e}");
    }
    let freezes = VALID.replace(
        "measures: instrument",
        "measures: instrument\n    freezes: [../fuera]",
    );
    assert!(
        read(root().path(), &freezes)
            .unwrap_err()
            .to_string()
            .contains("../fuera")
    );
}

#[test]
fn rejects_unknown_fields_and_repeated_names() {
    assert!(
        read(
            root().path(),
            &VALID.replace("instrument: true", "instrument: true\n    sandbox: true")
        )
        .discard(Discard::NotTheShape)
        .is_none()
    );
    let repeated = VALID.replace("name: author", "name: instrument");
    assert!(
        read(root().path(), &repeated)
            .unwrap_err()
            .to_string()
            .contains("instrument")
    );
    assert!(
        read(
            root().path(),
            &VALID.replace("name: author", "name: Author X")
        )
        .unwrap_err()
        .to_string()
        .contains("Author X")
    );
    assert!(
        read(root().path(), "steps: []\n")
            .discard(Discard::NotTheShape)
            .is_none()
    );
}

#[test]
fn measures_and_mutation_require_their_step() {
    let e = read(
        root().path(),
        &VALID.replace("measures: instrument", "measures: x"),
    )
    .unwrap_err();
    assert!(e.to_string().contains("x"), "{e}");
    let without_measures = VALID.replace("    measures: instrument\n", "");
    assert!(
        read(root().path(), &without_measures)
            .unwrap_err()
            .to_string()
            .contains("mutation")
    );
    let without_marker = VALID.replace("cargo mutants {files}", "cargo mutants");
    assert!(
        read(root().path(), &without_marker)
            .unwrap_err()
            .to_string()
            .contains("{files}")
    );
    let in_middle = VALID.replace("  - name: author", "  - name: other\n    harness: claude\n    model: m\n    session: new\n    task: t\n  - name: author");
    let c = read(root().path(), &in_middle).unwrap();
    assert_eq!(
        c.steps()[2].measurement().unwrap().measured.as_deref(),
        Some("instrument")
    );
    let in_middle_true = in_middle.replace("measures: instrument", "measures: true");
    let c = read(root().path(), &in_middle_true).unwrap();
    assert_eq!(
        c.steps()[2].measurement().unwrap().measured.as_deref(),
        Some("instrument")
    );
    let with_true = VALID.replace("measures: instrument", "measures: true");
    let c = read(root().path(), &with_true).unwrap();
    assert_eq!(
        c.steps()[1].measurement().unwrap().measured.as_deref(),
        Some("instrument")
    );
    let overlaps = VALID.replace(
        "measures: instrument",
        "measures: instrument\n    writes: [src/]\n    freezes: [src]",
    );
    assert!(
        read(root().path(), &overlaps)
            .unwrap_err()
            .to_string()
            .contains("src")
    );
    let without_dir = VALID.replace("[tests/, .orquesta-instrument/]", "[tests/]");
    assert!(
        read(root().path(), &without_dir)
            .unwrap_err()
            .to_string()
            .contains(".orquesta-instrument")
    );
    let experiment = VALID.replace(
        "measures: instrument",
        "measures: instrument\n    experiment: true",
    );
    assert!(
        read(root().path(), &experiment).unwrap().steps()[1]
            .measurement()
            .unwrap()
            .is_experiment
    );
    let without_measure = VALID
        .replace("    mutation: cargo mutants {files}\n", "")
        .replace("measures: instrument", "experiment: true");
    let e = read(root().path(), &without_measure).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("step `author`")
            && e.message(orquesta_core::Locale::En)
                .contains("`experiment`")
            && e.message(orquesta_core::Locale::En)
                .contains("floor rule 3"),
        "{e}"
    );
    assert!(
        read_manifest("paths: []\nbuild: x\nrun: y\n")
            .unwrap_err()
            .to_string()
            .contains("paths")
    );
    assert!(
        read_manifest("paths: [../x]\nbuild: x\nrun: y\n")
            .unwrap_err()
            .to_string()
            .contains("../x")
    );
}

#[test]
fn author_session_and_review_form_require_their_own() {
    let only_author = "steps:\n  - name: a\n    harness: claude\n    model: m\n    session: author\n    task: t\n";
    assert!(
        read(root().path(), only_author)
            .unwrap_err()
            .to_string()
            .contains("session")
    );
    let review = VALID.replace("mutation: cargo mutants {files}", "shape: review");
    assert!(
        read(root().path(), &review)
            .unwrap_err()
            .to_string()
            .contains("shape: review")
    );
}

#[test]
fn divergence_asks_three_known_distinct_approaches_and_runs_alone() {
    let step = |extra: &str| {
        format!(
            "steps:\n  - name: idea\n    harness: claude\n    model: m\n    session: new\n    task: t\n{extra}"
        )
    };
    let ok = step("    divergence: [generalize, change-deliverable, eliminate]\n");
    assert_eq!(
        read(root().path(), &ok).unwrap().steps()[0]
            .divergence_mode()
            .unwrap()
            .1
            .len(),
        3
    );
    let cases = [
        ("    divergence: [generalize, eliminate]\n", "at least 3"),
        ("    divergence: []\n", "at least 3"),
        (
            "    divergence: [generalize, eliminate, generalize]\n",
            "`generalize` is repeated",
        ),
        (
            "    divergence: [generalize, eliminate, magia]\n",
            "`magia` does not exist",
        ),
        (
            "    divergence: [generalize, eliminate, minimal]\n    instrument: true\n    writes: [.orquesta-instrument/]\n",
            "`instrument`",
        ),
        (
            "    divergence: [generalize, eliminate, minimal]\n    shape: review\n",
            "`shape`",
        ),
        (
            "    divergence: [generalize, eliminate, minimal]\n    writes: [docs/]\n",
            "`writes`",
        ),
    ];
    for (extra, expected) in cases {
        let e = read(root().path(), &step(extra)).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("step `idea`")
                && e.message(orquesta_core::Locale::En).contains(expected),
            "{extra}: {}",
            e.message(orquesta_core::Locale::En)
        );
    }
    let with_measures = VALID.replace(
        "measures: instrument",
        "measures: instrument\n    divergence: [generalize, eliminate, minimal]",
    );
    assert!(
        read(root().path(), &with_measures)
            .unwrap_err()
            .to_string()
            .contains("`measures`")
    );
    // A divergence step is not the author: what follows cannot resume its session.
    let author_after = format!(
        "{ok}  - name: b\n    harness: claude\n    model: m\n    session: author\n    task: t\n"
    );
    assert!(
        read(root().path(), &author_after)
            .unwrap_err()
            .to_string()
            .contains("session: author")
    );
}

#[test]
fn map_divergence_asks_three_approaches_and_runs_alone() {
    let step = |extra: &str| {
        format!(
            "steps:\n  - name: map\n    harness: claude\n    model: m\n    session: new\n    task: t\n{extra}"
        )
    };
    let ok = step("    map_divergence: [actors, risks, dependencies, money, time]\n");
    let c = read(root().path(), &ok).unwrap();
    assert_eq!(c.steps()[0].divergence_mode().unwrap().1.len(), 5);
    assert!(!c.steps()[0].is_author());
    let cases = [
        (
            "    map_divergence: [actors, risks]\n",
            "`map_divergence` needs at least 3",
        ),
        (
            "    map_divergence: [actors, risks, actors]\n",
            "`actors` is repeated",
        ),
        // The approaches of one mode are not valid in the other.
        (
            "    map_divergence: [actors, risks, generalize]\n",
            "`generalize` does not exist",
        ),
        (
            "    map_divergence: [actors, risks, money]\n    divergence: [generalize, eliminate, minimal]\n",
            "cannot be used with `divergence`",
        ),
        (
            "    map_divergence: [actors, risks, money]\n    instrument: true\n    writes: [.orquesta-instrument/]\n",
            "`instrument`",
        ),
        (
            "    map_divergence: [actors, risks, money]\n    shape: review\n",
            "`shape`",
        ),
        (
            "    map_divergence: [actors, risks, money]\n    writes: [docs/]\n",
            "`writes`",
        ),
    ];
    for (extra, expected) in cases {
        let e = read(root().path(), &step(extra)).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("step `map`")
                && e.message(orquesta_core::Locale::En).contains(expected),
            "{extra}: {e}"
        );
    }
    assert!(
        read(
            root().path(),
            &step("    divergence: [actors, risks, money]\n")
        )
        .unwrap_err()
        .message(orquesta_core::Locale::En)
        .contains("`actors` does not exist")
    );
    let with_measures = VALID.replace(
        "measures: instrument",
        "measures: instrument\n    map_divergence: [actors, risks, money]",
    );
    let e = read(root().path(), &with_measures).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("`map_divergence` cannot be used with `measures`"),
        "{e}"
    );
    let author_after = format!(
        "{ok}  - name: b\n    harness: claude\n    model: m\n    session: author\n    task: t\n"
    );
    assert!(
        read(root().path(), &author_after)
            .unwrap_err()
            .to_string()
            .contains("session: author")
    );
    let approved =
        format!("{ok}  - name: b\n    approves: map\n    map_divergence: [actors, risks, money]\n");
    assert!(
        read(root().path(), &approved)
            .unwrap_err()
            .message(orquesta_core::Locale::En)
            .contains("step `b`")
    );
}

// The map divergence, whoever joins it, a person's approval, and the research.
const WITH_RESEARCH: &str = "steps:
  - name: ideas
    harness: claude
    model: m
    session: new
    task: t
    map_divergence: [actors, risks, money]
  - name: map
    harness: claude
    model: m
    session: new
    task: t
    writes: [.orquesta-map/]
    proposes_map: true
  - name: approve-map
    approves: map
  - name: research
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/understanding/research/]
    researches: map
";

#[test]
fn proposing_map_and_researching_it_require_their_own() {
    let c = read(root().path(), WITH_RESEARCH).unwrap();
    // `map.yaml` is what the step produces, so the approval has something to show.
    assert_eq!(c.steps()[1].produces, vec![".orquesta-map/map.yaml"]);
    assert_eq!(
        c.steps()[1].map_file().as_deref(),
        Some(".orquesta-map/map.yaml")
    );
    // Neither of the two is the author: a later `session: author` would have no one to resume.
    assert!(!c.steps()[1].is_author() && !c.steps()[3].is_author());
    let without_approval = WITH_RESEARCH.replace("  - name: approve-map\n    approves: map\n", "");
    let cases = [
        (
            WITH_RESEARCH.replace("[.orquesta-map/]", "[a/, b/]"),
            "map",
            "a single directory",
        ),
        (
            WITH_RESEARCH.replace("    writes: [.orquesta-map/]\n", ""),
            "map",
            "a single directory",
        ),
        (
            WITH_RESEARCH.replace(
                "proposes_map: true",
                "proposes_map: true\n    shape: review",
            ),
            "map",
            "`shape`",
        ),
        (
            WITH_RESEARCH.replace(
                "proposes_map: true",
                "proposes_map: true\n    proposes_structure: true",
            ),
            "map",
            "`proposes_structure`",
        ),
        // It goes right after the map divergence: it is the one that joins its proposals.
        (
            WITH_RESEARCH.replace(
                "map_divergence: [actors, risks, money]",
                "divergence: [generalize, eliminate, minimal]",
            ),
            "map",
            "right after",
        ),
        (
            WITH_RESEARCH.replace("researches: map", "researches: nobody"),
            "research",
            "`researches: nobody`",
        ),
        (
            WITH_RESEARCH.replace("researches: map", "researches: ideas"),
            "research",
            "`researches: ideas`",
        ),
        (without_approval, "research", "`approves: map`"),
        (
            WITH_RESEARCH.replace("[docs/understanding/research/]", "[a/, b/]"),
            "research",
            "a single directory",
        ),
        (
            WITH_RESEARCH.replace(
                "researches: map",
                "researches: map\n    produces: [docs/understanding/research/x.md]",
            ),
            "research",
            "`produces`",
        ),
        (
            WITH_RESEARCH.replace("researches: map", "researches: map\n    shape: review"),
            "research",
            "`shape`",
        ),
        (
            WITH_RESEARCH.replace("approves: map", "approves: map\n    researches: map"),
            "approve-map",
            "`propone_map/investiga`",
        ),
    ];
    for (text, step, expected) in cases {
        let e = read(root().path(), &text).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains(&format!("step `{step}`"))
                && e.message(orquesta_core::Locale::En).contains(expected),
            "{expected}: {e}"
        );
    }
    let author_after = format!(
        "{WITH_RESEARCH}  - name: b\n    harness: claude\n    model: m\n    session: author\n    task: t\n"
    );
    assert!(
        read(root().path(), &author_after)
            .unwrap_err()
            .to_string()
            .contains("session: author")
    );
}

// An author that produces `docs/x.md`, a person's approval, and a step that follows.
const WITH_APPROVAL: &str = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/]
    produces: [docs/x.md]
  - name: approval
    approves: author
  - name: second
    harness: claude
    model: m
    session: author
    task: t
";

#[test]
fn approval_step_does_not_run_agent_and_approves_earlier_producing_step() {
    let c = read(root().path(), WITH_APPROVAL).unwrap();
    assert!(matches!(
        &c.steps()[1].kind,
        StepKind::Approval { approves } if approves == "author"
    ));
    assert_eq!(c.steps()[0].produces, vec!["docs/x.md"]);
    assert!(c.steps()[1].agent().is_none() && c.steps()[0].agent().is_some());
    let cases = [
        (
            WITH_APPROVAL.replace("approves: author", "approves: nobody"),
            "`approves: nobody`",
        ),
        (
            WITH_APPROVAL.replace("approves: author", "approves: second"),
            "`approves: second`",
        ),
        (
            WITH_APPROVAL.replace("approves: author", "approves: author\n    task: approve"),
            "`task`",
        ),
        (
            WITH_APPROVAL.replace("approves: author", "approves: author\n    harness: claude"),
            "`harness`",
        ),
        (
            WITH_APPROVAL.replace("    produces: [docs/x.md]\n", ""),
            "does not declare `produces`",
        ),
    ];
    for (text, expected) in cases {
        let e = read(root().path(), &text).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains("step `approval`")
                && e.message(orquesta_core::Locale::En).contains(expected),
            "{expected}: {e}"
        );
    }
    // A step that runs an agent still needs its own fields.
    let without_task = WITH_APPROVAL.replace("    task: t\n    writes", "    writes");
    let e = read(root().path(), &without_task).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("step `author`")
            && e.message(orquesta_core::Locale::En).contains("`task`"),
        "{e}"
    );
}

#[test]
fn what_step_produces_stays_inside_what_it_writes() {
    let e = read(
        root().path(),
        &WITH_APPROVAL.replace("[docs/x.md]", "[src/x.md]"),
    )
    .unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En)
            .contains("step `author`")
            && e.message(orquesta_core::Locale::En).contains("src/x.md")
            && e.to_string().contains("writes"),
        "{e}"
    );
    let e = read(
        root().path(),
        &WITH_APPROVAL.replace("[docs/x.md]", "[docs/../x.md]"),
    )
    .unwrap_err();
    assert!(e.to_string().contains("docs/../x.md"), "{e}");
    // Without `writes`, the step writes the whole project: it may produce anywhere inside it.
    assert!(
        read(
            root().path(),
            &WITH_APPROVAL
                .replace("    writes: [docs/]\n", "")
                .replace("[docs/x.md]", "[src/x.md]")
        )
        .discard(Discard::NotTheShape)
        .is_some()
    );
}

// One step proposes the structure, a person approves it, and another writes the deliverable with it.
const WITH_STRUCTURE: &str = "steps:
  - name: structure
    harness: claude
    model: m
    session: new
    task: t
    writes: [proposal/]
    proposes_structure: true
  - name: approval
    approves: structure
  - name: write
    harness: claude
    model: m
    session: author
    task: t
    writes: [docs/]
    structure: structure
    deliverable: docs/design
";

#[test]
fn proposer_of_structure_is_not_deliverable_author() {
    // If it were, `session: author` would resume the one that proposed and not the one that wrote,
    // and the floor would never see a deliverable.
    let c = read(
        root().path(),
        &WITH_STRUCTURE.replace("    session: author\n", "    session: new\n"),
    )
    .unwrap();
    assert!(!c.steps()[0].is_author() && c.steps()[2].is_author());
    let e = read(root().path(), WITH_STRUCTURE).unwrap_err();
    assert!(
        e.to_string().contains("write") && e.to_string().contains("session: author"),
        "{e}"
    );
}

#[test]
fn proposing_structure_and_writing_with_it_require_their_own() {
    let c = read(
        root().path(),
        &WITH_STRUCTURE.replace("    session: author\n", "    session: new\n"),
    )
    .unwrap();
    // `structure.yaml` is what the step produces, so the approval has something to show.
    assert_eq!(c.steps()[0].produces, vec!["proposal/structure.yaml"]);
    assert_eq!(
        c.steps()[0].structure_file().as_deref(),
        Some("proposal/structure.yaml")
    );
    assert_eq!(
        c.steps()[2].declared_deliverable().unwrap().1,
        "docs/design"
    );
    let without_approval =
        WITH_STRUCTURE.replace("  - name: approval\n    approves: structure\n", "");
    let cases = [
        (
            WITH_STRUCTURE.replace("[proposal/]", "[a/, b/]"),
            "structure",
            "a single directory",
        ),
        (
            WITH_STRUCTURE.replace("    writes: [proposal/]\n", ""),
            "structure",
            "a single directory",
        ),
        (
            WITH_STRUCTURE.replace("structure: structure", "structure: nobody"),
            "write",
            "`structure: nobody`",
        ),
        (
            WITH_STRUCTURE.replace("structure: structure", "structure: approval"),
            "write",
            "`structure: approval`",
        ),
        (without_approval, "write", "`approves: structure`"),
        (
            WITH_STRUCTURE.replace("deliverable: docs/design", "deliverable: src/design"),
            "write",
            "src/design",
        ),
        (
            WITH_STRUCTURE.replace("deliverable: docs/design", "deliverable: ../fuera"),
            "write",
            "../fuera",
        ),
        (
            WITH_STRUCTURE.replace("    deliverable: docs/design\n", ""),
            "write",
            "`deliverable`",
        ),
        (
            WITH_STRUCTURE.replace("    structure: structure\n", ""),
            "write",
            "`structure`",
        ),
        (
            WITH_STRUCTURE.replace(
                "proposes_structure: true",
                "proposes_structure: true\n    shape: review",
            ),
            "structure",
            "`shape`",
        ),
    ];
    for (text, step, expected) in cases {
        let e = read(root().path(), &text).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En)
                .contains(&format!("step `{step}`"))
                && e.message(orquesta_core::Locale::En).contains(expected),
            "{expected}: {e}"
        );
    }
}

#[test]
fn invalid_deliverable_path_keeps_field_in_message() {
    // The old message wrapped the path as `step `n`: `deliverable`: ...`; the variant must reproduce
    // it whole, not just the cause.
    let text = WITH_STRUCTURE
        .replace("    session: author\n", "    session: new\n")
        .replace("deliverable: docs/design", "deliverable: ../fuera");
    let e = read(root().path(), &text)
        .unwrap_err()
        .message(orquesta_core::Locale::En);
    assert_eq!(
        e,
        "step `write`: `deliverable`: the path `../fuera` must be relative, inside the project, and outside `.orquesta` and `.git`"
    );
}

#[test]
fn old_combination_with_phase_is_not_read() {
    let text = WITH_STRUCTURE
        .replace("    session: author\n", "    session: new\n")
        .replace(
            "    proposes_structure: true\n",
            "    proposes_structure: true\n    phase: design\n",
        );
    let e = read(root().path(), &text).unwrap_err();
    assert!(e.to_string().contains("phase"), "{e}");
}

#[test]
fn plan_with_dependencies_is_validated_and_keeps_its_edges() {
    let text = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: b, writes: [docs/b/], depends_on: []}\n  - {name: c, harness: claude, model: m, session: new, task: c, writes: [docs/c/], depends_on: [a, b]}\n";
    let c = read(root().path(), text).unwrap();
    assert_eq!(
        c.steps()[2].depends_on.as_ref().unwrap(),
        &["a".to_string(), "b".to_string()]
    );
    let g = crate::dag::build(&c);
    assert_eq!(g.waves, vec![vec!["a", "b"], vec!["c"]]);

    let cycle = text.replace(
        "task: a, writes: [docs/a/], depends_on: []",
        "task: a, writes: [docs/a/], depends_on: [c]",
    );
    assert!(
        read(root().path(), &cycle)
            .unwrap_err()
            .message(orquesta_core::Locale::En)
            .contains("cycle"),
        "{}",
        read(root().path(), &cycle).unwrap_err()
    );
    let clash = text
        .replace("writes: [docs/b/]", "writes: [docs/a/b/]")
        .replace("depends_on: [a, b]", "depends_on: [a]");
    assert!(
        read(root().path(), &clash)
            .unwrap_err()
            .message(orquesta_core::Locale::En)
            .contains("overlapping paths"),
        "{}",
        read(root().path(), &clash).unwrap_err()
    );
}

#[test]
fn role_must_be_in_catalog() {
    let with_role = VALID.replace(
        "name: author",
        "name: author\n    role: qa-does-not-exist-zz",
    );
    assert!(
        read(root().path(), &with_role)
            .unwrap_err()
            .to_string()
            .contains("qa-does-not-exist-zz")
    );
    let role = crate::roles::Role::from_text(
        "---\nname: qa-does-not-exist-zz\ndescription: d\n---\nYou are QA.\n",
        Path::new("/proyecto/.orquesta/roles/qa-does-not-exist-zz.md"),
    )
    .unwrap();
    let catalog = crate::roles::RoleCatalog::from_entries(vec![Ok(role)]);
    let without_disk = read_from_test_resolver();
    assert!(
        super::read(&with_role, &catalog, &without_disk)
            .unwrap()
            .steps()
            .len()
            == 2
    );
}

fn read_from_test_resolver() -> impl ResolvePaths {
    struct WithoutDisk;
    impl ResolvePaths for WithoutDisk {
        fn root(&self) -> &Path {
            Path::new("/proyecto")
        }
        fn canonical(&self, path: &Path) -> std::io::Result<PathBuf> {
            Ok(path.to_path_buf())
        }
    }
    WithoutDisk
}

#[test]
fn step_conversion_uses_previous_steps_and_roles() {
    // Conversion is not a standalone step: `measures` needs the previous instrument, and the roles
    // need the catalog. The `TryFrom` receives both, the same as `read`.
    let raw: RawCombination = serde_saphyr::from_str(VALID).unwrap();
    let measured = Step::try_from((&raw.steps[1], &raw.steps[..1], &[] as &[String])).unwrap();
    assert!(matches!(measured.kind, StepKind::Measured { .. }));
    assert!(
        Step::try_from((&raw.steps[1], &[] as &[RawStep], &[] as &[String]))
            .discard(Discard::NotTheShape)
            .is_none()
    );
}

#[test]
fn writing_validated_and_reading_back_keeps_yaml_and_model() {
    for text in [
        VALID,
        WITH_RESEARCH,
        &WITH_STRUCTURE.replace("    session: author\n", "    session: new\n"),
    ] {
        let c = read(root().path(), text).unwrap();
        let written = serde_saphyr::to_string(&c).unwrap();
        let read_back = read(root().path(), &written).unwrap();
        assert_eq!(read_back.steps(), c.steps(), "{written}");
        assert_eq!(serde_saphyr::to_string(&read_back).unwrap(), written);
    }
}

const CREATIVE: &str = "steps:
  - name: ideas
    harness: claude
    model: m
    session: new
    task: t
    divergence: [generalize, eliminate, minimal]
";

const DAG: &str = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/]
    depends_on: []
  - name: rama
    harness: claude
    model: m
    session: new
    task: t
    writes: [docs/rama/]
    depends_on: [author]
  - name: review
    harness: claude
    model: m
    session: new
    task: t
    shape: review
    writes: [.orquesta-review/review/]
    depends_on: [rama]
";

// An end-to-end scenario: splitting it hides the order of its steps.
#[test]
fn written_yaml_is_same_as_before_validated_kind() {
    // The frozen text is what `HEAD` wrote for the same plans. A round trip alone is not enough:
    // an omission or a different order from `to_raw` would also be idempotent.
    let structure = WITH_STRUCTURE.replace("    session: author\n", "    session: new\n");
    let cases: [(&str, &str); 6] = [
        (
            VALID,
            r#"steps:
- name: instrument
  harness: claude
  model: m
  session: new
  task: write the tests
  writes:
  - tests/
  - .orquesta-instrument/
  instrument: true
- name: author
  harness: claude
  model: m
  session: new
  task: implement
  after:
  - name: lint
    command: cargo clippy
    wait: pass
  - name: exit-two
    command: exit 2
    wait:
      code: 2
  measures: instrument
  mutation: cargo mutants {files}
"#,
        ),
        (
            WITH_RESEARCH,
            r#"steps:
- name: ideas
  harness: claude
  model: m
  session: new
  task: t
  map_divergence:
  - actors
  - risks
  - money
- name: map
  harness: claude
  model: m
  session: new
  task: t
  writes:
  - .orquesta-map/
  produces:
  - .orquesta-map/map.yaml
  proposes_map: true
- name: approve-map
  approves: map
- name: research
  harness: claude
  model: m
  session: new
  task: t
  writes:
  - docs/understanding/research/
  researches: map
"#,
        ),
        (
            &structure,
            r#"steps:
- name: structure
  harness: claude
  model: m
  session: new
  task: t
  writes:
  - proposal/
  produces:
  - proposal/structure.yaml
  proposes_structure: true
- name: approval
  approves: structure
- name: write
  harness: claude
  model: m
  session: new
  task: t
  writes:
  - docs/
  structure: structure
  deliverable: docs/design
"#,
        ),
        (
            WITH_APPROVAL,
            r#"steps:
- name: author
  harness: claude
  model: m
  session: new
  task: t
  writes:
  - docs/
  produces:
  - docs/x.md
- name: approval
  approves: author
- name: second
  harness: claude
  model: m
  session: author
  task: t
"#,
        ),
        (
            CREATIVE,
            r#"steps:
- name: ideas
  harness: claude
  model: m
  session: new
  task: t
  divergence:
  - generalize
  - eliminate
  - minimal
"#,
        ),
        (
            DAG,
            r#"steps:
- name: author
  harness: claude
  model: m
  session: new
  task: t
  depends_on: []
  writes:
  - docs/
- name: rama
  harness: claude
  model: m
  session: new
  task: t
  depends_on:
  - author
  writes:
  - docs/rama/
- name: review
  harness: claude
  model: m
  session: new
  task: t
  depends_on:
  - rama
  writes:
  - .orquesta-review/review/
  shape: review
"#,
        ),
    ];
    for (input, expected) in cases {
        let c = read(root().path(), input).unwrap();
        assert_eq!(
            serde_saphyr::to_string(&c).unwrap(),
            expected,
            "the YAML of {input:?} changed"
        );
    }
}
