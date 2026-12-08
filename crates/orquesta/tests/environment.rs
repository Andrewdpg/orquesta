#![expect(clippy::disallowed_methods, reason = "tests set up the disk by hand")]
#![expect(
    clippy::too_many_lines,
    reason = "the 80-line limit is for production; a scenario test is read top to bottom"
)]

//! Structure of the deliverable, services and research.

mod common;
use common::*;

use std::fs;
use std::path::Path;
use std::process::Output;

// It proposes the structure, a person approves it, another step writes the deliverable and a reviewer checks it.
const WITH_STRUCTURE: &str = "steps:
  - name: structure
    harness: claude
    model: m
    session: new
    task: PROPOSE_STRUCTURE of the design
    writes: [proposal/]
    proposes_structure: true
  - name: approval
    approves: structure
  - name: write
    harness: claude
    model: m
    session: new
    task: WRITE_DELIVERABLE
    writes: [docs/]
    structure: structure
    deliverable: docs/design
  - name: review
    harness: claude
    model: m
    session: new
    task: REVIEW and write to `.orquesta-rev/review.md`
    writes: [.orquesta-rev/]
    shape: review
";

const STRUCTURE: &str = "name: mini
description: A small structure.
part_of: base
prefixes:
  RF: { format: \"RF-{nn}\", name: Requirement }
types:
  REQ:
    defines: [RF]
    sections:
      - { title: Functional, guide: One per RF. }
      - { title: Flow, guide: The flow., diagram: required }
structure:
  - { file: README.md, kind: REQ }
line_cap: 3
";

/// The catalog template brings the mermaid validator: it fails if the diagram says "BROKEN".
fn with_base_template(p: &Path) {
    fs::create_dir_all(p.join(".orquesta/templates")).unwrap();
    let base = "name: base\nphase: design\nconfirmed: false\ndescription: Test base.\ndiagrams:\n  mermaid: { mode: embedded, validate: \"! grep -q BROKEN {file}\" }\nprefixes: {}\n";
    fs::write(p.join(".orquesta/templates/base.yaml"), base).unwrap();
}

fn run_structure(p: &Path, id: &str, vars: &[(&str, &str)]) -> Output {
    let mut all = vec![("FAKE_STRUCTURE", STRUCTURE)];
    all.extend_from_slice(vars);
    orquesta_vars(p, &["run", id], &all)
}

#[test]
fn proposed_structure_is_approved_and_deliverable_is_checked_against_it() {
    let d = build();
    let p = d.path();
    with_base_template(p);
    propose(p, "e1", WITH_STRUCTURE);
    ok(&orquesta(p, &["approve", "e1"], false));
    let o = run_structure(p, "e1", &[]);
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let t = job_dir(p, "e1");
    assert!(t.join("output-structure/proposal/structure.yaml").exists());
    // The author is offered the template, without its validators or its state, and the formats that apply.
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let proposes = calls.lines().next().unwrap();
    assert!(
        proposes.contains("Test base")
            && proposes.contains("unconfirmed")
            && proposes.contains("mermaid"),
        "{proposes}"
    );
    assert!(
        !proposes.contains("grep -q BROKEN") && !proposes.contains("confirmed:"),
        "{proposes}"
    );
    ok(&orquesta(p, &["approve", "e1"], false));
    ok(&run_structure(p, "e1", &[]));
    // The format validator ran in the container, and the line cap was left as a notice.
    assert!(t.join("02-write-diagram-1.log").exists());
    let notices = fs::read_to_string(t.join("02-write-notices.txt")).unwrap();
    assert!(
        notices.contains("docs/design/README.md") && notices.contains("the cap is"),
        "{notices}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let writes = calls.lines().nth(1).unwrap();
    assert!(
        writes.contains("approved-structure/proposal/structure.yaml")
            && writes.contains("docs/design"),
        "{writes}"
    );
    let reviews = calls.lines().nth(2).unwrap();
    assert!(
        reviews.contains("full prose") && reviews.contains("02-write-notices.txt"),
        "{reviews}"
    );
    // The approved structure goes into the catalog from the job.
    ok(&orquesta(
        p,
        &[
            "templates",
            "extract",
            "--job",
            "e1",
            "--step",
            "structure",
            "--name",
            "mine",
            "--project",
        ],
        false,
    ));
    let mine = fs::read_to_string(p.join(".orquesta/templates/mine.yaml")).unwrap();
    assert!(
        mine.contains("confirmed: false") && mine.contains("part_of: base"),
        "{mine}"
    );
}

#[test]
fn validators_frozen_when_proposing_structure() {
    // Changing the catalog template after approving does not change what gets checked.
    let d = build();
    let p = d.path();
    with_base_template(p);
    propose(p, "e9", WITH_STRUCTURE);
    ok(&orquesta(p, &["approve", "e9"], false));
    assert_eq!(run_structure(p, "e9", &[]).status.code(), Some(5));
    ok(&orquesta(p, &["approve", "e9"], false));
    let path = p.join(".orquesta/templates/base.yaml");
    fs::write(
        &path,
        fs::read_to_string(&path)
            .unwrap()
            .replace("! grep -q BROKEN {file}", "false {file}"),
    )
    .unwrap();
    ok(&run_structure(p, "e9", &[]));
}

#[test]
fn a_deliverable_that_does_not_meet_the_structure_halts_naming_what_is_missing() {
    let d = build();
    let p = d.path();
    with_base_template(p);
    propose(p, "e2", WITH_STRUCTURE);
    ok(&orquesta(p, &["approve", "e2"], false));
    assert_eq!(run_structure(p, "e2", &[]).status.code(), Some(5));
    ok(&orquesta(p, &["approve", "e2"], false));
    let o = run_structure(p, "e2", &[("FAKE_BAD_DELIVERABLE", "1")]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(err.contains("## Flow") && err.contains("RF-02"), "{err}");
    assert!(state(p).contains("halted"));
}

#[test]
fn a_structure_with_its_own_validators_is_rejected() {
    let d = build();
    let p = d.path();
    with_base_template(p);
    propose(p, "e3", WITH_STRUCTURE);
    ok(&orquesta(p, &["approve", "e3"], false));
    let own = format!(
        "{STRUCTURE}diagrams:\n  mermaid: {{ mode: embedded, validate: \"true {{file}}\" }}\n"
    );
    let o = orquesta_vars(p, &["run", "e3"], &[("FAKE_STRUCTURE", &own)]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(3), "{err}");
    assert!(err.contains("`diagrams`"), "{err}");
    // It was asked to fix it once, in the same session.
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fix = calls.lines().nth(1).unwrap();
    assert!(
        fix.contains("Your structure in") && fix.contains("--resume ses-author"),
        "{fix}"
    );
}

/// A service with an operator file outside the project and a credential it asks for by name.
fn with_services(p: &Path) -> tempfile::TempDir {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("test_server.py"), "").unwrap();
    let from = outside
        .path()
        .canonicalize()
        .unwrap()
        .join("test_server.py");
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/services.yaml"),
        format!(
            "- name: router-virtual\n  image: python:3\n  command: python3 /srv/s.py\n  port: 8000\n  environment: [ROUTER_CLAVE]\n  files:\n    - {{ from: {}, to: /srv/s.py }}\n  restore: cp /srv/clean.backup /srv/state\n",
            from.display()
        ),
    )
    .unwrap();
    accept_preparation(p);
    outside
}

fn network_and_container(p: &Path) -> (String, String) {
    let h = format!(
        "{:016x}",
        p.canonicalize()
            .unwrap()
            .display()
            .to_string()
            .bytes()
            .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64)
                .wrapping_mul(0x100000001b3))
    );
    (
        format!("orquesta-{h}"),
        format!("orquesta-srv-{h}-router-virtual"),
    )
}

