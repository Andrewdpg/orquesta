#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]
#![expect(
    dead_code,
    reason = "module shared by several test binaries; each one uses a part"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};
mod fakes;
pub use fakes::{FAKE_CLAUDE, FAKE_CURL, FAKE_DOCKER, FAKE_MARKITDOWN, FAKE_OPENCODE};

pub const TOKEN: &str = "secret-token-value";

/// The fake scripts are written once for the whole test binary. If each test wrote them, a process
/// that another test launches in parallel could inherit the file open for writing between its fork
/// and its exec, and running it would give "Text file busy" (ETXTBSY).
pub fn bin() -> &'static Path {
    static BIN: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    BIN.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        for (name, script) in [
            ("docker", FAKE_DOCKER),
            ("claude", FAKE_CLAUDE),
            ("opencode", FAKE_OPENCODE),
            ("curl", FAKE_CURL),
            ("markitdown", FAKE_MARKITDOWN),
        ] {
            fs::write(d.path().join(name), script).unwrap();
            fs::set_permissions(d.path().join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        d
    })
    .path()
}

pub fn build() -> tempfile::TempDir {
    bin();
    tempfile::tempdir().unwrap()
}

pub fn orquesta_env(d: &Path, args: &[&str], var: &str) -> Output {
    orquesta_value(d, args, var, "1")
}

pub fn orquesta_vars(d: &Path, args: &[&str], vars: &[(&str, &str)]) -> Output {
    let path = format!("{}:{}", bin().display(), std::env::var("PATH").unwrap());
    let mut c = cli();
    c.args(args)
        .current_dir(d)
        .env("PATH", path)
        .env("HOME", d)
        .env_remove("XDG_DATA_HOME")
        .env("CLAUDE_CODE_OAUTH_TOKEN", TOKEN)
        .env_remove("ORQUESTA_PARALLEL");
    for (k, v) in vars {
        c.env(k, v);
    }
    c.output().unwrap()
}

pub fn orquesta_value(d: &Path, args: &[&str], var: &str, value: &str) -> Output {
    let path = format!("{}:{}", bin().display(), std::env::var("PATH").unwrap());
    cli()
        .args(args)
        .current_dir(d)
        .env("PATH", path)
        .env("HOME", d)
        .env_remove("XDG_DATA_HOME")
        .env("CLAUDE_CODE_OAUTH_TOKEN", TOKEN)
        .env(var, value)
        .output()
        .unwrap()
}

thread_local! {
    static OWN: std::cell::OnceCell<tempfile::TempDir> = const { std::cell::OnceCell::new() };
    static HOME: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// This test's orquesta home (F8): one per test thread, deleted when it ends. The `orquesta` processes
/// the test launches use it (`ORQUESTA_HOME`), and so does what it reads in its own process
/// (`state::base`).
pub fn home() -> std::path::PathBuf {
    if let Some(c) = HOME.with(|c| c.borrow().clone()) {
        return c;
    }
    let p = OWN.with(|c| {
        c.get_or_init(|| tempfile::tempdir().unwrap())
            .path()
            .to_path_buf()
    });
    use_home(&p);
    p
}

/// Uses another thread's home on this thread: a thread that the test launches to run `orquesta` in
/// parallel has to see the same home.
pub fn use_home(home: &Path) {
    HOME.with(|c| *c.borrow_mut() = Some(home.to_path_buf()));
    orquesta_core::state::set_thread_home(Some(home.to_path_buf()));
}

/// A test thread that sees the same home (to run `orquesta` in parallel).
pub fn thread<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    let c = home();
    std::thread::spawn(move || {
        use_home(&c);
        f()
    })
}

/// The binary, with this test's home. The language is fixed to English here (`LANG`, the one the
/// product reads when no `--lang` or config says otherwise), so the tests do not depend on the `LANG`
/// of whoever runs them; the ones about the Spanish catalog pass `--lang es`.
pub fn cli() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_orquesta"));
    c.env("ORQUESTA_HOME", home()).env("LANG", "en_US.UTF-8");
    c
}

