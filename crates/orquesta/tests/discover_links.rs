//! Findable questions and links between jobs.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;

use std::fs;
use std::path::Path;
use std::process::Output;

#[test]
fn a_findable_question_is_researched_without_waking_the_person() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "q13",
            "--harness",
            "claude",
            "--model",
            "m",
            "IMPLEMENT",
        ],
        &[
            ("FAKE_QUESTION", "discoverable"),
            ("FAKE_QUESTION_IF", "Before implementing, read the request"),
        ],
    );
    // The question is `short`, but findable: it does not cut the author off.
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let plan = plan_yaml(&job_dir(p, "q13"), "combination.yaml");
    assert!(
        plan.contains("discover-q-1") && plan.contains("follow-up-author"),
        "{plan}"
    );
    let ds = decisions_of(p, "q13");
    assert!(
        ds.contains("mark: researched") && ds.contains("3.5"),
        "{ds}"
    );
    let follow_up = fs::read_dir(job_dir(p, "q13"))
        .unwrap()
        .flatten()
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .ends_with("follow-up-author.prompt.md")
        })
        .map(|e| fs::read_to_string(e.path()).unwrap())
        .unwrap_or_default();
    assert!(
        follow_up.contains("3.5"),
        "the author resumes with what was found out: {follow_up}"
    );
}

#[test]
fn a_question_that_someone_answers_is_not_researched() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "q15",
            "--harness",
            "claude",
            "--model",
            "m",
            "IMPLEMENT",
        ],
        &[
            ("FAKE_QUESTION", "answers"),
            ("FAKE_QUESTION_IF", "Before implementing, read the request"),
        ],
    );
    // It is `partial`: it halts what depends on the step and waits for the person, with no step that
    // researches it.
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let plan = plan_yaml(&job_dir(p, "q15"), "combination.yaml");
    assert!(!plan.contains("discover-"), "{plan}");
    let ds = decisions_of(p, "q15");
    assert!(
        ds.contains("mark: open") && ds.contains("Juan Manuel"),
        "{ds}"
    );
}

#[test]
fn unknowns_return_to_person() {
    let d = build();
    let p = d.path();
    let o = orquesta_vars(
        p,
        &[
            "new",
            "q14",
            "--harness",
            "claude",
            "--model",
            "m",
            "IMPLEMENT",
        ],
        &[
            ("FAKE_QUESTION", "discoverable"),
            ("FAKE_QUESTION_IF", "Before implementing, read the request"),
            ("FAKE_INVESTIGATE_NOTHING", "1"),
        ],
    );
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let ds = decisions_of(p, "q14");
    assert!(
        ds.contains("mark: open")
            && !ds.contains("is_discovered")
            && ds.contains("sets no average"),
        "{ds}"
    );
}

fn new_in(p: &Path, args: &[&str]) {
    let mut a = vec!["new"];
    a.extend_from_slice(args);
    ok(&orquesta(p, &a, false));
}

fn last_call(p: &Path) -> String {
    fs::read_to_string(p.join("llamadas.log"))
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .to_string()
}

#[test]
fn dependent_sees_files_and_notes_of_origin() {
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    repo(origin, "");
    new_in(
        origin,
        &["t1", "--harness", "claude", "--model", "m", "PRODUCE docs"],
    );
    let path = origin.canonicalize().unwrap().join("docs/x.md");
    let path = path.display().to_string();
    let part = format!("t1@{}", origin.display());
    new_in(
        dep,
        &[
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            &part,
            "keep going",
        ],
    );
    let last_run = last_call(dep);
    assert!(last_run.contains("NOTE from author"), "{last_run}");
    assert!(last_run.contains(&path), "{last_run}");
    let docker = fs::read_to_string(dep.join("docker.log")).unwrap();
    assert!(docker.contains(&format!("{path}:{path}:ro")), "{docker}");
}

