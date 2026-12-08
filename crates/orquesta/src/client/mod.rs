//! The CLI as a client of the state owner (steps 12b-3 to 12b-6, `tareas/r11-12b-plan.md`).
//!
//! A command that is an API action (or a write to the store) is sent to the owner over its socket,
//! and it follows the operation until it ends: the live server, one that starts in the background,
//! or, with `--local`, one in this same process for as long as the command runs. This is the only
//! implementation: the text and the exit code come from what the operation left behind (`report`).
//! Ctrl+C only detaches: the operation keeps running in the owner.
//!
//! The project travels by its stable id and the texts already read: never a path for the server to
//! interpret from its own folder.

mod report;

use crate::cli::{Command, PrepareAction};
use crate::commands::{decisions, list, parallel};
use crate::error::{Error, Output, R};
use crate::say::{Done, Label, Line, Notice};
use orquesta_core::Locale;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::decisions::Output as Answer;
pub use report::Report;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The socket of this installation's server, if one is alive.
pub fn live_socket() -> Option<PathBuf> {
    let i = orquesta_owner::owner::instance()?;
    std::os::unix::net::UnixStream::connect(&i.socket)
        .discard(Discard::SafeSide)
        .map(|_| i.socket)
}

/// Runs the command with the state owner, if it is an action or a store write: the live server; if
/// there is none, with `local`, an owner in this process for as long as the command runs; otherwise,
/// one started in the background. `None` if the owner does not handle the command.
pub fn dispatch(
    c: &Command,
    root: &Path,
    project: &str,
    local: bool,
    confirm_shared_tree: bool,
    language: Locale,
) -> R<Option<Output>> {
    if let Command::NewJob(_) = c {
        // What is still missing to declare in the project is read here: it belongs to the person's folder.
        if let Some(notice) = orquesta_engine::workspace::outside_project_notice(root) {
            eprintln!("{notice}");
        }
        for notice in orquesta_engine::baselines::notices(root) {
            let text = orquesta_core::Message::message(&notice, language);
            eprintln!("{}", Notice::Baseline { text: &text }.text(language));
        }
    }
    let found = action(c, project, language)?.map(|(mut a, report)| {
        if confirm_shared_tree {
            a["confirm_shared_tree"] = json!(true);
        }
        (a, report)
    });
    let outgoing = match (worktree(c), found) {
        (Some(w), then) => Dispatch::Worktree(w, then),
        (None, Some((action, report))) => Dispatch::Action(action, report),
        (None, None) => match direct(c, root, project, language)? {
            Some(Direct::Writes(e)) => Dispatch::Writes(e),
            Some(Direct::Done(s)) => return Ok(Some(s)),
            None => return Ok(None),
        },
    };
    let dispatch_to = |socket: &Path| match &outgoing {
        Dispatch::Action(a, i) => send(socket, root, a, i, language),
        Dispatch::Writes(e) => write(socket, e, language),
        Dispatch::Worktree(w, then) => {
            let (id, wt) = create_worktree(socket, project, w, language)?;
            match then {
                // The job goes to the new worktree's project, by its stable id.
                Some((a, i)) => {
                    let mut a = a.clone();
                    a["project"] = json!(id);
                    send(socket, &wt, &a, i, language)
                }
                None => Ok(Output::ok()),
            }
        }
    };
    if let Some(s) = live_socket() {
        // Another local owner (a command running in parallel) is not "a server": it is not announced.
        let is_server = orquesta_owner::owner::instance()
            .is_some_and(|i| i.url != orquesta_owner::owner::LOCAL_URL);
        if local && is_server {
            eprintln!("{}", Notice::ServerRunning.text(language));
        }
        return dispatch_to(&s).map(Some);
    }
    if local {
        // Why the CLI depends on the HTTP crate: with `ORQUESTA_LOCAL` (and no live server) the command
        // runs against an owner started in this process, the same one the server uses, so a command
        // never has a second code path that skips the owner's rules.
        let owner = orquesta_http::ui_workspace::Local::open()?;
        if !owner.recovered().is_empty() {
            let list = owner.recovered().join(", ");
            eprintln!("{}", Notice::Recovered { list: &list }.text(language));
        }
        let r = dispatch_to(owner.socket());
        owner.close();
        return r.map(Some);
    }
    dispatch_to(&start_in_background(language)?).map(Some)
}