pub fn orquesta_with(d: &Path, args: &[&str], rejection: bool, token: bool) -> Output {
    let path = format!("{}:{}", bin().display(), std::env::var("PATH").unwrap());
    let mut c = cli();
    // Temporary HOME: the test cannot read the user's real auth.json.
    c.args(args)
        .current_dir(d)
        .env("PATH", path)
        .env("HOME", d)
        .env_remove("XDG_DATA_HOME");
    c.env_remove("FAKE_REJECTION")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
        .env_remove("ORQUESTA_PARALLEL");
    if rejection {
        c.env("FAKE_REJECTION", "1");
    }
    if token {
        c.env("CLAUDE_CODE_OAUTH_TOKEN", TOKEN);
    }
    c.output().unwrap()
}

pub fn orquesta(d: &Path, args: &[&str], rejection: bool) -> Output {
    orquesta_with(d, args, rejection, true)
}

/// Accepts the project's preparation as the person would: `Dockerfile` and `services.yaml` are not
/// used until accepted (review 11, C1.13).
pub fn accept_preparation(p: &Path) {
    ok(&orquesta(p, &["prepare", "accept", "--yes"], false));
}

pub fn ok(o: &Output) {
    assert_eq!(
        o.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

// Two steps: the author with a new session and a second round that resumes it.
pub const COMBINATION: &str = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [.orquesta-author/]
  - name: second
    harness: claude
    model: m
    session: author
    task: FOLLOW two
    writes: [.orquesta-segundo/]
";

pub fn propose(p: &Path, id: &str, combination: &str) {
    fs::write(p.join("comb.yaml"), combination).unwrap();
    ok(&orquesta(p, &["propose", id, "@comb.yaml"], false));
}

pub fn state(p: &Path) -> String {
    String::from_utf8_lossy(&orquesta(p, &["status"], false).stdout).to_string()
}

pub fn changes_json(p: &Path, id: &str) -> serde_json::Value {
    let o = orquesta(p, &["changes", id, "--json"], false);
    ok(&o);
    serde_json::from_slice(&o.stdout).unwrap()
}

pub fn repo_of<'a>(state: &'a serde_json::Value, repo: &str) -> &'a serde_json::Value {
    state
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["repo"] == repo)
        .unwrap_or_else(|| panic!("missing repo {repo}: {state}"))
}

pub fn file<'a>(repo: &'a serde_json::Value, path: &str) -> &'a serde_json::Value {
    repo["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["file"] == path)
        .unwrap_or_else(|| panic!("missing file {path}: {repo}"))
}

pub fn manifest(run: &str) -> String {
    format!("paths: [tests]\nbuild: \"true\"\nrun: \"{run}\"\n")
}

/// A git repo with two files, so that orquesta knows what the measured step changed.
pub fn repo(p: &Path, ignored: &str) {
    fs::create_dir_all(p.join("tests")).unwrap();
    fs::write(p.join("a.txt"), "a").unwrap();
    fs::write(p.join("b.txt"), "b").unwrap();
    fs::write(
        p.join(".gitignore"),
        format!("*.log\nbin/\ncomb.yaml\n{ignored}"),
    )
    .unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(p)
            .status()
            .unwrap()
            .success()
    );
}

// Author, reviewer that writes into `.orquesta-rev/`, and fix that answers per finding.
pub const WITH_REVIEW: &str = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: IMPLEMENT one
    writes: [docs/]
  - name: reviewer
    harness: claude
    model: m
    session: new
    task: REVIEW and write it to `.orquesta-rev/review.md`
    writes: [.orquesta-rev/]
    shape: review
  - name: fix
    harness: claude
    model: m
    session: author
    task: Your review is in `.orquesta-rev/review.md`
    shape: answer
    writes: [.orquesta-fix/]
";

// An author that produces `docs/x.md`, the review, a person's approval, and a step that follows.
pub const WITH_APPROVAL: &str = "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: PRODUCE the design
    writes: [docs/]
    produces: [docs/x.md]
  - name: audit
    harness: claude
    model: m
    session: new
    task: REVIEW and write it to `.orquesta-rev/review.md`
    writes: [.orquesta-rev/]
    shape: review
  - name: approval
    approves: author
  - name: second
    harness: claude
    model: m
    session: author
    task: FOLLOW two
    writes: [.orquesta-segundo/]
";

pub fn failure(o: &Output, code: i32) -> String {
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    assert_eq!(
        o.status.code(),
        Some(code),
        "stdout: {}\nstderr: {err}",
        String::from_utf8_lossy(&o.stdout)
    );
    err
}

pub fn unix_ago(seconds: u64) -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - seconds
}