#[test]
fn link_with_empty_part_validates_the_job() {
    // Before the M7 change, an empty `--part-of` linked nothing, but it did validate the id and the
    // job's existence. It has to keep giving the same error.
    let d = build();
    let o = orquesta_vars(d.path(), &["link", "does-not-exist", "--part-of", ""], &[]);
    assert_eq!(
        o.status.code(),
        Some(66),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("does not exist"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn an_origin_from_the_same_project_is_mounted_read_only() {
    let d = build();
    let p = d.path();
    repo(p, "");
    new_in(
        p,
        &["t1", "--harness", "claude", "--model", "m", "PRODUCE docs"],
    );
    new_in(
        p,
        &[
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            "t1",
            // `t1` has not been approved: its change is still in the tree.
            "--confirm-shared-tree",
            "keep going",
        ],
    );
    let last_run = last_call(p);
    assert!(last_run.contains("docs/x.md"), "{last_run}");
    let path = p.canonicalize().unwrap().join("docs/x.md");
    let path = path.display().to_string();
    let docker = fs::read_to_string(p.join("docker.log")).unwrap();
    let ultimo_run = docker
        .lines()
        .rev()
        .find(|l| l.starts_with("run "))
        .unwrap();
    // Above the project's writable mount: the dependent cannot touch it.
    assert!(
        ultimo_run.contains(&format!("{path}:{path}:ro")),
        "{ultimo_run}"
    );
}

#[test]
fn a_deleted_origin_warns_and_does_not_halt() {
    let d = build();
    let p = d.path();
    new_in(
        p,
        &["t1", "--harness", "claude", "--model", "m", "design X"],
    );
    new_in(
        p,
        &[
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            "t1",
            "keep going",
        ],
    );
    fs::remove_dir_all(job_dir(p, "t1")).unwrap();
    ok(&orquesta(p, &["continue", "t2", "again"], false));
    let last_run = last_call(p);
    assert!(last_run.contains("could not be read"), "{last_run}");
}

const COMBINATION_AUTHOR_REVIEW: &str = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: IMPLEMENT, writes: [docs/], depends_on: []}\n  - {name: auditar, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-rev/], depends_on: [author]}\n";

/// t1 with an open `free` question and t2 starting from t1 with the approved plan; `mode` says who
/// in t2 declares the inherited one, and `level` says at what level.
fn dependent_with_inherited(p: &Path, mode: &str, level: &str) -> Output {
    ok(&orquesta_value(
        p,
        &["new", "t1", "--harness", "claude", "--model", "m", "x"],
        "FAKE_QUESTION",
        "free",
    ));
    ok(&orquesta_vars(
        p,
        &[
            "new",
            "t2",
            "--plan",
            "x",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            "t1",
        ],
        &[("FAKE_COMBINATION", COMBINATION_AUTHOR_REVIEW)],
    ));
    ok(&orquesta(p, &["approve", "t2"], false));
    orquesta_vars(
        p,
        &["run", "t2"],
        &[("FAKE_QUESTION", mode), ("FAKE_LEVEL", level)],
    )
}

fn reviewed_t2(p: &Path) -> bool {
    has_mark(&job_dir(p, "t2"), "paso-auditar.hecho")
}

#[test]
fn a_free_one_at_origin_cuts_in_dependent_and_holds_its_step() {
    let d = build();
    let p = d.path();
    let o = dependent_with_inherited(p, "inherited", "partial");
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!reviewed_t2(p));
    let halt = halt_reason(&job_dir(p, "t2"));
    assert!(
        halt.contains("t1/Q-1") && halt.contains("auditar"),
        "{halt}"
    );
    // With the free one still open in t1 and no declaration, the origin still does not halt t1.
    ok(&orquesta(
        p,
        &["decide", "t1", "Q-1", "--answer", "x"],
        false,
    ));
    ok(&orquesta(p, &["run", "t2"], false));
    assert!(reviewed_t2(p));
}

#[test]
fn approving_dependent_refuses_with_open_inherited() {
    let d = build();
    let p = d.path();
    ok(&dependent_with_inherited(
        p,
        "inherited_reviewer",
        "partial",
    ));
    let o = orquesta(p, &["approve", "t2"], false);
    assert_eq!(
        o.status.code(),
        Some(64),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("t1/Q-1"), "{e}");
}

#[test]
fn an_inherited_short_one_halts_the_author_and_runs_when_answered_at_origin() {
    let d = build();
    let p = d.path();
    let o = dependent_with_inherited(p, "inherited", "short");
    assert_eq!(
        o.status.code(),
        Some(8),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!reviewed_t2(p));
    ok(&orquesta(
        p,
        &["decide", "t1", "Q-1", "--answer", "x"],
        false,
    ));
    ok(&orquesta(p, &["run", "t2"], false));
    assert!(reviewed_t2(p));
}