enum Dispatch {
    Action(Value, Report),
    Writes(Writes),
    /// A worktree to create first (`worktree add`, `new --worktree`), then the action, if any, in it.
    Worktree(Value, Option<(Value, Report)>),
}

/// The body of `POST /api/projects/<id>/worktrees` the command asks for, if any.
fn worktree(c: &Command) -> Option<Value> {
    let (branch, base) = match c {
        Command::NewJob(a) => (a.worktree.as_ref()?, &a.base),
        Command::Worktree {
            action: crate::cli::WorktreeAction::Add { branch, base },
        } => (branch, base),
        _ => return None,
    };
    let mut v = json!({ "branch": branch });
    if let Some(b) = base {
        v["base"] = json!(b);
    }
    Some(v)
}

/// Creates the worktree on the server and says where it is. Returns its project's id and folder.
fn create_worktree(
    socket: &Path,
    project: &str,
    body: &Value,
    language: Locale,
) -> R<(String, PathBuf)> {
    let path = format!("/api/projects/{project}/worktrees");
    let (state, text) = send_request(socket, "POST", &path, &body.to_string(), language)?;
    let v: Value = serde_json::from_str(&text)
        .discard(Discard::View)
        .unwrap_or_default();
    let (Some(id), Some(root)) = (v["id"].as_str(), v["root"].as_str()) else {
        // A 2xx without the worktree is the server's fault, whatever `kind` the body carries.
        return Err(match server_error(&text) {
            Error::Server { message, .. } if (200..300).contains(&state) => Error::Server {
                message,
                kind: orquesta_core::Kind::Internal,
            },
            e => e,
        });
    };
    println!("{}", Done::WorktreeCreated { root, id }.text(language));
    if v["workspaces"] == 0 {
        eprintln!("{}", Notice::WorktreeInNoWorkspace.text(language));
    }
    Ok((id.to_string(), PathBuf::from(root)))
}

/// How long the CLI waits for a newly launched server to open its socket.
const STARTUP_WAIT: Duration = Duration::from_secs(10);

/// Starts `orquesta server` detached from the terminal (its own process group, its output to
/// `logs/server.log` in the home) and waits for its socket. It says so once.
pub fn start_in_background(language: Locale) -> R<PathBuf> {
    use std::os::unix::process::CommandExt;
    let home = orquesta_core::state::base().ok_or(Error::NoHome)?;
    let logs = home.join("logs");
    orquesta_core::io(std::fs::create_dir_all(&logs), &logs)?;
    let log_path = logs.join("server.log");
    let log = orquesta_core::file::attach_output(&log_path)?;
    let err = orquesta_core::io(log.try_clone(), &log_path)?;
    let this_exe = orquesta_core::io(std::env::current_exe(), &home)?;
    let child = orquesta_core::io(
        std::process::Command::new(this_exe)
            .arg("server")
            .stdin(std::process::Stdio::null())
            .stdout(log)
            .stderr(err)
            .process_group(0)
            .spawn(),
        &home,
    )?;
    let start = std::time::Instant::now();
    while start.elapsed() < STARTUP_WAIT {
        if let Some(s) = live_socket() {
            let log = log_path.display().to_string();
            let started = Notice::ServerStarted {
                pid: child.id(),
                log: &log,
            };
            eprintln!("{}", started.text(language));
            return Ok(s);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Error::ServerNotStarting { log: log_path })
}

/// The API action that matches the command, if there is one. `project` is the stable id.
pub fn action(c: &Command, project: &str, language: Locale) -> R<Option<(Value, Report)>> {
    let found = match of_job(c, language)? {
        Some(a) => Some(a),
        None => from_decision_or_preparation(c)?,
    };
    let Some((mut v, report)) = found else {
        return Ok(None);
    };
    v["project"] = json!(project);
    // Absent fields stay absent, not `null`: the API rejects the ones it does not know, and its
    // optional form is "not present".
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, x| !x.is_null());
    }
    Ok(Some((v, report)))
}

fn steps(job: &str, label: Label<'static>, usage_error: bool) -> Report {
    Report::Steps {
        job: job.to_string(),
        label,
        usage_error,
    }
}

fn task(t: &str) -> R<String> {
    crate::commands::read_task(t)
}

