pub(super) mod error;
mod guard;
mod hooks;
mod watch;
use watch::note_cut;

pub(super) use hooks::agents;
use hooks::{mount_state, subagent_settings};

use guard::ChildGuard;
use orquesta_core::JobId;
use orquesta_core::file::write_atomic;

use super::logs::{is_shape_retry, next};
use super::read::log_step;
use super::types::{Gate, Halt, QuestionCause, Stoppage};
use crate::decisions as decisions_engine;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::decisions;
use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::container::Mounts;
use orquesta_env::environment::Environment;
use orquesta_env::harness::{RunCommand, command, prepare_prompt, read_run};
use std::io::Write;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};
use watch::{Growth, measure_growth};

/// How long a step may go without its `.jsonl` growing before it is considered hung. It is an
/// inactivity cap, not a duration cap: a step that writes steadily may last longer.
const NO_ACTIVITY: Duration = Duration::from_secs(20 * 60);

/// How often the log size is checked. It is cheap: `metadata`, the file is not reread.
const MEASURE_EVERY: Duration = Duration::from_secs(1);

pub(crate) struct AgentRequest<'a> {
    pub name: &'a str,
    pub harness: Harness,
    pub model: &'a str,
    pub prompt: &'a str,
    pub resume: Option<&'a str>,
    pub mounts: &'a Mounts,
}

pub(crate) fn run(
    root: &Path,
    id: &JobId,
    request: &AgentRequest<'_>,
    environment: &Environment,
) -> Result<Run, Halt> {
    run_inner(root, id, request, environment, false)
}

fn run_inner(
    root: &Path,
    id: &JobId,
    request: &AgentRequest<'_>,
    environment: &Environment,
    questions_retry: bool,
) -> Result<Run, Halt> {
    let AgentRequest {
        name,
        harness,
        model,
        prompt,
        resume,
        mounts: m,
    } = *request;
    super::logs::require_launchable(root, id, name, m.questions.is_some())?;
    let prompt = &super::prompts::with_language(prompt);
    let paths = Project::new(root).job(id);
    let (log, err) = (paths.log(name), paths.log_err(name));
    let log_file = open_log(&paths, name, prompt, harness)?;
    let agents = agents(root, id, harness)?;
    // No stdin: Claude waits 3 s for it if it is open.
    let settings = subagent_settings(root, id, name, harness)?;
    // The slot state is mounted with separate write access; it does not touch the mounts the step asked for.
    let mut m = m.clone();
    if let Some(a) = &settings {
        m.caps = a.caps.clone();
    }
    m.step = Some(format!("{id}/{name}"));
    mount_state(&mut m, root, id, &paths);
    let space = super::space::for_step(&paths, name, &mut m)?;
    let measurement = super::measurement::for_step(&paths, name, harness, model, &mut m)?;
    let questions = m.questions.as_deref();
    let reviewer = m.reviewer;
    // The shape retry and the questions retry are the same step: there, what the agent already wrote
    // is not deleted. In a new run it is: the directory is fixed between runs.
    if !questions_retry && !is_shape_retry(name) {
        decisions_engine::clear_questions(m.questions.as_ref());
    }
    let child = command(
        harness,
        &RunCommand {
            root,
            model,
            prompt,
            resume,
            agents: agents.as_deref(),
            settings: settings.as_ref().map(|a| a.settings.as_path()),
            mounts: &m,
            origin: &environment.origin,
        },
    )?
    .stdout(Stdio::from(log_file))
    .stderr(orquesta_core::file::create_output(&err)?)
    .spawn()
    .map_err(|source| crate::job::agent::error::Error::NotLaunched {
        harness: harness.name().to_string(),
        source,
    })?;
    // From here on, any early exit (a `?`) cuts the agent: it is not left running with nobody
    // watching it.
    let mut child = ChildGuard::new(child, root, id, name);
    if let Some(mut input) = child.child.stdin.take() {
        let payload = prepare_prompt(harness, prompt);
        input.write_all(&payload).map_err(|source| {
            crate::job::agent::error::Error::RejectsPrompt {
                harness: harness.name().to_string(),
                source,
            }
        })?;
    }
    let cx = RunningAgent {
        root,
        id,
        name,
        harness,
        model,
        log: &log,
        err: &err,
        questions,
        reviewer,
        questions_retry,
        environment,
        m: &m,
    };
    let watched = super::space::integrate_if(space.as_ref(), root, watch_agent(&cx, &mut child));
    let (state, cut) = watched?;
    super::measurement::close(
        measurement.as_ref(),
        &paths,
        name,
        close_run(&cx, state, cut),
    )
}