fn up_to_date_of(p: &Path, id: &str) -> u64 {
    let y = job_yaml(&job_dir(p, id));
    y.lines()
        .find_map(|l| l.strip_prefix("up_to_date_unix: "))
        .map_or(0, |n| n.trim().parse().unwrap())
}

#[test]
fn held_resuming_with_answered_inherited_leaves_up_to_date() {
    let d = build();
    let p = d.path();
    let o = dependent_with_inherited(p, "inherited", "short");
    assert_eq!(o.status.code(), Some(8));
    // Without `up_to_date_unix`, any answer is later: it does not depend on landing in the same second.
    let dir = job_dir(p, "t2");
    let t = job_yaml(&dir);
    let t: Vec<&str> = t
        .lines()
        .filter(|l| !l.starts_with("up_to_date_unix:"))
        .collect();
    write_job_yaml(&dir, &t.join("\n"));
    ok(&orquesta(
        p,
        &["decide", "t1", "Q-1", "--answer", "x"],
        false,
    ));
    ok(&orquesta(p, &["run", "t2"], false));
    assert!(reviewed_t2(p));
    // The author that resumed received the answer: no other step is needed to catch up.
    assert!(up_to_date_of(p, "t2") > 0);
}

/// Sets t1's approval unix by hand (in the state and in the snapshot): the tests do not depend on
/// the clock or on two approvals landing in different seconds.
fn set_approval(origin: &Path, unix: u64) {
    let t1 = job_dir(origin, "t1");
    let path = t1.join("approved.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    v["unix"] = serde_json::json!(unix);
    fs::write(&path, v.to_string()).unwrap();
    let t = job_yaml(&t1);
    let t: Vec<String> = t
        .lines()
        .map(|l| match l.trim_start().strip_prefix("unix: ") {
            Some(_) => format!("{}unix: {unix}", &l[..l.len() - l.trim_start().len()]),
            None => l.to_string(),
        })
        .collect();
    write_job_yaml(&t1, &t.join("\n"));
}

/// t1 in `origin` and t2 in `dep` with `--part-of t1@origin`, both approved; then t1 is approved
/// again with `docs/x.md` changed, so t2 received a change.
fn dependent_with_origin_reapproved(origin: &Path, dep: &Path) {
    repo(origin, ".orquesta/\n");
    repo(dep, ".orquesta/\n");
    new_in(
        origin,
        &["t1", "--harness", "claude", "--model", "m", "PRODUCE docs"],
    );
    ok(&orquesta(origin, &["approve", "t1"], false));
    set_approval(origin, 1_000_000);
    let part = format!("t1@{}", origin.display());
    new_in(
        dep,
        &[
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            &part,
            "keep going",
        ],
    );
    ok(&orquesta(dep, &["approve", "t2"], false));
    // A new dependent of an already approved origin is up to date: there is no news.
    assert_eq!(pending_up_to_date(dep), 0);
    // t1 is reopened by hand and approved again with other content.
    let dir = job_dir(origin, "t1");
    let t = job_yaml(&dir);
    write_job_yaml(&dir, &t.replace("stage: approved", "stage: run"));
    fs::write(origin.join("docs/x.md"), "# Design\ntwo\n").unwrap();
    ok(&orquesta(origin, &["approve", "t1"], false));
}

fn pending_up_to_date(p: &Path) -> usize {
    let o = orquesta(p, &["pending", "--json"], false);
    String::from_utf8_lossy(&o.stdout)
        .matches("catch_up")
        .count()
}

#[test]
fn catch_up_with_model_runs_the_new_step_with_it() {
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    dependent_with_origin_reapproved(origin, dep);
    ok(&orquesta(
        dep,
        &["catch-up", "t2", "--model", "other-model"],
        false,
    ));
    let run = fs::read_to_string(dep.join("llamadas.log"))
        .unwrap()
        .lines()
        .find(|l| l.contains("News reached this job"))
        .expect("the catch-up step did not run")
        .to_string();
    assert!(run.contains("other-model"), "{run}");
}

#[test]
fn catch_up_end_to_end() {
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    dependent_with_origin_reapproved(origin, dep);
    assert_eq!(pending_up_to_date(dep), 1);
    let steps = |p: &Path| fs::read_dir(job_dir(p, "t2")).unwrap().count();
    let before = steps(dep);
    ok(&orquesta(dep, &["catch-up", "t2"], false));
    assert!(steps(dep) > before);
    let last_run = fs::read_to_string(dep.join("llamadas.log"))
        .unwrap()
        .lines()
        .find(|l| l.contains("News reached this job"))
        .expect("the catch-up step did not run")
        .to_string();
    assert!(!last_run.contains("--resume"), "{last_run}");
    assert!(last_run.contains("docs/x.md"), "{last_run}");
    // A real diff: what was taken when created, against what is approved now.
    assert!(
        last_run.contains("-one") && last_run.contains("+two"),
        "{last_run}"
    );
    // The agent saw it whole, but the plan in `state.json` does not carry it: it lives beside the job.
    let state = fs::read_to_string(job_dir(dep, "t2").join("state.json")).unwrap();
    assert!(!state.contains("+two"), "the diff is in the state: {state}");
    let attachments = job_dir(dep, "t2").join("attachments");
    assert!(
        fs::read_dir(attachments).unwrap().count() > 0,
        "the attachment is missing"
    );
    assert_eq!(pending_up_to_date(dep), 0);
}

/// The job page as the API serves it, with the part that is completed on every read.
fn detail_of(p: &Path, id: &str) -> serde_json::Value {
    let id = orquesta_engine::JobId::new(id).unwrap();
    let mut d =
        orquesta_presentation::view::detail::build(p, &id, false, orquesta_core::Locale::En)
            .unwrap()
            .unwrap();
    orquesta_presentation::view::detail::complete_changes(p, &id, &mut d).unwrap();
    serde_json::to_value(&d).unwrap()
}

/// A.5: the page and the lists say which origin changed under the job; "keep as is" takes it as seen
/// without running anything, while a plain re-link does not absorb the change.
#[test]
fn an_out_of_date_base_is_shown_and_kept_as_is_without_running() {
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    dependent_with_origin_reapproved(origin, dep);
    let v = detail_of(dep, "t2");
    assert_eq!(v["row"]["out_of_date"], serde_json::json!(["t1"]), "{v}");
    let o = &v["origins"][0];
    assert_eq!(o["job"], "t1", "{v}");
    assert_eq!(o["changed"], true, "{v}");
    assert_eq!(o["accessible"], true, "{v}");
    assert!(o["files"].to_string().contains("docs/x.md"), "{o}");
    let part = format!("t1@{}", origin.display());
    ok(&orquesta(dep, &["link", "t2", "--part-of", &part], false));
    assert_eq!(detail_of(dep, "t2")["origins"][0]["changed"], true);
    let calls = || fs::read_to_string(dep.join("llamadas.log")).unwrap();
    let before = calls();
    let kept = orquesta(
        dep,
        &["link", "t2", "--part-of", &part, "--keep-base"],
        false,
    );
    ok(&kept);
    assert!(
        String::from_utf8_lossy(&kept.stdout).contains("keeps its base"),
        "{}",
        String::from_utf8_lossy(&kept.stdout)
    );
    assert_eq!(calls(), before, "keeping the base must not run an agent");
    assert_eq!(pending_up_to_date(dep), 0);
    let v = detail_of(dep, "t2");
    assert_eq!(v["row"]["out_of_date"], serde_json::json!([]), "{v}");
    assert_eq!(v["origins"][0]["changed"], false, "{v}");
}

#[test]
fn updates_arriving_during_step_wait_for_next() {
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    dependent_with_origin_reapproved(origin, dep);
    // As if t1 had been approved in the middle of the step: its approval is later than the start.
    let future = 4_000_000_000u64;
    set_approval(origin, future);
    ok(&orquesta(dep, &["catch-up", "t2"], false));
    // The origin was not left as seen, so news keeps arriving. (The pending item is not visible here
    // because the review of the step left findings, and those go first.)
    let yaml = job_yaml(&job_dir(dep, "t2"));
    assert!(!yaml.contains(&future.to_string()), "{yaml}");
    ok(&orquesta(dep, &["catch-up", "t2"], false));
}

#[test]
fn up_to_date_with_open_cut_fails_and_does_not_reopen() {
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    dependent_with_origin_reapproved(origin, dep);
    write_decisions_yaml(
        &job_dir(dep, "t2"),
        "- id: Q-1\n  question: q\n  level: short\n  depends: x\n  step: author\n  mark: open\n  unix: 1\n",
    );
    let o = orquesta(dep, &["catch-up", "t2"], false);
    assert_ne!(o.status.code(), Some(0));
    let yaml = job_yaml(&job_dir(dep, "t2"));
    assert!(yaml.contains("stage: approved"), "{yaml}");
}

#[test]
fn an_answer_given_during_the_up_to_date_step_waits_for_the_next() {
    let d = build();
    let p = d.path();
    new_in(
        p,
        &["t1", "--harness", "claude", "--model", "m", "design X"],
    );
    let dir = job_dir(p, "t1");
    let question = |n: u32, mark: &str, extra: &str| {
        format!(
            "- id: Q-{n}\n  question: q\n  level: free\n  depends: x\n  step: author\n  mark: {mark}\n  unix: 1\n{extra}"
        )
    };
    let follow_up = "  decision: si\n  continue_pending_unix: 1\n";
    write_decisions_yaml(
        &dir,
        &format!(
            "{}{}",
            question(1, "answered", follow_up),
            question(2, "open", "")
        ),
    );
    // The person answers Q-2 with the CLI while the catch-up step runs.
    let during = format!(
        "env -C '{}' '{}' decide t1 Q-2 --answer yes",
        p.display(),
        env!("CARGO_BIN_EXE_orquesta")
    );
    ok(&orquesta_vars(
        p,
        &["catch-up", "t1"],
        &[("FAKE_DURING_CATCH_UP", during.as_str())],
    ));
    let y = decisions_yaml(&dir);
    let dos = &y[y.find("id: Q-2").unwrap()..];
    assert!(dos.contains("continue_pending_unix"), "{y}");
}

#[test]
fn without_news_up_to_date_fails() {
    let d = build();
    let p = d.path();
    new_in(
        p,
        &["t1", "--harness", "claude", "--model", "m", "design X"],
    );
    let o = orquesta(p, &["catch-up", "t1"], false);
    assert_ne!(o.status.code(), Some(0));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("nothing was delivered"), "{e}");
}