/// The commands of a job's cycle.
fn of_job(c: &Command, language: Locale) -> R<Option<(Value, Report)>> {
    Ok(Some(match c {
        Command::NewJob(a) => new(a)?,
        Command::Review(a) => (
            json!({"action": "review", "job": a.job, "harness": a.harness,
                "model": a.model, "focus": a.focus.as_deref().map(task).transpose()?,
                "seen": a.seen.seen, "max_cost": a.cost.max_cost}),
            Report::Review { job: a.job.clone() },
        ),
        Command::Fix(a) => (
            json!({"action": "fix", "job": a.job, "message": a.message,
                "decision": a.decision, "seen": a.seen.seen, "max_cost": a.cost.max_cost,
                "harness": a.agent.harness, "model": a.agent.model}),
            steps(&a.job, Label::Fix, false),
        ),
        Command::FollowUp(a) => (
            json!({"action": "continue", "job": a.job, "message": a.message,
                "seen": a.seen.seen, "max_cost": a.cost.max_cost,
                "harness": a.agent.harness, "model": a.agent.model}),
            steps(&a.job, Label::Role("follow-up"), false),
        ),
        Command::CatchUp(a) => (
            json!({"action": "catch-up", "job": a.job, "seen": a.seen.seen,
                "max_cost": a.cost.max_cost, "harness": a.agent.harness, "model": a.agent.model}),
            steps(&a.job, Label::Role("catch-up"), false),
        ),
        Command::AddStep(a) => (
            json!({"action": "add-step", "job": a.job, "task": task(&a.request)?,
                "harness": a.harness, "model": a.model, "max_cost": a.cost.max_cost}),
            Report::AddStep { job: a.job.clone() },
        ),
        Command::Module(a) => (
            json!({"action": "module", "job": a.job, "module": a.label}),
            Report::Line(
                match &a.label {
                    Some(module) => Done::ModuleSet {
                        job: &a.job,
                        module,
                    },
                    None => Done::ModuleCleared { job: &a.job },
                }
                .text(language),
            ),
        ),
        Command::Scope(a) => (
            json!({"action": "scope", "job": a.job, "inside": a.inside,
                "outside": a.outside, "context": a.context}),
            Report::Line(Done::ScopeSet { job: &a.job }.text(language)),
        ),
        Command::AdoptScope(a) => adopt_scope(a, language),
        Command::ScopeAck(a) => scope_ack(a, language),
        Command::AcceptBase(a) => accept_base(a, language),
        Command::Rounds(a) => rounds(a, language),
        Command::Link(a) => link(a, language)?,
        Command::Approve(a) => (
            json!({"action": "approve", "job": a.job, "seen": a.seen.seen,
                "confirm_models": a.confirm_models}),
            Report::Approve { job: a.job.clone() },
        ),
        Command::Reject(a) => (
            json!({"action": "reject", "job": a.job, "reason": a.reason}),
            Report::Line(Done::RejectRecorded { job: &a.job }.text(language)),
        ),
        Command::RunJob(a) => run("run", &a.job, &a.parallel, a.cost.max_cost, a.json)?,
        Command::Resume(a) => run("resume", &a.job, &a.parallel, a.cost.max_cost, a.json)?,
        Command::CheckBaselines(a) => (
            json!({"action": "check", "job": a.job}),
            Report::CheckBaselines { job: a.job.clone() },
        ),
        _ => return Ok(of_end(c, language)),
    }))
}

/// The commands that pause a job or end its approved life: pause, close, reopen.
fn of_end(c: &Command, language: Locale) -> Option<(Value, Report)> {
    Some(match c {
        Command::Pause(a) => (
            json!({"action": "pause", "job": a.job, "reason": a.reason}),
            Report::Pause { job: a.job.clone() },
        ),
        Command::Reopen(a) => (
            json!({"action": "reopen", "job": a.job, "reason": a.reason}),
            Report::Line(Done::Reopened { job: &a.job }.text(language)),
        ),
        Command::Close(a) => (
            json!({"action": "close", "job": a.job}),
            Report::Line(Done::Closed { job: &a.job }.text(language)),
        ),
        _ => return None,
    })
}

/// Sets the scope and closes the listed questions as out of scope: one request, one line.
fn adopt_scope(a: &crate::cli::AdoptScope, language: Locale) -> (Value, Report) {
    (
        json!({"action": "adopt-scope", "job": a.job, "inside": a.inside,
            "outside": a.outside, "context": a.context, "questions": a.questions}),
        Report::Line(
            Done::ScopeAdopted {
                job: &a.job,
                questions: a.questions.len(),
            }
            .text(language),
        ),
    )
}

