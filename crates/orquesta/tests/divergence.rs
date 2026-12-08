#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]
#![expect(
    clippy::too_many_lines,
    reason = "the 80-line limit is for production code; a scenario test reads from top to bottom"
)]

//! Divergence, approach map and approval of outputs.

mod common;
use common::*;

use std::fs;

// A divergence of three approaches and a step that continues with what they proposed.
const WITH_DIVERGENCE: &str = "steps:
  - name: idea
    harness: claude
    model: m
    session: new
    task: PROPOSE how to cut the service
    divergence: [generalize, change-deliverable, eliminate]
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT the best one
    writes: [.orquesta-author/]
";

#[test]
fn each_approach_runs_apart_without_seeing_others_and_the_judge_lets_proceed() {
    let d = build();
    let p = d.path();
    propose(p, "d1", WITH_DIVERGENCE);
    ok(&orquesta(p, &["approve", "d1"], false));
    ok(&orquesta(p, &["run", "d1"], false));
    let r = p.canonicalize().unwrap().display().to_string();
    let t = job_dir(p, "d1");
    let approaches = ["generalize", "change-deliverable", "eliminate"];
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        5,
        "three approaches, the judge and the author: {calls}"
    );
    assert!(
        calls.lines().all(|l| !l.contains("--resume")),
        "all with a new session: {calls}"
    );
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    for e in approaches {
        let own = format!("{r}/.orquesta-divergence/idea/{e}");
        let run = docker
            .lines()
            .find(|l| {
                l.starts_with("run ")
                    && l.contains("orquesta.step=d1/")
                    && l.contains(&format!("-idea-{e}"))
            })
            .expect(&docker);
        assert!(
            run.contains(&format!("-v {r}:{r}:ro -w")) && run.contains(&format!("-v {own}:{own} ")),
            "{run}"
        );
        for other in approaches.iter().filter(|o| **o != e).chain(&["judge"]) {
            assert!(
                run.contains(&format!("--tmpfs {r}/.orquesta-divergence/idea/{other} ")),
                "{e} no ve a {other}: {run}"
            );
        }
        assert!(!run.contains(&format!("--tmpfs {own} ")), "{run}");
        // The logs of the other approaches also say what they propose.
        assert!(
            run.contains(&format!("--tmpfs {} ", job_dir(p, "d1").display())),
            "{run}"
        );
        assert!(
            fs::read_to_string(t.join(format!("divergence-idea-{e}.md")))
                .unwrap()
                .contains("## What it costs")
        );
    }
    let with_judge = docker
        .lines()
        .find(|l| l.starts_with("run ") && l.contains("orquesta.step=d1/04-idea-judge"))
        .expect(&docker);
    assert!(
        !with_judge.contains("--tmpfs"),
        "the judge sees all the proposals: {with_judge}"
    );
    let judge_prompt = calls
        .lines()
        .find(|l| l.contains("judgment.md"))
        .expect(&calls);
    assert!(
        judge_prompt.contains("divergence-idea-eliminate.md")
            && judge_prompt.contains("## generalize / eliminate"),
        "{judge_prompt}"
    );
    assert!(
        fs::read_to_string(t.join("divergence-idea-judgment.md"))
            .unwrap()
            .contains("**Verdict.** distinct")
    );
    // The logs do not overwrite each other even when running in parallel.
    let logs: Vec<String> = fs::read_dir(&t)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".jsonl"))
        .collect();
    assert_eq!(logs.len(), 5, "{logs:?}");
    assert!(
        logs.contains(&"04-idea-judge.jsonl".to_string())
            && logs.contains(&"05-author.jsonl".to_string()),
        "{logs:?}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn if_the_judge_sees_variants_it_halts_with_the_pair() {
    let d = build();
    let p = d.path();
    propose(p, "d2", WITH_DIVERGENCE);
    ok(&orquesta(p, &["approve", "d2"], false));
    let o = orquesta_value(p, &["run", "d2"], "FAKE_VERDICT", "variants");
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("generalize / change-deliverable")
            && err.contains("change-deliverable / eliminate"),
        "{err}"
    );
    assert_eq!(
        fs::read_to_string(p.join("llamadas.log"))
            .unwrap()
            .lines()
            .count(),
        4,
        "the author does not start"
    );
    assert!(state(p).contains("halted"));
}