/// Leaves the prompt next to the log and opens the log with the harness on its first line.
fn open_log(
    paths: &orquesta_core::paths::OpenJob,
    name: &str,
    prompt: &str,
    harness: Harness,
) -> Result<fs::File, Halt> {
    // The exact prompt the agent received is not in the stream-json. It is saved next to the log so
    // that the review can tell the step's task apart from what was really asked of it.
    write_atomic(&paths.prompt(name), prompt).ignore(Discard::Accessory); // ignored: diagnostic; the step's log wins
    let log = paths.log(name);
    // The harness goes on the log's first line: whoever reads it later does not have to guess it from
    // its content or from the plan, which may have changed.
    let mut log_file = orquesta_core::file::create_output(&log)?;
    orquesta_core::io(
        writeln!(log_file, "{}", orquesta_env::harness::header(harness)),
        &log,
    )?;
    Ok(log_file)
}

/// What an agent run needs after launching it: where its log lives, what governs it and with which
/// request it can be retried.
struct RunningAgent<'a> {
    root: &'a Path,
    id: &'a JobId,
    name: &'a str,
    harness: Harness,
    model: &'a str,
    log: &'a Path,
    err: &'a Path,
    questions: Option<&'a Path>,
    reviewer: bool,
    questions_retry: bool,
    environment: &'a Environment,
    m: &'a Mounts,
}