/// Gives a job more reviews: one request, one line.
fn rounds(a: &crate::cli::Rounds, language: Locale) -> (Value, Report) {
    (
        json!({"action": "rounds", "job": a.job, "extra": a.more, "note": a.note}),
        Report::Line(
            Done::RoundsGranted {
                job: &a.job,
                extra: a.more,
            }
            .text(language),
        ),
    )
}

/// Accepts (or takes back) a red baseline check: one request, one line.
fn accept_base(a: &crate::cli::AcceptBase, language: Locale) -> (Value, Report) {
    (
        json!({"action": "accept-base", "job": a.job, "check": a.check,
            "note": a.note, "revoke": a.revoke}),
        Report::Line(
            Done::BaseAccepted {
                job: &a.job,
                check: &a.check,
                revoked: a.revoke,
            }
            .text(language),
        ),
    )
}

/// Keeps the listed steps as they are under the current scope: one request, one line.
fn scope_ack(a: &crate::cli::ScopeAck, language: Locale) -> (Value, Report) {
    (
        json!({"action": "scope-ack", "job": a.job, "steps": a.steps}),
        Report::Line(
            Done::ScopeAcked {
                job: &a.job,
                steps: a.steps.len(),
            }
            .text(language),
        ),
    )
}

fn link(a: &crate::cli::Link, language: Locale) -> R<(Value, Report)> {
    let values = list(Some(a.part_of.clone())).unwrap_or_default();
    let origins = values.iter().map(|o| origin(o)).collect::<R<Vec<_>>>()?;
    let parts = values.join(", ");
    let done = if a.keep_base {
        Done::BaseKept {
            job: &a.job,
            parts: &parts,
        }
    } else {
        Done::Linked {
            job: &a.job,
            parts: &parts,
        }
    };
    Ok((
        json!({"action": "link", "job": a.job, "part_of": origins, "keep_base": a.keep_base}),
        Report::Line(done.text(language)),
    ))
}

fn new(a: &crate::cli::NewJob) -> R<(Value, Report)> {
    let text = a.plan.as_ref().or(a.task.as_ref());
    let origins = list(a.part_of.clone())
        .unwrap_or_default()
        .iter()
        .map(|o| origin(o))
        .collect::<R<Vec<_>>>()?;
    Ok((
        json!({"action": "new", "id": a.job,
                "task": text.map(|t| task(t)).transpose()?,
                "plan": a.plan.is_some(), "intent": a.intent, "options": a.options,
                "module": a.module.as_ref().or(a.worktree.as_ref()),
                "harness": a.harness,
                "model": a.model, "writes": list(a.writes.clone()).unwrap_or_default(),
                "context": list(a.context.clone()).unwrap_or_default(),
                "scope_inside": a.scope_in, "scope_outside": a.scope_out,
                "scope_context": a.scope_context,
                "part_of": origins, "max_cost": a.cost.max_cost,
                "require_verification": a.require_verification}),
        Report::NewJob {
            job: a.job.clone(),
            intent: a.intent.is_some(),
        },
    ))
}

/// Deciding, researching and preparing the project.
fn from_decision_or_preparation(c: &Command) -> R<Option<(Value, Report)>> {
    Ok(Some(match c {
        Command::Decide(a) => {
            let level = crate::commands::level(a.level.clone())?;
            let (output, text) = match decisions::decide_output(a, level)? {
                Answer::Answer(t) => ("answer", Some(t)),
                Answer::Assumption(t) => ("assumption", Some(t)),
                Answer::Delegate => ("delegate", None),
                Answer::Research => ("research", None),
                Answer::OutOfScope => ("out_of_scope", None),
                Answer::Block { .. } => ("block", None),
            };
            (
                json!({"action": "decide", "job": a.job, "question": a.question,
                    "output": output, "text": text, "level": a.level}),
                Report::Decide {
                    job: a.job.clone(),
                    question: a.question.clone(),
                },
            )
        }
        Command::ResearchQuestion(a) => (
            json!({"action": "research", "job": a.job, "question": a.question,
                "harness": a.harness, "model": a.model, "max_cost": a.cost.max_cost}),
            steps(&a.job, Label::Research, true),
        ),
        Command::Prepare {
            action: PrepareAction::Propose { harness, model },
        } => (
            json!({"action": "prepare-propose", "harness": harness, "model": model}),
            Report::PreparePropose,
        ),
        Command::Prepare {
            action: PrepareAction::Test,
        } => (json!({"action": "prepare-test"}), Report::PrepareTest),
        _ => return Ok(None),
    }))
}