#[test]
fn pause_stops_fan_out_and_resume_keeps_what_was_done() {
    let d = build();
    let p = d.path();
    propose(p, "d4", WITH_DIVERGENCE);
    ok(&orquesta(p, &["approve", "d4"], false));
    // With a cap of 1, the first approach requests the pause: the second is not even launched.
    let pause_file = job_dir(p, "d4").join("pause");
    let o = orquesta_vars(
        p,
        &["run", "d4", "--parallel", "1"],
        &[("FAKE_PAUSE", pause_file.to_str().unwrap())],
    );
    assert_eq!(
        o.status.code(),
        Some(6),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        1,
        "only the approach in flight: {calls}"
    );
    assert!(
        p.join(".orquesta-divergence/idea/generalize/proposal.md")
            .exists()
    );
    assert!(state(p).contains("paused"), "{}", state(p));
    // Resuming keeps `generalize`, runs the other two and the judge, and continues with the author.
    ok(&orquesta(p, &["resume", "d4", "--parallel", "1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 5, "{calls}");
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("/proposal.md`"))
            .count(),
        3,
        "the paused approach is not repeated: {calls}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn stopping_cuts_fan_out_and_resuming_keeps_what_was_done() {
    let d = build();
    let p = d.path();
    propose(p, "d5", WITH_DIVERGENCE);
    ok(&orquesta(p, &["approve", "d5"], false));
    // The stop arrives while the first approach runs: the second is not launched.
    let stop = job_dir(p, "d5").join("stop");
    let o = orquesta_vars(
        p,
        &["run", "d5", "--parallel", "1"],
        &[("FAKE_STOP", stop.to_str().unwrap())],
    );
    assert_eq!(
        o.status.code(),
        Some(6),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        1,
        "only the approach in flight: {calls}"
    );
    assert!(
        p.join(".orquesta-divergence/idea/generalize/proposal.md")
            .exists()
    );
    assert!(state(p).contains("paused"), "{}", state(p));
    // Resuming keeps `generalize`, runs the other two and the judge, and continues with the author.
    ok(&orquesta(p, &["resume", "d5", "--parallel", "1"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(calls.lines().count(), 5, "{calls}");
    assert_eq!(
        calls
            .lines()
            .filter(|l| l.contains("/proposal.md`"))
            .count(),
        3,
        "the stopped approach is not repeated: {calls}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn a_proposal_without_shape_is_asked_to_fix_once_in_its_session() {
    let d = build();
    let p = d.path();
    propose(p, "d3", WITH_DIVERGENCE);
    ok(&orquesta(p, &["approve", "d3"], false));
    ok(&orquesta_env(p, &["run", "d3"], "FAKE_BAD_PROPOSAL"));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fixes: Vec<&str> = calls.lines().filter(|l| l.contains("--resume")).collect();
    assert_eq!(fixes.len(), 3, "{calls}");
    assert!(
        fixes
            .iter()
            .all(|l| l.contains("section `## What it costs`")),
        "{calls}"
    );
    let t = job_dir(p, "d3");
    for (n, e) in [
        (1, "generalize"),
        (2, "change-deliverable"),
        (3, "eliminate"),
    ] {
        assert!(
            t.join(format!("{n:02}-idea-{e}-shape.jsonl")).exists(),
            "{e}"
        );
    }
    assert!(state(p).contains("run"));
}

// A divergence of the three-approach map and a step that continues with what they proposed.
const WITH_MAP: &str = "steps:
  - name: map
    harness: claude
    model: m
    session: new
    task: PROPOSE what to investigate
    map_divergence: [actors, risks, money]
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT the best one
    writes: [.orquesta-author/]
";

#[test]
fn each_map_approach_runs_apart_and_proceeds_without_judge() {
    let d = build();
    let p = d.path();
    propose(p, "m1", WITH_MAP);
    ok(&orquesta(p, &["approve", "m1"], false));
    // Without a judge, the fake judge seeing variants changes nothing.
    ok(&orquesta_value(
        p,
        &["run", "m1"],
        "FAKE_VERDICT",
        "variants",
    ));
    let r = p.canonicalize().unwrap().display().to_string();
    let t = job_dir(p, "m1");
    let approaches = ["actors", "risks", "money"];
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        4,
        "three approaches and the author, without a judge: {calls}"
    );
    assert!(
        calls
            .lines()
            .all(|l| !l.contains("--resume") && !l.contains("judgment.md")),
        "{calls}"
    );
    assert!(
        calls.contains("who touches the problem") && calls.contains("who pays"),
        "the fixed text of each approach: {calls}"
    );
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    for e in approaches {
        let own = format!("{r}/.orquesta-divergence/map/{e}");
        let run = docker
            .lines()
            .find(|l| {
                l.starts_with("run ")
                    && l.contains("orquesta.step=m1/")
                    && l.contains(&format!("-map-{e}"))
            })
            .expect(&docker);
        assert!(
            run.contains(&format!("-v {r}:{r}:ro -w")) && run.contains(&format!("-v {own}:{own} ")),
            "{run}"
        );
        for other in approaches.iter().filter(|o| **o != e) {
            assert!(
                run.contains(&format!("--tmpfs {r}/.orquesta-divergence/map/{other} ")),
                "{e} no ve a {other}: {run}"
            );
        }
        assert!(
            !run.contains(&format!("--tmpfs {own} ")) && !run.contains("/judge"),
            "{run}"
        );
        assert!(
            run.contains(&format!("--tmpfs {} ", job_dir(p, "m1").display())),
            "{run}"
        );
        assert!(
            fs::read_to_string(t.join(format!("divergence-map-{e}.md")))
                .unwrap()
                .contains("## What others would miss\nThe client's blog")
        );
    }
    assert!(!t.join("divergence-map-judgment.md").exists());
    assert!(state(p).contains("run"));
}

#[test]
fn a_map_proposal_without_shape_is_asked_to_fix_once_in_its_session() {
    let d = build();
    let p = d.path();
    propose(p, "m2", WITH_MAP);
    ok(&orquesta(p, &["approve", "m2"], false));
    ok(&orquesta_env(p, &["run", "m2"], "FAKE_BAD_PROPOSAL"));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let fixes: Vec<&str> = calls.lines().filter(|l| l.contains("--resume")).collect();
    assert_eq!(fixes.len(), 3, "{calls}");
    assert!(
        fixes
            .iter()
            .all(|l| l.contains("section `## What others would miss` is empty")),
        "{calls}"
    );
    let t = job_dir(p, "m2");
    for e in ["actors", "risks", "money"] {
        assert!(
            fs::read_to_string(t.join(format!("divergence-map-{e}.md")))
                .unwrap()
                .contains("The client's blog"),
            "{e}"
        );
    }
    assert!(state(p).contains("run"));
}

#[test]
fn running_waits_for_person_approval_with_code_5() {
    let d = build();
    let p = d.path();
    propose(p, "a1", WITH_APPROVAL);
    ok(&orquesta(p, &["approve", "a1"], false));
    let o = orquesta(p, &["run", "a1", "--json"], false);
    assert_eq!(
        o.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["reason"], "wait");
    assert_eq!(v["stage"], "wait");
    let evidence = v["evidence"].as_str().unwrap();
    assert!(
        evidence.contains("output-author") && evidence.contains("orquesta approve a1"),
        "{v}"
    );
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    assert_eq!(
        calls.lines().count(),
        2,
        "author and review; nothing from `segundo` runs: {calls}"
    );
    assert!(job_dir(p, "a1").join("output-author/docs/x.md").exists());
    // While waiting, `run` does not advance.
    assert_eq!(orquesta(p, &["run", "a1"], false).status.code(), Some(64));
    // Rejecting is recorded and leaves the stage as it is.
    ok(&orquesta(
        p,
        &["reject", "a1", "the diagram is missing"],
        false,
    ));
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    let last_run = registry.lines().last().unwrap();
    assert!(
        last_run.contains("rejected")
            && last_run.contains("the diagram is missing")
            && last_run.contains("output-author"),
        "{last_run}"
    );
    assert!(state(p).contains("wait"));
}

#[test]
fn approving_the_output_freezes_it_and_running_proceeds_with_the_next_step() {
    let d = build();
    let p = d.path();
    propose(p, "a2", WITH_APPROVAL);
    ok(&orquesta(p, &["approve", "a2"], false));
    assert_eq!(orquesta(p, &["run", "a2"], false).status.code(), Some(5));
    ok(&orquesta(p, &["approve", "a2"], false));
    let t = job_dir(p, "a2");
    assert_eq!(
        fs::read_to_string(t.join("approved-author/docs/x.md")).unwrap(),
        "# Design\none\n"
    );
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    let last_run = registry.lines().last().unwrap();
    assert!(
        last_run.contains("as_is") && last_run.contains("output-author"),
        "{last_run}"
    );
    assert!(state(p).contains("ready"));
    ok(&orquesta(p, &["run", "a2"], false));
    let calls = fs::read_to_string(p.join("llamadas.log")).unwrap();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3, "{calls}");
    assert!(
        lines[2].contains("FOLLOW two")
            && !lines[2].contains("--resume")
            && lines[2].contains("NOTE from author"),
        "{calls}"
    );
    assert!(state(p).contains("run"));
}

#[test]
fn editing_output_before_approving_is_recorded() {
    let d = build();
    let p = d.path();
    propose(p, "a3", WITH_APPROVAL);
    ok(&orquesta(p, &["approve", "a3"], false));
    assert_eq!(orquesta(p, &["run", "a3"], false).status.code(), Some(5));
    let t = job_dir(p, "a3");
    fs::write(t.join("output-author/docs/x.md"), "# Design\ntwo\n").unwrap();
    ok(&orquesta(p, &["approve", "a3"], false));
    let registry = fs::read_to_string(state_of(p).join("approvals.jsonl")).unwrap();
    let last_run = registry.lines().last().unwrap();
    assert!(
        last_run.contains("edited") && last_run.contains("\"changed_lines\":1"),
        "{last_run}"
    );
    assert_eq!(
        fs::read_to_string(t.join("approved-author/docs/x.md")).unwrap(),
        "# Design\ntwo\n",
        "what is approved is what was edited"
    );
}

#[test]
fn a_step_that_does_not_leave_what_it_says_to_produce_halts() {
    let d = build();
    let p = d.path();
    propose(
        p,
        "a4",
        &WITH_APPROVAL.replace("PRODUCE the design", "NADA"),
    );
    ok(&orquesta(p, &["approve", "a4"], false));
    let o = orquesta(p, &["run", "a4"], false);
    assert_eq!(
        o.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("docs/x.md"));
    assert!(state(p).contains("halted"));
}

#[test]
fn a_divergence_with_policy_is_not_covered_by_the_tmpfs() {
    let d = build();
    let p = d.path();
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(
        p.join(".orquesta/policy.yaml"),
        "subagents:\n  parallel: 1\n",
    )
    .unwrap();
    propose(p, "d3", WITH_DIVERGENCE);
    ok(&orquesta(p, &["approve", "d3"], false));
    ok(&orquesta(p, &["run", "d3"], false));
    let job = job_dir(p, "d3").display().to_string();
    let hooks = state_of(p).join("hooks").join("d3").display().to_string();
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let run = docker
        .lines()
        .find(|l| l.starts_with("run ") && l.contains(&format!("--tmpfs {job} ")))
        .expect(&docker);
    // The settings cannot live under the directory the tmpfs covers, or Claude does not start.
    assert!(run.contains(&format!("--settings {hooks}/")), "{run}");
    assert!(!run.contains(&format!("--settings {job}")), "{run}");
    assert!(
        run.contains(&format!("-v {hooks}/")) && run.contains(":/run/orquesta-caps:rw"),
        "{run}"
    );
    let dir = fs::read_dir(format!("{hooks}/01-idea-generalize"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect::<Vec<_>>();
    assert!(
        dir.iter().any(|p| p
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("claude-settings")
            && p.is_file()),
        "{dir:?}"
    );
}