#[test]
fn link_hooks_an_existing_job_without_false_news() {
    // A kit created before the link was made. Hooking it up later has to take what the origin
    // already has approved; otherwise the first pending item would bring everything in as "new".
    let (a, b) = (build(), build());
    let (origin, dep) = (a.path(), b.path());
    repo(origin, ".orquesta/\n");
    repo(dep, ".orquesta/\n");
    new_in(
        origin,
        &["t1", "--harness", "claude", "--model", "m", "PRODUCE docs"],
    );
    ok(&orquesta(origin, &["approve", "t1"], false));
    set_approval(origin, 1_000_000);
    new_in(
        dep,
        &["t2", "--harness", "claude", "--model", "m", "keep going"],
    );
    ok(&orquesta(dep, &["approve", "t2"], false));
    let part = format!("t1@{}", origin.display());
    ok(&orquesta(dep, &["link", "t2", "--part-of", &part], false));
    let yaml = job_yaml(&job_dir(dep, "t2"));
    assert!(yaml.contains("job: t1"), "{yaml}");
    assert_eq!(pending_up_to_date(dep), 0);
    // Repeating it does not duplicate the origin.
    ok(&orquesta(dep, &["link", "t2", "--part-of", &part], false));
    let yaml = job_yaml(&job_dir(dep, "t2"));
    assert_eq!(yaml.matches("job: t1").count(), 1, "{yaml}");
    // A change approved later does arrive.
    let t1 = job_dir(origin, "t1");
    let t = job_yaml(&t1);
    write_job_yaml(&t1, &t.replace("stage: approved", "stage: run"));
    fs::write(origin.join("docs/x.md"), "# Design\ntwo\n").unwrap();
    ok(&orquesta(origin, &["approve", "t1"], false));
    assert_eq!(pending_up_to_date(dep), 1);
}

#[test]
fn link_rejects_a_cycle() {
    let d = build();
    let p = d.path();
    new_in(
        p,
        &["t1", "--harness", "claude", "--model", "m", "design X"],
    );
    new_in(
        p,
        &[
            "t2",
            "--harness",
            "claude",
            "--model",
            "m",
            "--part-of",
            "t1",
            "keep going",
        ],
    );
    let o = orquesta(p, &["link", "t1", "--part-of", "t2"], false);
    assert_ne!(o.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&o.stderr).contains("cycle"));
}