#[test]
fn start_service_mounts_operator_read_only_and_passes_env_by_name() {
    let d = build();
    let p = d.path();
    let outside = with_services(p);
    let from = outside
        .path()
        .canonicalize()
        .unwrap()
        .join("test_server.py");
    let (network, name) = network_and_container(p);

    // Without the credential in the environment, it does not start a service that would not work.
    let o = orquesta_vars(p, &["services", "up"], &[]);
    assert_eq!(o.status.code(), Some(64));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("ROUTER_CLAVE"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );

    ok(&orquesta_vars(
        p,
        &["services", "up"],
        &[("ROUTER_CLAVE", "router-value")],
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        docker.contains(&format!("network create {network}")),
        "{docker}"
    );
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(
        run.starts_with(&format!(
            "run -d --name {name} --network {network} --restart unless-stopped "
        )),
        "{run}"
    );
    assert!(
        run.contains(&format!("-v {}:/srv/s.py:ro", from.display())),
        "{run}"
    );
    assert!(run.contains("-e ROUTER_CLAVE "), "{run}");
    assert!(
        !docker.contains("router-value"),
        "the credential value ended up in the docker arguments"
    );
    assert!(run.ends_with("python:3 sh -c python3 /srv/s.py"), "{run}");
}

#[test]
fn up_records_the_fingerprint() {
    let d = build();
    let p = d.path();
    let _outside = with_services(p);
    ok(&orquesta_vars(
        p,
        &["services", "up"],
        &[("ROUTER_CLAVE", "router-value")],
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(run.contains("orquesta.huella="), "{run}");
}

#[test]
fn restore_runs_its_command_inside_the_service_and_down_removes_it() {
    let d = build();
    let p = d.path();
    let _outside = with_services(p);
    let (_, name) = network_and_container(p);
    ok(&orquesta_vars(
        p,
        &["services", "restore", "router-virtual"],
        &[],
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        docker.contains(&format!(
            "exec {name} sh -c cp /srv/clean.backup /srv/state"
        )),
        "{docker}"
    );
    let o = orquesta_vars(p, &["services", "restore", "other"], &[]);
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("`other`"),
        "the error names the service"
    );
    ok(&orquesta_vars(p, &["services", "down"], &[]));
    assert!(
        fs::read_to_string(p.join("docker.log"))
            .unwrap()
            .contains(&format!("rm -f {name}"))
    );
}

#[test]
fn agents_join_service_network_with_address_and_no_credentials() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &["new", "t1", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    assert!(
        !docker.contains("--network") && !docker.contains("ORQUESTA_SERVICE"),
        "without services.yaml nothing changes: {docker}"
    );

    let d = build();
    let p = d.path();
    let _outside = with_services(p);
    let (network, name) = network_and_container(p);
    ok(&orquesta_vars(
        p,
        &["new", "t1", "--harness", "claude", "--model", "m", "x"],
        &[("ROUTER_CLAVE", "router-value")],
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(run.contains(&format!("--network {network} ")), "{run}");
    assert!(
        run.contains(&format!("-e ORQUESTA_SERVICE_ROUTER_VIRTUAL={name}:8000 ")),
        "{run}"
    );
    assert!(
        !run.contains("ROUTER_CLAVE") && !docker.contains("router-value"),
        "the agent does not receive the service environment: {run}"
    );
}

#[test]
fn a_host_port_reaches_the_agent_only_once_services_yaml_is_accepted() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/services.yaml"),
        "- {name: app, host_port: 3000}\n",
    )
    .unwrap();
    // Not accepted: the agent does not get a way to the person's machine.
    let o = orquesta(
        p,
        &["new", "t1", "--harness", "claude", "--model", "m", "x"],
        false,
    );
    assert!(
        !o.status.success(),
        "an unaccepted services.yaml must stop the agent"
    );

    accept_preparation(p);
    ok(&orquesta(
        p,
        &["new", "t2", "--harness", "claude", "--model", "m", "x"],
        false,
    ));
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker
        .lines()
        .find(|l| l.starts_with("run "))
        .expect(&docker);
    assert!(
        run.contains("--add-host host.docker.internal:host-gateway"),
        "{run}"
    );
    assert!(
        run.contains("-e ORQUESTA_SERVICE_APP=host.docker.internal:3000 "),
        "{run}"
    );
    // No container is started for it.
    assert!(!docker.contains("orquesta-srv-"), "{docker}");
}

// The research: the map's divergence, who joins it, the approval and one researcher per area.
const RESEARCH: &str = "  - name: ideas
    harness: claude
    model: m
    session: new
    task: PROPOSE what to research
    map_divergence: [actors, risks, money]
  - name: map
    harness: claude
    model: m
    session: new
    task: JOIN the proposals
    writes: [.orquesta-map/]
    proposes_map: true
  - name: approve-map
    approves: map
  - name: research
    harness: claude
    model: m
    session: new
    task: RESEARCH
    writes: [docs/understanding/research/]
    researches: map
  - name: review-research
    harness: claude
    model: m
    session: new
    task: REVIEW the research
    shape: review
    writes: [.orquesta-review/review-research/]
";

/// The path-type source that the false findings cite: "pays per month", with other spaces and capitals.
fn with_brief(p: &Path) {
    fs::write(p.join("brief.md"), "The client PAYS\n  per month.\n").unwrap();
}

/// A standalone job with the research, run up to the map's approval and with the map approved.
fn up_to_map(p: &Path, id: &str) {
    with_brief(p);
    propose(p, id, &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", id], false));
    failure(&orquesta(p, &["run", id], false), 5);
    ok(&orquesta(p, &["approve", id], false));
}

/// The researcher runs with a new session: one per researched area.
fn researchers(calls: &str) -> Vec<&str> {
    calls
        .lines()
        .filter(|l| l.contains("/findings.md`") && !l.contains("--resume"))
        .collect()
}

#[test]
fn a_research_fanout_dag_approves_the_map_and_distributes_the_areas() {
    let d = build();
    let p = d.path();
    with_brief(p);
    let combo = "steps:\n  - name: ideas\n    harness: claude\n    model: m\n    session: new\n    task: PROPOSE what to research\n    map_divergence: [actors, risks, money]\n    depends_on: []\n  - name: map\n    harness: claude\n    model: m\n    session: new\n    task: JOIN the proposals\n    writes: [.orquesta-map/]\n    proposes_map: true\n    depends_on: [ideas]\n  - name: approve-map\n    approves: map\n    depends_on: [map]\n  - name: research\n    harness: claude\n    model: m\n    session: new\n    task: RESEARCH\n    writes: [docs/understanding/research/]\n    researches: map\n    depends_on: [approve-map]\n  - name: review-research\n    harness: claude\n    model: m\n    session: new\n    task: REVIEW the research\n    shape: review\n    writes: [.orquesta-review/review-research/]\n    depends_on: [research]\n";
    propose(p, "fi", combo);
    ok(&orquesta(p, &["approve", "fi"], false));
    failure(&orquesta(p, &["run", "fi"], false), 5);
    ok(&orquesta(p, &["approve", "fi"], false));
    ok(&orquesta(p, &["run", "fi"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(researchers(&calls).len(), 2, "one per area: {calls}");
    let state: serde_json::Value =
        serde_json::from_str(&dag_state_text(&job_dir(p, "fi"))).unwrap();
    for n in ["ideas", "map", "approve-map", "research"] {
        assert_eq!(state["nodes"][n]["state"], "done", "{state}");
    }
}

#[test]
fn map_is_validated_approved_and_each_area_researched_separately() {
    let d = build();
    let p = d.path();
    repo(p, "");
    with_brief(p);
    propose(p, "i1", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "i1"], false));
    let err = failure(&orquesta_env(p, &["run", "i1"], "FAKE_BAD_MAP"), 5);
    assert!(err.contains("output-map"), "{err}");
    let t = job_dir(p, "i1");
    assert!(t.join("output-map/.orquesta-map/map.yaml").is_file());
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let map = calls
        .lines()
        .find(|l| l.contains("JOIN the proposals") && !l.contains("--resume"))
        .expect(&calls);
    assert!(
        map.contains(
            &job_dir(p, "i1")
                .join("divergence-ideas-actors.md")
                .display()
                .to_string()
        ) && map.contains("not_applicable"),
        "{map}"
    );
    // The malformed map is asked to be fixed once, in its session.
    let fix = calls
        .lines()
        .find(|l| l.contains("Your map in"))
        .expect(&calls);
    assert!(
        fix.contains("--resume ses-author") && fix.contains("the map needs at least one area"),
        "{fix}"
    );
    ok(&orquesta(p, &["approve", "i1"], false));
    ok(&orquesta(p, &["run", "i1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let inv = researchers(&calls);
    assert_eq!(inv.len(), 2, "one per area to research: {calls}");
    assert!(
        inv.iter().any(|l| l.contains("who pays")) && inv.iter().any(|l| l.contains("who uses it")),
        "{calls}"
    );
    assert!(
        inv.iter().all(|l| l.contains("commit/research.yaml")),
        "{calls}"
    );
    let r = p.canonicalize().unwrap().display().to_string();
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    for (area, other) in [("business", "users"), ("users", "business")] {
        let own = format!("{r}/docs/understanding/research/{area}");
        let run = docker
            .lines()
            .find(|l| {
                l.starts_with("run ")
                    && l.contains("orquesta.step=i1/")
                    && l.contains(&format!("-research-{area}"))
            })
            .expect(&docker);
        assert!(
            run.contains(&format!("-v {r}:{r}:ro -w")) && run.contains(&format!("-v {own}:{own} ")),
            "{run}"
        );
        assert!(
            run.contains(&format!("--tmpfs {r}/docs/understanding/research/{other} ")),
            "{area} does not see {other}: {run}"
        );
    }
    // Each quote was searched for in the text of its source, converted in the project's container and
    // without credentials. Only the checks (`sh -c`); the researcher's prompt also names markitdown. The
    // batch passes each command to a `sh -c` inside the container, so the quotes are escaped: what
    // matters is that the command is there, not how it was quoted in the docker line.
    let conversions: Vec<&str> = docker
        .lines()
        .filter(|l| l.contains("sh -c") && l.contains("markitdown"))
        .collect();
    assert!(
        conversions
            .iter()
            .any(|l| l.contains("markitdown") && l.contains("brief.md")),
        "{docker}"
    );
    assert!(
        conversions
            .iter()
            .any(|l| l.contains("curl -sSL --fail --max-time 30")
                && l.contains("https://example.test/norm")),
        "{docker}"
    );
    assert!(
        conversions
            .iter()
            .all(|l| !l.contains("CLAUDE_CODE_OAUTH_TOKEN")),
        "{docker}"
    );
    let personas = fs::read_to_string(t.join("research-research-people.txt")).unwrap();
    assert!(
        personas.contains("Ana Gómez")
            && personas.contains("representative")
            && personas.contains("`business`"),
        "{personas}"
    );
    let changes = changes_json(p, "i1");
    let repo = repo_of(&changes, ".");
    assert!(
        file(repo, "docs/understanding/research/business/findings.md").is_object(),
        "{changes}"
    );
    assert!(
        file(repo, "docs/understanding/research/users/findings.md").is_object(),
        "{changes}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn a_verified_one_keeps_its_evidence_and_is_rechecked() {
    let d = build();
    let p = d.path();
    with_brief(p);
    // The evidence from the previous pass: it has to still be there and pass the check.
    let area = p.join("docs/understanding/research/business");
    fs::create_dir_all(&area).unwrap();
    let findings = "## H-1. The brief\n**Finding.** Pays monthly.\n**Source.** `brief.md`\n**Quote.** \"pays per month\"\n";
    fs::write(area.join("findings.md"), findings).unwrap();
    propose(p, "v1", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "v1"], false));
    let map = "areas:
  - name: business
    decision: verified
    why: Already researched and the evidence still holds.
  - name: users
    decision: research
    questions: [who uses it]
  - name: competition
    decision: not_applicable
    why: internal
  - name: regulation
    decision: not_applicable
    why: no regulation exists
  - name: technology
    decision: not_applicable
    why: already known
  - name: deployment
    decision: not_applicable
    why: local
";
    let o = orquesta_value(p, &["run", "v1"], "FAKE_MAP", map);
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(p, &["approve", "v1"], false));
    ok(&orquesta(p, &["run", "v1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let inv = researchers(&calls);
    assert_eq!(
        inv.len(),
        1,
        "only the area that is not verified gets researched: {calls}"
    );
    assert!(inv[0].contains("who uses it"), "{calls}");
    // Verified evidence is neither deleted nor researched again: it is checked again.
    assert_eq!(
        fs::read_to_string(area.join("findings.md")).unwrap(),
        findings
    );
    assert!(state(p).contains("run"));
}

#[test]
fn a_verified_one_that_no_longer_passes_halts() {
    let d = build();
    let p = d.path();
    with_brief(p);
    let area = p.join("docs/understanding/research/business");
    fs::create_dir_all(&area).unwrap();
    // The quote is no longer in the brief: the evidence stopped being valid and the check has to see it.
    fs::write(area.join("findings.md"), "## H-1. The brief\n**Finding.** Pays yearly.\n**Source.** `brief.md`\n**Quote.** \"pays per year\"\n").unwrap();
    propose(p, "v2", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "v2"], false));
    let map = "areas:
  - name: business
    decision: verified
    why: Already researched.
  - name: users
    decision: research
    questions: [who uses it]
  - name: competition
    decision: not_applicable
    why: internal
  - name: regulation
    decision: not_applicable
    why: no regulation exists
  - name: technology
    decision: not_applicable
    why: already known
  - name: deployment
    decision: not_applicable
    why: local
";
    let o = orquesta_value(p, &["run", "v2"], "FAKE_MAP", map);
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    ok(&orquesta(p, &["approve", "v2"], false));
    let err = failure(&orquesta(p, &["run", "v2"], false), 3);
    assert!(
        err.contains("`business`") && err.contains("pays per year"),
        "{err}"
    );
}

#[test]
fn a_missing_quote_is_asked_to_fix_once_and_halts_naming_area_and_finding() {
    let d = build();
    let p = d.path();
    up_to_map(p, "i2");
    let err = failure(
        &orquesta_value(p, &["run", "i2"], "FAKE_QUOTE", "pays per year"),
        3,
    );
    assert!(
        err.contains("`business`")
            && err.contains("`users`")
            && err.contains("H-1")
            && err.contains("pays per year"),
        "{err}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fixes: Vec<&str> = calls.lines().filter(|l| l.contains("--resume")).collect();
    assert_eq!(fixes.len(), 2, "one per area, in its session: {calls}");
    assert!(
        fixes
            .iter()
            .all(|l| l.contains("H-1") && l.contains("does not appear")),
        "{calls}"
    );
    assert!(state(p).contains("halted"));
    // The reason is written down: `pending` does not have to guess it.
    let halt = halt_reason(&job_dir(p, "i2"));
    assert!(halt.contains("pays per year"), "{halt}");
}

#[test]
fn a_source_that_cannot_be_downloaded_does_not_pass() {
    let d = build();
    let p = d.path();
    up_to_map(p, "i3");
    let err = failure(&orquesta_env(p, &["run", "i3"], "FAKE_CURL_FAILS"), 3);
    assert!(
        err.contains("H-2")
            && err.contains("https://example.test/norm")
            && err.contains("Could not resolve"),
        "{err}"
    );
}

#[test]
fn an_area_without_its_research_halts_naming_it() {
    let d = build();
    let p = d.path();
    up_to_map(p, "i4");
    let err = failure(
        &orquesta_value(p, &["run", "i4"], "FAKE_NO_FINDINGS", "users"),
        3,
    );
    assert!(
        err.contains("`users`") && !err.contains("`business`"),
        "{err}"
    );
}

#[test]
fn retrying_research_keeps_verified_areas() {
    let d = build();
    let p = d.path();
    up_to_map(p, "i5");
    let err = failure(
        &orquesta_value(p, &["run", "i5"], "FAKE_NO_FINDINGS", "users"),
        3,
    );
    assert!(err.contains("`users`"), "{err}");
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(researchers(&calls).len(), 2, "one per area: {calls}");
    assert!(state(p).contains("halted"));
    // The retry keeps `business`, which already passed its check, and only researches `users`.
    let output = orquesta(p, &["run", "i5"], false);
    ok(&output);
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("business"),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let inv = researchers(&calls);
    assert_eq!(inv.len(), 3, "{calls}");
    assert_eq!(
        inv.iter()
            .filter(|l| l.contains("research/business/findings.md"))
            .count(),
        1,
        "`business` is not repeated: {calls}"
    );
    assert_eq!(
        inv.iter()
            .filter(|l| l.contains("research/users/findings.md"))
            .count(),
        2,
        "{calls}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn an_area_with_its_own_agent_runs_with_it_and_an_expensive_one_asks_for_confirmation() {
    let d = build();
    let p = d.path();
    repo(p, "");
    with_brief(p);
    propose(p, "ag", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "ag"], false));
    failure(&orquesta(p, &["run", "ag"], false), 5);
    let map = job_dir(p, "ag").join("output-map/.orquesta-map/map.yaml");
    let text = fs::read_to_string(&map).unwrap();
    fs::write(
        &map,
        text.replacen(
            "  - name: business\n",
            "  - name: business\n    agent: {model: claude-opus-x}\n",
            1,
        ),
    )
    .unwrap();
    let detail = || {
        orquesta_presentation::view::detail::build(
            p,
            &orquesta_engine::JobId::new("ag").unwrap(),
            false,
            orquesta_core::Locale::En,
        )
        .unwrap()
        .unwrap()
    };
    let waiting = detail();
    assert_eq!(
        waiting.map_edit,
        orquesta_engine::job::MapEditing::BeforeApproval
    );
    assert_eq!(
        waiting.map_confirm,
        ["business"],
        "opus-like model asks for confirmation"
    );
    let err = failure(&orquesta(p, &["approve", "ag"], false), 64);
    assert!(err.contains("business") && err.contains("confirm"), "{err}");
    ok(&orquesta(p, &["approve", "ag", "--confirm-models"], false));
    assert_eq!(
        detail().map_edit,
        orquesta_engine::job::MapEditing::AfterApproval,
        "approved, nothing running: still editable"
    );
    ok(&orquesta(p, &["run", "ag"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let inv = researchers(&calls);
    let model_of = |area: &str| {
        inv.iter()
            .find(|l| l.contains(&format!("research/{area}/findings.md")))
            .map(|l| l.contains("claude-opus-x"))
    };
    assert_eq!(model_of("business"), Some(true), "{calls}");
    assert_eq!(model_of("users"), Some(false), "{calls}");
}

fn edit_map_case(
    p: &Path,
    id: &str,
    map: &str,
) -> orquesta_engine::R<orquesta_engine::job::Edited> {
    edit_map_confirming(p, id, map, false)
}

fn edit_map_confirming(
    p: &Path,
    id: &str,
    map: &str,
    confirm_models: bool,
) -> orquesta_engine::R<orquesta_engine::job::Edited> {
    let job = orquesta_engine::JobId::new(id).unwrap();
    orquesta_engine::cases::EditMap {
        expected: orquesta_engine::job::map_digest(p, &job).unwrap_or_default(),
        job,
        map: orquesta_domain::research::read_map(map).unwrap(),
        confirm_models,
    }
    .execute(&orquesta_env::environment::Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
}

#[test]
fn an_edit_over_an_older_map_is_refused_and_writes_nothing() {
    let d = build();
    let p = d.path();
    repo(p, "");
    with_brief(p);
    propose(p, "st", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "st"], false));
    failure(&orquesta(p, &["run", "st"], false), 5);
    let job = orquesta_engine::JobId::new("st").unwrap();
    let map_file = job_dir(p, "st").join("output-map/.orquesta-map/map.yaml");
    let seen = orquesta_engine::job::map_digest(p, &job).unwrap();
    // Another tab saves first: the digest the first one holds no longer matches.
    let newer =
        "areas:\n  - name: pricing\n    decision: research\n    questions: [what does it cost]\n";
    edit_map_case(p, "st", newer).unwrap();
    let written = fs::read_to_string(&map_file).unwrap();
    let e = orquesta_engine::cases::EditMap {
        job: job.clone(),
        map: orquesta_domain::research::read_map(
            "areas:\n  - name: other\n    decision: research\n    questions: [q]\n",
        )
        .unwrap(),
        confirm_models: false,
        expected: seen,
    }
    .execute(&orquesta_env::environment::Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(e.to_string().contains("changed since you opened"), "{e}");
    assert_eq!(fs::read_to_string(&map_file).unwrap(), written);
}

#[test]
fn an_area_already_researched_cannot_be_removed_or_given_another_agent_after_approval() {
    let d = build();
    let p = d.path();
    up_to_map(p, "rs");
    // `users` fails its check, `business` passes: the job halts with one area researched.
    failure(
        &orquesta_value(p, &["run", "rs"], "FAKE_NO_FINDINGS", "users"),
        3,
    );
    let approved = job_dir(p, "rs").join("approved-map/.orquesta-map/map.yaml");
    let map = orquesta_domain::research::read_map(&fs::read_to_string(&approved).unwrap()).unwrap();
    let edit = |m: &orquesta_domain::research::Map| {
        edit_map_case(p, "rs", &serde_saphyr::to_string(m).unwrap())
    };
    let with = |f: &dyn Fn(&mut orquesta_domain::research::Map)| {
        let mut m = map.clone();
        f(&mut m);
        m
    };
    let area = |m: &mut orquesta_domain::research::Map, n: &str| {
        m.areas.iter().position(|a| a.name == n).unwrap()
    };
    // Another agent for the researched one, or removing it: refused, and the file is untouched.
    let before = fs::read_to_string(&approved).unwrap();
    let agent = Some(orquesta_domain::research::AreaAgent {
        harness: None,
        model: "claude-haiku-5-5".into(),
    });
    let e = edit(&with(&|m| {
        let i = area(m, "business");
        m.areas[i].agent = agent.clone();
    }))
    .unwrap_err();
    assert!(
        e.to_string().contains("business") && e.to_string().contains("already researched"),
        "{e}"
    );
    let e = edit(&with(&|m| {
        let i = area(m, "business");
        m.areas.remove(i);
    }))
    .unwrap_err();
    assert!(e.to_string().contains("already researched"), "{e}");
    assert_eq!(fs::read_to_string(&approved).unwrap(), before);
    // The one that did not pass can change agent, and the researched one can change its questions.
    edit(&with(&|m| {
        let i = area(m, "users");
        m.areas[i].agent = agent.clone();
    }))
    .unwrap();
    edit(&with(&|m| {
        let i = area(m, "business");
        m.areas[i].questions.push("one more".into());
    }))
    .unwrap();
}

#[test]
fn the_map_that_waits_can_be_edited_and_what_runs_is_the_edited_map() {
    let d = build();
    let p = d.path();
    repo(p, "");
    with_brief(p);
    propose(p, "em", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "em"], false));
    failure(&orquesta(p, &["run", "em"], false), 5);
    let map = "areas:\n  - name: pricing\n    decision: research\n    from: [actors, risks]\n    agent: {model: claude-haiku-5-5}\n    questions: [what does it cost]\n  - name: business\n    decision: not_applicable\n    why: not needed after all\n";
    edit_map_case(p, "em", map).unwrap();
    let written =
        fs::read_to_string(job_dir(p, "em").join("output-map/.orquesta-map/map.yaml")).unwrap();
    assert!(
        written.contains("pricing") && !written.contains("users"),
        "{written}"
    );
    // A map that breaks the rules is not saved.
    let before = written.clone();
    let broken = orquesta_domain::research::Map { areas: vec![] };
    let e = orquesta_engine::cases::EditMap {
        job: orquesta_engine::JobId::new("em").unwrap(),
        map: broken,
        confirm_models: false,
        expected: orquesta_engine::job::map_digest(p, &orquesta_engine::JobId::new("em").unwrap())
            .unwrap(),
    }
    .execute(&orquesta_env::environment::Environment::cli(
        p,
        std::sync::Arc::new(orquesta_core::Owner::for_test()),
    ))
    .unwrap_err();
    assert!(e.to_string().contains("at least one area"), "{e}");
    assert_eq!(
        fs::read_to_string(job_dir(p, "em").join("output-map/.orquesta-map/map.yaml")).unwrap(),
        before
    );
    ok(&orquesta(p, &["approve", "em"], false));
    ok(&orquesta(p, &["run", "em"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let inv = researchers(&calls);
    assert_eq!(inv.len(), 1, "only the edited map's area: {calls}");
    assert!(
        inv[0].contains("pricing") && inv[0].contains("claude-haiku-5-5"),
        "{calls}"
    );
    // Once the job ran to the end there is nothing left to change.
    assert!(edit_map_case(p, "em", map).is_err());
}

#[test]
fn an_approved_map_can_still_be_edited_while_nothing_runs_and_stays_approved() {
    let d = build();
    let p = d.path();
    repo(p, "");
    with_brief(p);
    propose(p, "ap", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "ap"], false));
    failure(&orquesta(p, &["run", "ap"], false), 5);
    ok(&orquesta(p, &["approve", "ap"], false));
    let id = orquesta_engine::JobId::new("ap").unwrap();
    let approved = job_dir(p, "ap").join("approved-map/.orquesta-map/map.yaml");
    let cheap = "areas:\n  - name: business\n    decision: research\n    agent: {model: claude-haiku-5-5}\n    questions: [who pays]\n  - name: users\n    decision: research\n    agent: {model: claude-haiku-5-5}\n    questions: [who uses it]\n";
    assert_eq!(
        edit_map_case(p, "ap", cheap).unwrap(),
        orquesta_engine::job::Edited::Saved
    );
    assert!(
        fs::read_to_string(&approved)
            .unwrap()
            .contains("claude-haiku-5-5")
    );
    assert!(
        fs::read_to_string(state_of(p).join("approvals.jsonl"))
            .unwrap()
            .contains("edited_after_approval")
    );
    // The policy asks to confirm an expensive model: nothing is written until the person does.
    let costly = cheap.replacen("claude-haiku-5-5", "claude-opus-x", 1);
    assert_eq!(
        edit_map_case(p, "ap", &costly).unwrap(),
        orquesta_engine::job::Edited::NeedsConfirmation(vec!["business".into()])
    );
    assert!(!fs::read_to_string(&approved).unwrap().contains("opus"));
    assert_eq!(
        edit_map_confirming(p, "ap", &costly, true).unwrap(),
        orquesta_engine::job::Edited::Saved
    );
    // While an operation holds the job, the map is not touched.
    let held = orquesta_engine::job::take_in_progress(
        &orquesta_core::Owner::for_test(),
        p,
        &id,
        orquesta_engine::job::Operation::Research,
        &orquesta_env::origin::Origin::cli(),
    )
    .unwrap();
    assert_eq!(
        orquesta_engine::job::editing(p, &id),
        orquesta_engine::job::MapEditing::Running
    );
    assert!(edit_map_case(p, "ap", cheap).is_err());
    drop(held);
    // The approval stands and the research runs the edited map.
    ok(&orquesta(p, &["run", "ap"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let inv = researchers(&calls);
    assert_eq!(inv.len(), 2, "{calls}");
    assert!(
        inv.iter()
            .any(|l| l.contains("business") && l.contains("claude-opus-x")),
        "{calls}"
    );
    assert!(
        inv.iter()
            .any(|l| l.contains("users") && l.contains("claude-haiku-5-5")),
        "{calls}"
    );
}

/// What the areas found lives in the project's tree, not in the job's folder: the page has to be
/// able to list and read it, and only it (never another file of the project, never through a link).
#[test]
fn the_findings_of_the_research_are_listed_and_read_from_the_project_tree() {
    use orquesta_engine::job::queries::{ArtifactError, area_files, area_findings, read_artifact};
    let d = build();
    let p = d.path();
    repo(p, "");
    with_brief(p);
    propose(p, "ap", &format!("steps:\n{RESEARCH}"));
    ok(&orquesta(p, &["approve", "ap"], false));
    failure(&orquesta(p, &["run", "ap"], false), 5);
    ok(&orquesta(p, &["approve", "ap"], false));
    let id = orquesta_engine::JobId::new("ap").unwrap();
    assert!(area_files(p, &id).is_empty(), "nothing was researched yet");
    assert!(area_findings(p, &id).is_empty());
    ok(&orquesta(p, &["run", "ap"], false));
    // The row of each area can say what it found: the same files, in the shape the design checks.
    let found = area_findings(p, &id);
    let areas: Vec<&str> = found.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(areas, ["business", "users"], "{found:?}");
    assert!(found.iter().all(|(_, f)| !f.is_empty() && f[0].number == 1));
    let listed: Vec<String> = area_files(p, &id).into_iter().map(|f| f.path).collect();
    for area in ["business", "users"] {
        let findings = format!("docs/understanding/research/{area}/findings.md");
        assert!(listed.contains(&findings), "{listed:?}");
        match read_artifact(p, &id, &findings, 1 << 20, true) {
            Ok(read) => assert!(!read.text.is_empty()),
            Err(_) => panic!("{findings} could not be read"),
        }
    }
    // Only inside the folders the research writes, and never leaving the project.
    for path in [
        "README.md",
        "docs/understanding/research/../../../README.md",
        "/etc/hostname",
    ] {
        fs::write(p.join("README.md"), "not served").unwrap();
        let refused = read_artifact(p, &id, path, 1 << 20, true);
        assert!(
            matches!(refused, Err(ArtifactError::PathNotFound { .. })),
            "{path}"
        );
    }
    // A folder replaced by a link is not followed, to list or to read.
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.md"), "outside").unwrap();
    fs::remove_dir_all(p.join("docs/understanding/research")).unwrap();
    std::os::unix::fs::symlink(outside.path(), p.join("docs/understanding/research")).unwrap();
    assert!(area_files(p, &id).is_empty());
    assert!(area_findings(p, &id).is_empty());
    assert!(
        read_artifact(
            p,
            &id,
            "docs/understanding/research/secret.md",
            1 << 20,
            true
        )
        .is_err()
    );
}

/// The step of a Design job writes its answer in the project's tree: the job says which file is the
/// answer once it exists, and it is read with the same confinement as what a research found.
#[test]
fn a_design_job_says_which_file_is_its_answer() {
    use orquesta_engine::job::queries::{ANSWER_FILE, answer_path, area_files, read_artifact};
    let d = build();
    let p = d.path();
    repo(p, "");
    let new = [
        "new",
        "u",
        "--intent",
        "design",
        "--harness",
        "claude",
        "--model",
        "m",
    ];
    ok(&orquesta(
        p,
        &[&new[..], &["WRITE_ANSWER what does it bill"]].concat(),
        false,
    ));
    ok(&orquesta(p, &["approve", "u"], false));
    let id = orquesta_engine::JobId::new("u").unwrap();
    assert_eq!(answer_path(p, &id), None, "nothing was answered yet");
    ok(&orquesta(p, &["run", "u"], false));
    assert_eq!(answer_path(p, &id).as_deref(), Some(ANSWER_FILE));
    let listed: Vec<String> = area_files(p, &id).into_iter().map(|f| f.path).collect();
    assert_eq!(listed, [ANSWER_FILE]);
    match read_artifact(p, &id, ANSWER_FILE, 1 << 20, true) {
        Ok(read) => assert!(read.text.contains("It bills monthly")),
        Err(_) => panic!("the answer could not be read"),
    }
    // A link in place of the folder is not followed.
    fs::remove_dir_all(p.join(".orquesta-answer")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("answer.md"), "outside").unwrap();
    std::os::unix::fs::symlink(outside.path(), p.join(".orquesta-answer")).unwrap();
    assert_eq!(answer_path(p, &id), None);
}