/// Leaves `en-curso` with content. Without the flock it returns, it is the trace of a dead process.
pub fn write_lock(p: &Path, id: &str, pid: u32, origin: &str, step: &str, from: u64) -> fs::File {
    let dir = job_dir(p, id);
    fs::create_dir_all(&dir).unwrap();
    let lock =
        format!("{{\"pid\":{pid},\"origin\":\"{origin}\",\"step\":\"{step}\",\"from\":{from}}}");
    fs::write(dir.join("in-progress"), lock).unwrap();
    fs::File::open(dir.join("in-progress")).unwrap()
}

pub fn state_of(p: &Path) -> std::path::PathBuf {
    // This test's home, the same one the `orquesta` processes it launches receive: what is built by
    // hand and what the binary does match.
    home();
    orquesta_core::state::from_project(p).expect("the test's home")
}

/// The jobs folder of project `p` (formerly `.orquesta/jobs`).
pub fn jobs_dir(p: &Path) -> std::path::PathBuf {
    state_of(p).join("jobs")
}

/// The folder of job `id` of project `p` (formerly `.orquesta/jobs/<id>`).
pub fn job_dir(p: &Path, id: &str) -> std::path::PathBuf {
    jobs_dir(p).join(id)
}

pub fn write_baselines(p: &Path, text: &str) {
    fs::create_dir_all(p.join(".orquesta")).unwrap();
    fs::write(p.join(".orquesta/baselines.yaml"), text).unwrap();
}

/// A `partial` question from the reviewer retains nothing: the job ends with it still open.
pub const REVIEWER: &str = "You are an independent reviewer";

pub fn decisions_of(p: &Path, id: &str) -> String {
    decisions_yaml(&job_dir(p, id))
}

// ---- A job's state document (`state.json`, review 11 step 5) ----
//
// The tests compare the job and the decisions with the usual YAML (`etapa: espera`, …): these
// helpers read and write those parts of the document with the domain types, in the same format.

/// The state document of the job whose folder is `dir`, or `None` if it does not exist.
pub fn state_json(dir: &Path) -> Option<serde_json::Value> {
    let t = fs::read_to_string(dir.join("state.json")).ok()?;
    Some(serde_json::from_str(&t).expect("state.json legible"))
}

fn save_state(dir: &Path, mut e: serde_json::Value) {
    let v = e
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    e["schema"] = orquesta_store::SCHEMA.into();
    e["version"] = (v + 1).into();
    fs::create_dir_all(dir).unwrap();
    let mut text = serde_json::to_string_pretty(&e).unwrap();
    text.push('\n');
    fs::write(dir.join("state.json"), text).unwrap();
}

/// Whether the job exists (its document has `job`).
pub fn job_exists(dir: &Path) -> bool {
    state_json(dir).is_some_and(|e| e.get("job").is_some())
}

/// The job, in the YAML of the old `job.yaml` (the cap in USD, not in micro-USD).
pub fn job_yaml(dir: &Path) -> String {
    let e = state_json(dir).unwrap_or_else(|| panic!("no state.json in {}", dir.display()));
    let mut t = e["job"].clone();
    assert!(t.is_object(), "no job in state.json: {e}");
    if let Some(m) = t
        .as_object_mut()
        .and_then(|m| m.remove("max_cost_micro_usd"))
    {
        t["max_cost"] = (m.as_u64().unwrap() as f64 / 1_000_000.0).into();
    }
    // The cursor is no longer saved: it is derived from the progress. It is shown as in the old
    // `job.yaml`, which omitted it at 0.
    let c = cursor(&e);
    if c > 0 {
        t["cursor"] = c.into();
    }
    serde_saphyr::to_string(&t).unwrap()
}

/// The step the approved plan is at: the gate that waits, the first one not done, or the plan's
/// length.
fn cursor(e: &serde_json::Value) -> usize {
    let Some(approved) = e["plans"]["approved"].as_str() else {
        return 0;
    };
    let plan: serde_json::Value = serde_saphyr::from_str(approved).unwrap_or_default();
    let steps: Vec<&str> = plan["steps"]
        .as_array()
        .map(|p| p.iter().filter_map(|x| x["name"].as_str()).collect())
        .unwrap_or_default();
    let progress = &e["progress"];
    progress["wait"]
        .as_str()
        .and_then(|g| steps.iter().position(|p| *p == g))
        .or_else(|| {
            steps
                .iter()
                .position(|p| progress["nodes"][*p]["state"] != "done")
        })
        .unwrap_or(steps.len())
}