fn run(
    action: &str,
    job: &str,
    parallel_: &Option<String>,
    max_cost: Option<f64>,
    json_: bool,
) -> R<(Value, Report)> {
    Ok((
        json!({"action": action, "job": job,
            "parallel": parallel(parallel_.clone())?, "max_cost": max_cost}),
        Report::RunJob {
            job: job.to_string(),
            json: json_,
        },
    ))
}

/// `trabajo@ruta` (or just `job`, from the same project) to the API origin: the folder is resolved
/// here, to the project's stable id, and the server never interprets it.
fn origin(text: &str) -> R<Value> {
    let (job, path) = text.split_once('@').unwrap_or((text, "."));
    let project = orquesta_env::project::ensure(Path::new(path))?;
    Ok(json!({"project": project, "job": job}))
}

/// The error the server answered with: its `error` text and `kind`. A body that is not that JSON is
/// the message itself, as an internal error.
fn server_error(body: &str) -> Error {
    let v: Value = serde_json::from_str(body)
        .discard(Discard::View)
        .unwrap_or_default();
    Error::Server {
        message: v["error"].as_str().unwrap_or(body).to_string(),
        kind: v["kind"]
            .as_str()
            .and_then(orquesta_core::Kind::from_name)
            .unwrap_or(orquesta_core::Kind::Internal),
    }
}

/// Sends the action and follows its operation until it ends.
pub fn send(
    socket: &Path,
    root: &Path,
    action: &Value,
    report: &Report,
    language: Locale,
) -> R<Output> {
    let (state, body) = send_request(
        socket,
        "POST",
        "/api/actions",
        &action.to_string(),
        language,
    )?;
    if !(200..300).contains(&state) {
        return Err(server_error(&body));
    }
    let v: Value = serde_json::from_str(&body)?;
    let Some(id) = v["operation"].as_str() else {
        return Err(Error::Server {
            message: body,
            kind: orquesta_core::Kind::Internal,
        });
    };
    eprintln!("{}", Notice::OnServer { id }.text(language));
    let o = follow_up(socket, id, language)?;
    report::finish(root, &o, report, language)
}

fn send_request(
    socket: &Path,
    method: &str,
    path: &str,
    body: &str,
    language: Locale,
) -> R<(u16, String)> {
    orquesta_http::client::send_request(socket, method, path, body, language).map_err(|source| {
        Error::NoServer {
            socket: socket.to_path_buf(),
            source,
        }
    })
}

/// A tool that ran this long says how long it took when it ends; shorter ones would only add lines.
const LONG_TOOL: Duration = Duration::from_secs(5);

/// The line that closes a long tool, in no language: a check mark and the seconds.
fn tool_took(elapsed: Duration) -> Option<String> {
    (elapsed >= LONG_TOOL).then(|| format!("  ✓ {}s", elapsed.as_secs()))
}