/// While the agent lives, its questions file, its progress and its limits are watched. Returns how
/// it ended, or the questions that cut it.
fn watch_agent(
    cx: &RunningAgent<'_>,
    child: &mut ChildGuard<'_>,
) -> Result<(Option<ExitStatus>, Option<Vec<decisions::Question>>), Halt> {
    let owner = cx.environment.owner();
    let RunningAgent {
        root,
        id,
        name,
        harness,
        log,
        questions,
        reviewer,
        environment,
        ..
    } = *cx;
    // A half-written YAML does not count: only once the shape validates is it decided whether there is a `short`.
    let limit = environment.idle.unwrap_or(NO_ACTIVITY);
    let tool_cap = environment
        .max_tools
        .or_else(orquesta_env::config::max_tools);
    let mut growth = Growth::on_start(log);
    let mut last_measurement = Instant::now();
    let mut state = None;
    let mut cut = None;
    loop {
        if let Some(s) = child.child.try_wait().map_err(|source| {
            crate::job::agent::error::Error::NotExpected {
                harness: harness.name().to_string(),
                source,
            }
        })? {
            child.alive = false;
            state = Some(s);
            break;
        }
        if let Some(dir) = questions
            && let Some(ps) = decisions_engine::read_questions(dir).discard(Discard::NotTheShape)
            && !reviewer
            && ps.iter().any(|q| halts_or_unknown(root, id, q))
        {
            child.cut();
            cut = Some(ps);
            break;
        }
        if last_measurement.elapsed() >= MEASURE_EVERY {
            last_measurement = Instant::now();
            measure_growth(owner, cx, child, &mut growth, tool_cap)?;
            if growth.last_growth.elapsed() >= limit {
                child.cut();
                let minutes = limit.as_secs().div_ceil(60).max(1);
                let reason = format!("the run had no activity for {minutes} min and was stopped");
                note_cut(owner, root, id, name, &reason);
                return Err(Halt::Stopped(Stoppage::NoActivity {
                    id: id.to_string(),
                    step: log_step(name).to_string(),
                    minutes,
                }));
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok((state, cut))
}

/// With the agent already finished or cut: if it halted on questions, they are registered and it is
/// cut; if the provider failed or the step did not go well, it is reported; otherwise the run is
/// left done.
fn close_run(
    cx: &RunningAgent<'_>,
    state: Option<ExitStatus>,
    cut: Option<Vec<decisions::Question>>,
) -> Result<Run, Halt> {
    let owner = cx.environment.owner();
    let RunningAgent {
        root,
        id,
        name,
        harness,
        log,
        err,
        questions,
        reviewer,
        ..
    } = *cx;
    let log_text = orquesta_core::file::read_text(log)
        .if_exists()?
        .unwrap_or_default();
    let c = read_run(
        harness,
        &log_text,
        &orquesta_core::file::read_text(err)
            .if_exists()?
            .unwrap_or_default(),
    );
    if let Some(ps) = cut {
        let ids = decisions_engine::register(owner, root, id, log_step(name), ps.clone(), reviewer)
            .map_err(Halt::failure)?;
        return Err(halt_for_questions(owner, root, id, name, &ps, &ids));
    }
    // A fast agent may write the error and finish before the watch sees it.
    if let Some(text) = orquesta_env::harness::provider_error(harness, &log_text) {
        return Err(provider_failure(name, id, harness, text));
    }
    let state = state.ok_or_else(|| crate::job::agent::error::Error::NotFinished {
        name: name.to_string(),
        id: id.to_string(),
    })?;
    // Whatever there is gets registered even if the step fails: the question must stay visible anyway.
    let mut registered = None;
    let mut question_error = None;
    if let Some(dir) = questions {
        match decisions_engine::read_questions(dir) {
            Ok(ps) if !ps.is_empty() => {
                let ids = decisions_engine::register(
                    owner,
                    root,
                    id,
                    log_step(name),
                    ps.clone(),
                    reviewer,
                )
                .map_err(Halt::failure)?;
                registered = Some((ps, ids));
            }
            Ok(_) => {}
            Err(e) => question_error = Some(e),
        }
    }
    if !state.success() {
        return Err(step_failure(name, id, harness, state, &c, err));
    }
    // A stop requested just as the agent was finishing does not turn a complete run into an
    // interrupted one: its result is already in the log.
    // ignored: the run finished; the interruption mark is best-effort
    super::control::clear_run_interruption(owner, root, id, name).ignore(Discard::Cleanup);
    // A fast author may write a `short` and finish before the watch sees it.
    if let Some((ps, ids)) = &registered
        && !reviewer
        && ps.iter().any(|q| halts_or_unknown(root, id, q))
    {
        return Err(halt_for_questions(owner, root, id, name, ps, ids));
    }
    if let Some(e) = question_error {
        return repair_questions(cx, c, e);
    }
    Ok(c)
}

/// A malformed questions file at the end is repaired once more in the same session; the step does
/// not advance until the shape is valid.
fn repair_questions(cx: &RunningAgent<'_>, c: Run, e: crate::Error) -> Result<Run, Halt> {
    let owner = cx.environment.owner();
    let RunningAgent {
        root,
        id,
        name,
        harness,
        model,
        questions,
        questions_retry,
        environment,
        m,
        ..
    } = *cx;
    if !questions_retry {
        let error_text = e.to_string();
        let session = c.session.clone().ok_or_else(|| {
            Halt::Stopped(Stoppage::Gate(Gate::QuestionsWithoutSession {
                name: name.to_string(),
                id: id.to_string(),
                error: Box::new(e),
            }))
        })?;
        let step = log_step(name);
        let name2 = next(owner, root, id, &format!("{step}-questions"))?;
        let path = questions
            .map(|dir| {
                dir.strip_prefix(root)
                    .discard(Discard::NotTheShape)
                    .unwrap_or(dir)
                    .display()
                    .to_string()
            })
            .unwrap_or_default();
        let prompt = format!(
            "Your questions file in `{path}` does not have the requested shape: {error_text}.\n\nFix only that file: each question has `question`, `level` (`short`, `partial` or `free`) and `depends`."
        );
        let request2 = AgentRequest {
            name: &name2,
            harness,
            model,
            prompt: &prompt,
            resume: Some(&session),
            mounts: m,
        };
        let mut c2 = run_inner(root, id, &request2, environment, true)?;
        c2.absorb(c);
        return Ok(c2);
    }
    Err(Halt::Stopped(Stoppage::Gate(Gate::QuestionsStillBad {
        name: name.to_string(),
        id: id.to_string(),
        error: Box::new(e),
    })))
}

/// The ids and text of what cut the step: the own ones with their `Q-n`, the inherited ones with the
/// id of the owner and its question.
fn cut_reason(
    root: &Path,
    id: &str,
    ps: &[decisions::Question],
    ids: &[String],
) -> (String, String) {
    let mut names = ids.to_vec();
    let mut texts = Vec::new();
    for q in ps {
        match decisions_engine::halts_step(root, id, q).discard(Discard::View) {
            Some(Some((h, t))) if q.inherits.is_some() => {
                names.push(h);
                texts.push(t);
            }
            // It could not be known whether the inherited one is still open: it halted for that reason,
            // and it is named anyway.
            None if q.inherits.is_some() => {
                names.extend(q.inherits.clone());
                texts.push(q.question.clone());
            }
            _ if q.inherits.is_none() => texts.push(q.question.clone()),
            _ => {}
        }
    }
    (names.join(", "), texts.join(" "))
}

/// Whether a question halts the step. If it cannot be known (the origins or the decisions of an
/// inherited one's owner are not readable), it halts: it is the safe side, and the cut names it.
fn halts_or_unknown(root: &Path, id: &JobId, q: &orquesta_domain::decisions::Question) -> bool {
    !matches!(
        decisions_engine::halts_step(root, id, q).discard(Discard::SafeSide),
        Some(None)
    )
}

/// Cuts the step by its questions: notes the cut and returns the halt with its cause.
fn halt_for_questions(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    name: &str,
    ps: &[decisions::Question],
    ids: &[String],
) -> Halt {
    let (names, text) = cut_reason(root, id, ps, ids);
    let cause = QuestionCause::Cut {
        id: id.to_string(),
        step: log_step(name).to_string(),
        names,
        text,
    };
    note_cut(owner, root, id, name, &cause.to_string());
    Halt::question(cause)
}

/// The harness's provider failed: the error stays with the step, the run and the text of the log.
fn provider_failure(name: &str, id: &str, harness: Harness, text: String) -> Halt {
    Halt::failure(crate::job::error::Error::ProviderFailed {
        name: name.to_string(),
        id: id.to_string(),
        harness: harness.name().to_string(),
        text,
    })
}

/// Why a step failed: the log's last message, else the end of what the agent wrote to stderr (the
/// file may be gone by the time anyone reads the message), else where that file would be.
fn failure_reason(final_text: &str, err: &Path) -> String {
    if !final_text.is_empty() {
        return final_text.to_string();
    }
    let written = orquesta_core::file::read_text(err)
        .if_exists()
        .discard(Discard::View) // ignored: it only adds detail to a message that is complete without it
        .flatten()
        .unwrap_or_default();
    let lines: Vec<&str> = written.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return format!("see {}", err.display());
    }
    lines[lines.len().saturating_sub(5)..].join(" ")
}

/// The step ended with an error. The reason is usually in the log's last message (e.g. the plan's
/// session limit), not in stderr. The session is kept: it is resumed with `follow_up` once the reason
/// is resolved.
fn step_failure(
    name: &str,
    id: &str,
    harness: Harness,
    state: ExitStatus,
    c: &Run,
    err: &Path,
) -> Halt {
    let reason = failure_reason(&c.final_text, err);
    crate::job::agent::error::Error::Failure {
        name: name.to_string(),
        id: id.to_string(),
        harness: harness.name().to_string(),
        state: state.to_string(),
        reason,
    }
    .into()
}

#[cfg(test)]
mod cut_tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;

    #[test]
    fn releasing_guard_shortens_and_collects_agent_still_alive() {
        // An early exit with `?` drops the guard: the agent cannot be left running alone.
        let root = tempfile::tempdir().unwrap();
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        drop(ChildGuard::new(child, root.path(), &id("t"), "author"));
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "process {pid} is still alive or not reaped"
        );
    }

    fn job(root: &Path, id: &str, part_of: &str) {
        let dir = orquesta_core::paths::Project::new(root)
            .job(&orquesta_core::JobId::new(id).unwrap())
            .dir();
        let y = "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n";
        crate::store::test_support::write_to(&dir, "job.yaml", &format!("{y}{part_of}"));
    }

    fn inherits() -> decisions::Question {
        decisions::Question {
            id: None,
            question: String::new(),
            level: decisions::Level::Short,
            options: vec![],
            depends: "the design".into(),
            inherits: Some("t1/Q-1".into()),
            is_discovered: None,
            answers: None,
        }
    }

    #[test]
    fn an_inherited_short_with_open_owner_names_its_question() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        job(r, "t1", "");
        job(
            r,
            "dep",
            &format!(
                "part_of: [{{root: {}, project: p, job: t1}}]\n",
                r.display()
            ),
        );
        let mut q = inherits();
        q.inherits = None;
        q.question = "Are snapshots saved?".into();
        decisions_engine::register(
            &orquesta_core::Owner::for_test(),
            r,
            &id("t1"),
            "author",
            vec![q],
            false,
        )
        .unwrap();
        let ps = vec![inherits()];
        assert!(
            decisions_engine::halts_step(r, "dep", &ps[0])
                .unwrap()
                .is_some()
        );
        let (n, t) = cut_reason(r, "dep", &ps, &[]);
        assert_eq!((n.as_str(), t.as_str()), ("t1/Q-1", "Are snapshots saved?"));
        // Answered by the owner: it no longer halts.
        let mut ds = decisions_engine::load(r, &id("t1")).unwrap();
        ds[0].mark = decisions::Mark::Answered;
        decisions_engine::persistence::save(&orquesta_core::Owner::for_test(), r, &id("t1"), &ds)
            .unwrap();
        assert!(
            decisions_engine::halts_step(r, "dep", &ps[0])
                .unwrap()
                .is_none()
        );
    }
}