/// Replaces the job in the document with the one in `text` (`job.yaml` YAML, cap in USD).
pub fn write_job_yaml(dir: &Path, text: &str) {
    let mut t: serde_json::Value = serde_saphyr::from_str(text).unwrap();
    // The cursor is derived from the progress: `job_yaml` shows it, but it is not saved.
    if let Some(m) = t.as_object_mut() {
        m.remove("cursor");
    }
    if let Some(usd) = t.as_object_mut().and_then(|m| m.remove("max_cost")) {
        t["max_cost_micro_usd"] = ((usd.as_f64().unwrap() * 1_000_000.0).round() as u64).into();
    }
    let mut e = state_json(dir).unwrap_or_else(|| serde_json::json!({}));
    e["job"] = t;
    save_state(dir, e);
}

/// The decisions, in the YAML of the old `decisions.yaml`; empty if there are none.
pub fn decisions_yaml(dir: &Path) -> String {
    let Some(d) = state_json(dir).and_then(|e| e.get("decisions").cloned()) else {
        return String::new();
    };
    let d: Vec<orquesta_domain::decisions::Decision> = serde_json::from_value(d).unwrap();
    serde_saphyr::to_string(&d).unwrap()
}

/// Replaces the document's decisions with those in `text` (`decisions.yaml` YAML).
pub fn write_decisions_yaml(dir: &Path, text: &str) {
    let d: Vec<orquesta_domain::decisions::Decision> = serde_saphyr::from_str(text).unwrap();
    let mut e = state_json(dir).unwrap_or_else(|| serde_json::json!({}));
    e["decisions"] = serde_json::to_value(&d).unwrap();
    save_state(dir, e);
}

/// The plan's key in `state.json`, according to its old name.
fn plan_key(name: &str) -> &'static str {
    match name {
        "combination.yaml" => "draft",
        "combination.proposed.yaml" => "proposal",
        "combination.approved.yaml" => "approved",
        other => panic!("`{other}` is not a plan"),
    }
}

/// The text of a plan (`combination.yaml`, `combination.proposed.yaml` or
/// `combination.approved.yaml`) of the job whose folder is `dir`, if it exists.
pub fn plan_if_exists(dir: &Path, name: &str) -> Option<String> {
    state_json(dir)?
        .get("plans")?
        .get(plan_key(name))?
        .as_str()
        .map(str::to_string)
}

/// Like [`plan_if_exists`], but the plan has to exist.
pub fn plan_yaml(dir: &Path, name: &str) -> String {
    plan_if_exists(dir, name).unwrap_or_else(|| panic!("no `{name}` in {}", dir.display()))
}

/// Replaces a plan in the document (or creates it).
pub fn write_plan(dir: &Path, name: &str, text: &str) {
    let mut e = state_json(dir).unwrap_or_else(|| serde_json::json!({}));
    if e.get("plans").is_none() {
        e["plans"] = serde_json::json!({});
    }
    e["plans"][plan_key(name)] = text.into();
    save_state(dir, e);
}

/// Removes a plan from the document.
pub fn delete_plan(dir: &Path, name: &str) {
    let mut e = state_json(dir).expect("state.json");
    if let Some(p) = e
        .get_mut("plans")
        .and_then(serde_json::Value::as_object_mut)
    {
        p.remove(plan_key(name));
    }
    save_state(dir, e);
}

/// The growth history as before (`historial.jsonl`): one JSON entry per line.
pub fn history_jsonl(dir: &Path) -> String {
    let Some(h) = state_json(dir).and_then(|e| e["growth"]["history"].as_array().cloned()) else {
        return String::new();
    };
    h.iter().map(|x| format!("{x}\n")).collect()
}

/// The pending growth requests, in YAML like the old `pendiente.yaml`; `None` if there are none.
pub fn pending_yaml(dir: &Path) -> Option<String> {
    let p = state_json(dir)?["growth"]["pending"].as_array()?.clone();
    (!p.is_empty()).then(|| serde_saphyr::to_string(&p).unwrap())
}

/// Replaces the pending requests with those in the YAML `text` (a list).
pub fn write_pending_yaml(dir: &Path, text: &str) {
    let v: serde_json::Value = serde_saphyr::from_str(text).unwrap();
    let mut e = state_json(dir).expect("state.json");
    e["growth"]["pending"] = v;
    save_state(dir, e);
}