/// Polls the operation until it stops running. Prints each new progress update, and how long a long
/// tool took once it ends.
fn follow_up(socket: &Path, id: &str, language: Locale) -> R<Value> {
    let path = format!("/api/operations/{id}");
    let mut last = String::new();
    let mut since = std::time::Instant::now();
    let close = |since: std::time::Instant| {
        if let Some(line) = tool_took(since.elapsed()) {
            eprintln!("{line}");
        }
    };
    loop {
        let (state, body) = send_request(socket, "GET", &path, "", language)?;
        if state != 200 {
            return Err(server_error(&body));
        }
        let o: Value = serde_json::from_str(&body)?;
        if o["state"] != "running" {
            if !last.is_empty() {
                close(since);
            }
            return Ok(o);
        }
        // One line per thing the agent does: the text carries the seconds, which change all the time.
        if let Some(p) = o["progress"].as_str()
            && let key = o["progress_key"].as_str().unwrap_or(p)
            && key != last
        {
            if !last.is_empty() {
                close(since);
            }
            eprintln!("  {p}");
            last = key.to_string();
            since = std::time::Instant::now();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// A direct store write that is not an action (it launches no agents): a synchronous API path.
pub struct Writes {
    path: String,
    body: Value,
    ok: String,
}

/// What the command does with a live server when it is not an action: a write, or nothing to send
/// (it already finished in the CLI, like an `edit` with no changes).
pub enum Direct {
    Writes(Writes),
    Done(Output),
}

/// `propose`, `edit` and `preparar aceptar --yes` write the store, so with a live server the owner
/// does them. Reading the plan for the editor is the client's job.
pub fn direct(c: &Command, root: &Path, project: &str, language: Locale) -> R<Option<Direct>> {
    let base = format!("/api/projects/{project}");
    Ok(Some(match c {
        Command::Propose(a) => {
            let path = a.file.strip_prefix('@').unwrap_or(&a.file);
            let text = crate::commands::read(path, crate::error::Readable::Combination)?;
            Direct::Writes(Writes {
                path: format!("{base}/plans"),
                body: json!({"id": a.job, "combination": text, "module": a.module}),
                ok: Done::Proposed {
                    job: &a.job,
                    edit: &crate::commands::how_to_edit_plan(&a.job),
                }
                .text(language),
            })
        }
        Command::Chain(a) => Direct::Writes(Writes {
            path: format!("{base}/chains"),
            body: json!({"template": a.template, "task": task(&a.task)?, "name": a.name,
                "module": a.module, "after": a.after, "worktree": a.worktree,
                "harness": a.harness, "model": a.model}),
            ok: Line::JourneyCreated {
                template: &a.template,
            }
            .text(language),
        }),
        Command::Edit(a) => {
            let Some(text) = crate::commands::plan::edited_text(root, a)? else {
                println!("{}", Done::PlanUnchanged { job: &a.job }.text(language));
                return Ok(Some(Direct::Done(Output::ok())));
            };
            Direct::Writes(Writes {
                path: format!("{base}/jobs/{}/plan", a.job),
                body: json!({"combination": text}),
                ok: Done::PlanEdited { job: &a.job }.text(language),
            })
        }
        Command::Prepare {
            action: PrepareAction::Accept { yes: true },
        } => Direct::Writes(Writes {
            path: format!("{base}/preparation/accept"),
            body: json!({}),
            ok: Done::PreparationAccepted.text(language),
        }),
        _ => return Ok(None),
    }))
}

pub fn write(socket: &Path, e: &Writes, language: Locale) -> R<Output> {
    let (state, body) = send_request(socket, "POST", &e.path, &e.body.to_string(), language)?;
    if !(200..300).contains(&state) {
        return Err(server_error(&body));
    }
    println!("{}", e.ok);
    report::journey_made(&body, language);
    Ok(Output::ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_long_tool_says_how_long_it_took() {
        use super::{Duration, tool_took};
        assert_eq!(tool_took(Duration::from_secs(2)), None);
        assert_eq!(
            tool_took(Duration::from_secs(17)).as_deref(),
            Some("  ✓ 17s")
        );
    }

    use clap::Parser;

    /// The server must understand what the CLI sends over the socket: a label that does not match
    /// the one in `Action` is an unknown action when live, and without a server it goes unnoticed.
    #[test]
    fn each_cycle_action_is_an_api_action() {
        for args in [
            &["review", "t"][..],
            &["fix", "t"],
            &["approve", "t"],
            &["reject", "t", "no"],
            &["run", "t"],
            &["resume", "t"],
            &["check", "t"],
            &["pause", "t", "--reason", "x"],
            &["close", "t"],
            &["module", "t", "m"],
            &[
                "scope", "t", "--in", "src", "--in", "lib", "--out", "vendor",
            ],
            &[
                "adopt-scope",
                "t",
                "--in",
                "src",
                "--out",
                "vendor",
                "--question",
                "Q-3",
            ],
            &["scope-ack", "t", "--step", "author", "--step", "review"],
            &["decide", "t", "Q-3", "--out-of-scope"],
            &["new", "t", "do it"],
            &["continue", "t", "go on"],
            &["catch-up", "t"],
            &["add-step", "t", "one more"],
            &["rounds", "t", "--more", "2"],
            &["accept-base", "t", "--check", "tests"],
            &["link", "t", "--part-of", "u"],
            &["research", "t", "Q-3"],
            &["reopen", "t"],
            &["prepare", "propose"],
            &["prepare", "test"],
        ] {
            let cli = crate::cli::Cli::try_parse_from(
                std::iter::once("orquesta").chain(args.iter().copied()),
            )
            .unwrap_or_else(|e| panic!("{args:?}: {e}"));
            let (v, _) = super::action(&cli.command, "p", orquesta_core::Locale::En)
                .unwrap()
                .unwrap();
            serde_json::from_value::<orquesta_http::actions::Action>(v.clone())
                .unwrap_or_else(|e| panic!("{args:?} → {v}: {e}"));
        }
    }
}
