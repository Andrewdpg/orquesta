use super::*;
use crate::error::ValidationError;
use orquesta_domain::structure::{EXAMPLE, Mode, read};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The structure of the deliverable's design, whole: if it stops being read, this fails.
fn annex() -> &'static str {
    include_str!("annex.yaml")
}

/// The annex without `diagrams` or `phase`, which is how the author copies it to their `structure.yaml`.
fn without_diagrams(text: &str) -> String {
    let mut outside = false;
    let mut s = String::new();
    for l in text.lines() {
        if !l.starts_with(' ') && !l.is_empty() {
            outside = l.starts_with("diagrams:") || l.starts_with("phase:");
        }
        if !outside {
            s.push_str(l);
            s.push('\n');
        }
    }
    s
}

const DIAGRAMS: &str = "diagrams:
  mermaid: { mode: embedded,   validate: \"mmdc -i {file}\" }
  likec4:  { mode: reference, validate: \"likec4 validate {file}\" }
";

#[test]
fn frozen_formats_read_back_same_even_if_none() {
    // A project without diagrams freezes an empty list, and the step that writes it must be able to read it.
    let empty = Diagrams(BTreeMap::new());
    assert_eq!(read_diagrams(&empty.to_yaml().unwrap()).unwrap(), empty);
    let one = read_diagrams(
        "diagrams:\n  mermaid: { mode: embedded, validate: \"mmdc -i {file} -o /tmp/x.svg\" }\n",
    )
    .unwrap();
    assert_eq!(read_diagrams(&one.to_yaml().unwrap()).unwrap(), one);
}

#[test]
fn author_example_is_valid_structure() {
    // The example goes in the prompt of the step that proposes it: if it stopped being read, the author
    // would copy a shape that orquesta later rejects.
    let e = read(EXAMPLE, &Diagrams(BTreeMap::new())).unwrap();
    assert!(e.types.contains_key("DECISION") && e.prefixes.contains_key("FR"));
}

#[test]
fn old_structure_with_phase_is_not_read() {
    let e = read(&format!("{MINI}phase: design\n"), &d()).unwrap_err();
    assert!(e.to_string().contains("phase"), "{e}");
}

#[test]
fn required_diagram_without_declared_formats_is_rejected_on_read() {
    // Otherwise the structure is approved and the verification always fails afterwards.
    let t = "name: x\ndescription: d\nprefixes: {}\ntypes:\n  A:\n    sections:\n      - { title: Flujo, guide: g, diagram: required }\nstructure:\n  - { file: a.md, kind: A }\n";
    let e = read(t, &Diagrams(BTreeMap::new())).unwrap_err();
    assert!(
        e.message(orquesta_core::Locale::En).contains("Flujo")
            && e.message(orquesta_core::Locale::En).contains("format"),
        "{e}"
    );
}

const MINI: &str = "name: mini
description: A small structure for the tests.
prefixes:
  RF: { format: \"RF-{nn}\", name: Requirement }
  DD: { format: \"DD-{nn}\", name: Decision }
types:
  INDEX:
    sections:
      - { title: Map, guide: What is in each file. }
  REQ:
    defines: [RF]
    sections:
      - { title: Functional, guide: One per RF. }
      - { title: Flow, guide: The main flow., diagram: required }
      - { title: Context, guide: The system and its neighbors., diagram: { required: true, format: likec4 } }
  DECISION:
    name: \"DD-{nn}-{slug}.md\"
    defines: [DD]
    fields:
      state: [proposal, approved]
      reason: text
      reemplaza: [DD]
    sections:
      - { title: Decision, guide: What was chosen and why. }
      - { title: Alternatives, guide: What was discarded. }
structure:
  - { file: README.md, kind: INDEX }
  - { file: requisitos.md, kind: REQ }
  - { dir: decisiones/, kind: DECISION, count: \"1..2\" }
line_cap: 20
";

fn d() -> Diagrams {
    read_diagrams(DIAGRAMS).unwrap()
}

fn mini() -> Structure {
    read(MINI, &d()).unwrap()
}

fn good() -> BTreeMap<&'static str, String> {
    let decision = |id: &str, replaces: &str| {
        format!(
            "---\nid: {id}\nstate: approved\nreason: readable\nreemplaza: {replaces}\n---\n# {id} — Use YAML\n\n## Decision\n\nYAML, because RF-01 asks for it.\n\n## Alternatives\n\nTOML.\n"
        )
    };
    BTreeMap::from([
        ("README.md", "# Design\n\n## Map\n\nThe requirements, from RF-01, and the decision DD-01.\n".to_string()),
        (
            "requisitos.md",
            "# Requirements\n\n## Functional\n\n| ID | What |\n|---|---|\n| RF-01 | Read, see DD-01 |\n\n- RF-02: write.\n\n## Flow\n\n```mermaid\ngraph TD; A-->B\n```\n\n## Context\n\n[Context](../arq/contexto.c4)\n"
                .to_string(),
        ),
        ("decisiones/DD-01-usar-yaml.md", decision("DD-01", "[]")),
        ("decisiones/DD-02-otra.md", decision("DD-02", "[DD-01]")),
    ])
}

/// Writes the deliverable in `doc/` and the diagram by reference in `arq/`. `changes` replaces
/// (or deletes, with `None`) files of the good deliverable.
fn build(changes: &[(&'static str, Option<&str>)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let mut files = good();
    for (path, new) in changes {
        match new {
            Some(t) => files.insert(path, t.to_string()),
            None => files.remove(path),
        };
    }
    for (path, text) in files {
        let p = root.path().join("doc").join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fs::create_dir_all(root.path().join("arq")).unwrap();
    fs::write(root.path().join("arq/contexto.c4"), "model {}").unwrap();
    root
}

/// A fake validator: fails if the diagram says BROKEN, and notes what it validated.
fn run(root: &Path, e: &Structure) -> (Result<Vec<String>, Vec<String>>, Vec<Diagram>) {
    let seen = RefCell::new(Vec::new());
    let validate = |dg: &Diagram| {
        seen.borrow_mut().push(dg.clone());
        let text = fs::read_to_string(root.join(&dg.file))
            .map_err(|e| ValidationError::from(e.to_string()))?;
        if text.contains("BROKEN") {
            Err(ValidationError::from(format!("{} broken", dg.format)))
        } else {
            Ok(())
        }
    };
    let r = verify(root, Path::new("doc"), e, &d(), &validate);
    (r, seen.into_inner())
}

fn errors(changes: &[(&'static str, Option<&str>)]) -> Vec<String> {
    let root = build(changes);
    run(root.path(), &mini()).0.unwrap_err()
}

fn has(errors: &[String], chunks: &[&str]) {
    assert!(
        errors
            .iter()
            .any(|e| chunks.iter().all(|t| e.to_string().contains(t))),
        "no error has {chunks:?}: {errors:#?}"
    );
}

#[test]
fn annex_template_is_read() {
    let d = read_diagrams(annex()).unwrap();
    assert_eq!(d.0["waycairn"].mode, Mode::Reference);
    let e = read(&without_diagrams(annex()), &d).unwrap();
    assert_eq!(e.name, "system-design");
    assert_eq!(e.types["DECISION"].sections.len(), 4);
    assert!(
        e.types["REQUIREMENTS"].sections[2]
            .guide
            .contains("the RF they cover")
    );
}

#[test]
fn formats_come_from_operator_and_template_and_operator_wins() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    assert!(
        operator(r).unwrap().0.is_empty(),
        "without `.orquesta/diagrams.yaml` there are no operator formats"
    );
    fs::create_dir_all(r.join(".orquesta/templates")).unwrap();
    fs::write(
        r.join(".orquesta/diagrams.yaml"),
        "diagrams:\n  mermaid: { mode: embedded, validate: \"from-operator {file}\" }\n",
    )
    .unwrap();
    fs::write(
        r.join(".orquesta/templates/base.yaml"),
        format!("name: base\nphase: design\n{DIAGRAMS}"),
    )
    .unwrap();
    let op = operator(r).unwrap();
    let d = with_template(r, &op, &format!("{MINI}part_of: base\n")).unwrap();
    assert_eq!(d.0["mermaid"].validate, "from-operator {file}");
    assert_eq!(d.0["likec4"].mode, Mode::Reference);
    // Without `part_of`, only the operator's.
    assert_eq!(with_template(r, &op, MINI).unwrap(), op);
    let e = with_template(r, &op, &format!("{MINI}part_of: other\n")).unwrap_err();
    assert!(e.to_string().contains("`part_of: other`"), "{e}");
    fs::write(r.join(".orquesta/diagrams.yaml"), "diagrams: [\n").unwrap();
    assert!(
        operator(r)
            .unwrap_err()
            .to_string()
            .contains(".orquesta/diagrams.yaml")
    );
}

#[test]
fn structure_does_not_bring_own_validators() {
    let text = annex().replace("phase: design\n", "");
    let e = read(&text, &read_diagrams(&text).unwrap()).unwrap_err();
    assert!(e.to_string().contains("`diagrams`"), "{e}");
}

#[test]
fn diagram_validators_receive_file() {
    let e = read_diagrams("diagrams:\n  mermaid: { mode: embedded, validate: \"true\" }\n")
        .unwrap_err();
    assert!(
        e.to_string().contains("mermaid") && e.to_string().contains("{file}"),
        "{e}"
    );
    assert!(read_diagrams("diagrams:\n  x: { mode: other, validate: \"v {file}\" }\n").is_err());
}

#[test]
fn rejects_what_is_not_declared() {
    for (de, a, chunk) in [
        ("kind: REQ }", "kind: REQS }", "REQS"),
        ("defines: [RF]", "defines: [CU]", "CU"),
        ("reemplaza: [DD]", "reemplaza: [ZZ]", "ZZ"),
        ("format: likec4", "format: plantuml", "plantuml"),
        ("reason: text", "reason: number", "number"),
        ("\"RF-{nn}\"", "\"RF-{xx}\"", "RF-{xx}"),
        ("\"DD-{nn}-{slug}.md\"", "\"X-{slug}.md\"", "X-{slug}.md"),
        ("count: \"1..2\"", "count: \"many\"", "many"),
        ("count: \"1..2\" ", "", "count"),
        (
            "      - { title: Alternatives",
            "      - { title: Decision",
            "Decision",
        ),
    ] {
        assert!(MINI.contains(de), "{de}");
        let e = read(&MINI.replace(de, a), &d()).unwrap_err();
        assert!(e.to_string().contains(chunk), "{de} → {a}: {e}");
    }
}

#[test]
fn rejects_paths_outside_deliverable() {
    for bad in ["../fuera.md", "/etc/x.md", "a/../../b.md"] {
        let e = read(
            &MINI.replace("file: README.md", &format!("file: \"{bad}\"")),
            &d(),
        )
        .unwrap_err();
        assert!(e.to_string().contains(bad), "{bad}: {e}");
    }
}

#[test]
fn deliverable_that_complies_passes_and_validates_diagrams() {
    let root = build(&[]);
    let (r, seen) = run(root.path(), &mini());
    assert_eq!(r, Ok(vec![]));
    let formats: Vec<&str> = seen.iter().map(|v| v.format.as_str()).collect();
    assert_eq!(formats, ["mermaid", "likec4"]);
    assert_eq!(seen[1].file, Path::new("arq/contexto.c4"));
    // The embedded block was written to a temporary file inside the project, which has already been deleted.
    assert!(seen[0].file.starts_with(".orquesta") && !root.path().join(&seen[0].file).exists());
}

#[test]
fn line_cap_is_a_warning() {
    let total_len = format!("# Design\n\n## Map\n\n{}", "RF-01\n".repeat(30));
    let root = build(&[("README.md", Some(&total_len))]);
    let notices = run(root.path(), &mini()).0.unwrap();
    assert!(
        notices.len() == 1 && notices[0].contains("README.md") && notices[0].contains("20"),
        "{notices:?}"
    );
}

#[test]
fn missing_files_and_dir_respects_count() {
    has(&errors(&[("README.md", None)]), &["README.md", "missing"]);
    let sin = errors(&[
        ("decisiones/DD-01-usar-yaml.md", None),
        ("decisiones/DD-02-otra.md", None),
        ("decisiones/notas.txt", Some("not md")),
    ]);
    has(&sin, &["decisiones", "1..2"]);
    let three = good()["decisiones/DD-02-otra.md"]
        .replace("DD-02", "DD-03")
        .replace("[DD-01]", "[]");
    has(
        &errors(&[("decisiones/DD-03-mas.md", Some(&three))]),
        &["decisiones", "3", "1..2"],
    );
}

#[test]
fn name_meets_its_pattern_and_matches_id() {
    let other = good()["decisiones/DD-02-otra.md"].clone();
    has(
        &errors(&[
            ("decisiones/DD-02-otra.md", None),
            ("decisiones/dd2.md", Some(&other)),
        ]),
        &["dd2.md", "DD-{nn}-{slug}.md"],
    );
    let bad_id = other.replacen("id: DD-02", "id: DD-07", 1);
    has(
        &errors(&[("decisiones/DD-02-otra.md", Some(&bad_id))]),
        &["DD-02-otra.md", "DD-07", "DD-02"],
    );
}

#[test]
fn sections_are_in_order_and_non_empty() {
    let req = &good()["requisitos.md"];
    has(
        &errors(&[(
            "requisitos.md",
            Some(&req.replace("## Functional", "## Functions")),
        )]),
        &["requisitos.md", "## Functional", "missing"],
    );
    let empty = "# Design\n\n## Map\n\n<!-- fill in -->\n";
    has(
        &errors(&[("README.md", Some(empty))]),
        &["README.md", "## Map", "is empty"],
    );
    let dd = &good()["decisiones/DD-01-usar-yaml.md"];
    let (before, after) = dd.split_at(dd.find("## Decision").unwrap());
    let (decision, alternatives) = after.split_at(after.find("## Alternatives").unwrap());
    let inverted = format!("{before}{alternatives}\n{decision}");
    has(
        &errors(&[("decisiones/DD-01-usar-yaml.md", Some(&inverted))]),
        &["DD-01-usar-yaml.md", "out of order"],
    );
    // A `##` inside a code block is not a section.
    let in_code = "# Design\n\n```\n## Map\n```\n";
    has(
        &errors(&[("README.md", Some(in_code))]),
        &["README.md", "## Map", "missing"],
    );
}

#[test]
fn ids_meet_format_and_are_defined_once_in_kind() {
    let req = &good()["requisitos.md"];
    has(
        &errors(&[("README.md", Some("# D\n\n## Map\n\nSee RF-1.\n"))]),
        &["README.md", "RF-1", "RF-{nn}"],
    );
    has(
        &errors(&[("requisitos.md", Some(&req.replace("- RF-02:", "- RF-01:")))]),
        &["RF-01", "more than once"],
    );
    has(
        &errors(&[("README.md", Some("# D\n\n## Map\n\n| RF-03 | other |\n"))]),
        &["RF-03", "README.md", "INDEX"],
    );
    has(
        &errors(&[("README.md", Some("# D\n\n## Map\n\nSee RF-09.\n"))]),
        &["RF-09", "README.md", "is not defined"],
    );
    // A mention in prose, even if it opens a line, is a reference and not a definition.
    let reference = req.replace("- RF-02: write.", "RF-02 is written.");
    has(
        &errors(&[("requisitos.md", Some(&reference))]),
        &["RF-02", "is not defined"],
    );
}

#[test]
fn fields_are_present_and_have_valid_values() {
    let dd = &good()["decisiones/DD-02-otra.md"];
    let f = "decisiones/DD-02-otra.md";
    has(
        &errors(&[(f, Some(&dd.replace("reason: readable\n", "")))]),
        &[f, "reason", "is missing"],
    );
    has(
        &errors(&[(f, Some(&dd.replace("state: approved", "state: doubtful")))]),
        &[f, "state", "doubtful", "proposal"],
    );
    has(
        &errors(&[(f, Some(&dd.replace("[DD-01]", "[DD-05]")))]),
        &[f, "reemplaza", "DD-05", "is not defined"],
    );
    has(
        &errors(&[(f, Some(&dd.replace("[DD-01]", "[RF-01]")))]),
        &[f, "reemplaza", "RF-01"],
    );
    has(
        &errors(&[(
            f,
            Some(&dd.replacen(
                "---\nid: DD-02\nstate: approved\nreason: readable\nreemplaza: [DD-01]\n---\n",
                "",
                1,
            )),
        )]),
        &[f, "frontmatter"],
    );
}

#[test]
fn required_diagrams_are_present_and_pass_validator() {
    let req = &good()["requisitos.md"];
    let f = "requisitos.md";
    has(
        &errors(&[(f, Some(&req.replace("graph TD; A-->B", "BROKEN")))]),
        &[f, "## Flow", "mermaid broken"],
    );
    has(
        &errors(&[(
            f,
            Some(&req.replace("```mermaid\ngraph TD; A-->B\n```\n", "No diagram.\n")),
        )]),
        &[f, "## Flow", "missing the diagram"],
    );
    // Pinned to likec4: a mermaid one is no use to it.
    let solo_mermaid = req.replace(
        "[Context](../arq/contexto.c4)",
        "```mermaid\ngraph TD; A-->B\n```",
    );
    has(
        &errors(&[(f, Some(&solo_mermaid))]),
        &[f, "## Context", "missing the diagram", "likec4"],
    );
    has(
        &errors(&[(f, Some(&req.replace("contexto.c4", "nada.c4")))]),
        &[f, "## Context", "nada.c4"],
    );
    for outside in ["../../../etc/passwd", "../.orquesta/x.c4", "../.git/config"] {
        has(
            &errors(&[(f, Some(&req.replace("../arq/contexto.c4", outside)))]),
            &[f, "## Context", outside],
        );
    }
    let root = build(&[]);
    fs::write(root.path().join("arq/contexto.c4"), "BROKEN").unwrap();
    has(
        &run(root.path(), &mini()).0.unwrap_err(),
        &[f, "## Context", "likec4 broken"],
    );
}

/// A template in the catalog that cannot be read is not one that does not exist: `part_of` names it and
/// the error is the template's, not `UnknownPartOf` (review 9, A3).
#[test]
fn broken_template_is_not_confused_with_missing_one() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    fs::create_dir_all(r.join(".orquesta/templates")).unwrap();
    fs::write(r.join(".orquesta/templates/base.yaml"), "name: [\n").unwrap();
    let op = operator(r).unwrap();
    let e = with_template(r, &op, &format!("{MINI}part_of: base\n")).unwrap_err();
    assert!(!e.to_string().contains("`part_of: base`"), "{e}");
    assert!(e.to_string().contains("base.yaml"), "{e}");
}