/// The DAG state in JSON, as the old `dag-estado.json` was read; `{}` if there is none yet.
pub fn dag_state_text(dir: &Path) -> String {
    let progress = state_json(dir)
        .and_then(|e| e.get("progress").cloned())
        .unwrap_or_else(|| serde_json::json!({}));
    serde_json::to_string_pretty(&progress).unwrap()
}

/// The document's progress with the names of the old marks (`paso-a.hecho`,
/// `instrument-a.hecho`, `hecho-a-elemento`, `foto-a.json`).
fn marks(progress: &serde_json::Value) -> Vec<String> {
    let keys = |k: &str| {
        progress[k]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(n, v)| (n.clone(), v.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let mut m = Vec::new();
    for (n, node) in keys("nodes") {
        if node["state"] == "done" {
            m.push(format!("paso-{n}.hecho"));
        }
    }
    for (n, _) in keys("instruments") {
        m.push(format!("instrument-{n}.hecho"));
    }
    for (n, _) in keys("snapshots") {
        m.push(format!("foto-{n}.json"));
    }
    for (step, elements) in keys("elements") {
        for e in elements.as_object().into_iter().flat_map(|e| e.keys()) {
            m.push(format!("hecho-{step}-{e}"));
        }
    }
    m
}

/// Whether the job has the mark `name` (`paso-a.hecho`, `hecho-…`, `foto-a.json`, …).
pub fn has_mark(dir: &Path, name: &str) -> bool {
    state_json(dir).is_some_and(|e| marks(&e["progress"]).iter().any(|m| m == name))
}

/// Removes the marks whose name meets `f` and, if `dag`, also the per-node state.
pub fn remove_progress(dir: &Path, dag: bool, f: impl Fn(&str) -> bool) {
    let mut e = state_json(dir).expect("state.json");
    let remove: Vec<String> = marks(&e["progress"]).into_iter().filter(|m| f(m)).collect();
    let p = &mut e["progress"];
    for m in remove {
        if let Some(n) = m
            .strip_prefix("paso-")
            .and_then(|n| n.strip_suffix(".hecho"))
        {
            p["nodes"].as_object_mut().map(|x| x.remove(n));
        } else if let Some(n) = m
            .strip_prefix("instrument-")
            .and_then(|n| n.strip_suffix(".hecho"))
        {
            p["instruments"].as_object_mut().map(|x| x.remove(n));
        } else if let Some(n) = m
            .strip_prefix("foto-")
            .and_then(|n| n.strip_suffix(".json"))
        {
            p["snapshots"].as_object_mut().map(|x| x.remove(n));
        } else if let Some(rest) = m.strip_prefix("hecho-")
            && let Some(elements) = p["elements"].as_object_mut()
        {
            for (step, es) in elements.iter_mut() {
                if let Some(e) = rest.strip_prefix(&format!("{step}-")) {
                    es.as_object_mut().map(|x| x.remove(e));
                }
            }
        }
    }
    // The old DAG state did not include the `paso-*.hecho` marks: a done node stays done, without
    // anything else.
    if dag && let Some(p) = p.as_object_mut() {
        for k in ["pending_baselines", "retained", "wait"] {
            p.remove(k);
        }
        if let Some(nodes) = p
            .get_mut("nodes")
            .and_then(serde_json::Value::as_object_mut)
        {
            nodes.retain(|_, n| n["state"] == "done");
            for n in nodes
                .values_mut()
                .filter_map(serde_json::Value::as_object_mut)
            {
                n.retain(|k, _| k == "state" || k == "fingerprint");
            }
        }
    }
    save_state(dir, e);
}

/// The job's halt reason (formerly a separate file); empty if there is none.
pub fn halt_reason(dir: &Path) -> String {
    halt_reason_in(dir, "en")
}

/// The same reason in the language `tag` (`en` or `es`): the halt is saved in both.
pub fn halt_reason_in(dir: &Path, tag: &str) -> String {
    state_json(dir)
        .and_then(|e| e["job"]["halt"][tag].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The job's current interruption (formerly the interrupted marker); empty if there is none.
pub fn active_interruption(dir: &Path) -> String {
    state_json(dir)
        .and_then(|e| e["interruptions"]["current"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The plan's provenance in JSON (formerly a separate file); empty if there is none.
pub fn provenance_json(dir: &Path) -> String {
    state_json(dir)
        .and_then(|e| e.get("provenance").map(ToString::to_string))
        .unwrap_or_default()
}
