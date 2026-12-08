//! The simple question: one read-only agent answers one question about the project, outside the jobs.
//!
//! It is not a job: there is no plan, no approval, no step and nothing is kept. The agent gets the
//! project mounted read-only (`Writes::Only([])`: nothing is writable), its log goes to a scratch
//! folder outside the project and is deleted once the answer is read. What the person asked and what was
//! answered live only in the page that asked.

pub mod error;
pub use error::Error;

use crate::R;
use orquesta_core::file::{create_output, delete_if_exists, read_text};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::models::model_requires_confirmation;
use orquesta_env::container::{self, Mounts, Writes};
use orquesta_env::environment::Environment;
use orquesta_env::harness::{
    RunCommand, command, harness_for_model, header, prepare_prompt, provider_error, read_run,
};
use std::io::Write;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long the agent may take in all. A question is short; one that needs more is a job.
const WALL_CAP: Duration = Duration::from_secs(3 * 60);

const PROMPT: &str = "Answer one concrete question about this project by reading it. You cannot change anything, and you must not try to. Be brief: a few sentences. Name the files you rely on as `path:line`. If the question needs more than reading (a change, research outside the project), say so in one sentence instead of guessing.\n\nQuestion: ";

/// What the agent answered, with what it cost.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    pub text: String,
    pub cost_usd: f64,
    pub seconds: u64,
    /// `harness · model`, or just the model for Claude.
    pub agent: String,
    /// The files the agent opened to answer, as the project shows them, without repeats.
    pub read: Vec<String>,
}

/// The files a log shows the agent reading: the targets of its `Read` tools, in order, without repeats.
fn files_read(harness: Harness, log: &str, root: &std::path::Path) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for e in orquesta_env::harness::trace(harness, log, root, 500).events {
        if let orquesta_domain::run::TraceEvent::Tool { tool, summary, .. } = e
            && tool.eq_ignore_ascii_case("read")
            && !summary.is_empty()
            && !files.contains(&summary)
        {
            files.push(summary);
        }
    }
    files
}

/// The agent that answers: the one the project's policy gives the `explore` role, else the model the
/// page asked with. A model the policy asks to confirm is refused: there is nobody to confirm it.
fn choose(root: &std::path::Path, requested: Option<&str>) -> R<(Harness, String)> {
    let policy = crate::intents::policy(root);
    let asked = requested.map(str::trim).filter(|m| !m.is_empty());
    if let Some(role) = policy.for_role("explore") {
        let harness = role
            .harness
            .or_else(|| asked.and_then(harness_for_model))
            .unwrap_or(Harness::Claude);
        return Ok((harness, role.model.clone()));
    }
    let model = asked.ok_or(Error::NoModel)?;
    if model_requires_confirmation(&policy, model) {
        return Err(Error::NeedsConfirmation {
            model: model.to_string(),
        }
        .into());
    }
    Ok((
        harness_for_model(model).unwrap_or(Harness::Claude),
        model.to_string(),
    ))
}

/// Asks `question` about the project of `environment`. Blocks until the agent answers, fails or hits
/// [`WALL_CAP`].
pub fn ask(environment: &Environment, question: &str, model: Option<&str>) -> R<Answered> {
    let question = question.trim();
    if question.is_empty() {
        return Err(Error::Empty.into());
    }
    let root = environment.root.as_path();
    let (harness, model) = choose(root, model)?;
    let prompt = crate::job::with_language(&format!("{PROMPT}{question}"));

    // Scratch outside the project, one pair of files per question. The counter keeps two questions in the
    // same second of one process apart.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = orquesta_core::state::from_project_or_local(root, "ask");
    orquesta_core::io(std::fs::create_dir_all(&dir), &dir)?;
    let name = format!(
        "{}-{}-{}",
        orquesta_core::now_unix(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let (log, err) = (
        dir.join(format!("{name}.jsonl")),
        dir.join(format!("{name}.err")),
    );
    let outcome = run(environment, harness, &model, &prompt, &name, (&log, &err));
    // Cleanup: the answer is already in `outcome`, and a leftover scratch file costs nothing.
    delete_if_exists(&log).ignore(Discard::Cleanup);
    delete_if_exists(&err).ignore(Discard::Cleanup);
    outcome
}

/// Waits for the agent up to `WALL_CAP` (polling: std has no `wait` with a timeout); past it the agent and its container are stopped.
fn wait(
    child: &mut std::process::Child,
    harness: Harness,
    label: &str,
    root: &std::path::Path,
    started: Instant,
) -> R<std::process::ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if started.elapsed() >= WALL_CAP => {
                child.kill().ignore(Discard::Cleanup); // ignored: if it just finished there is nothing to kill
                container::stop(root, &[format!("label=orquesta.step={label}")]);
                child.wait().ignore(Discard::Cleanup); // ignored: it only reaps the process
                return Err(Error::TimedOut {
                    minutes: WALL_CAP.as_secs() / 60,
                }
                .into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(source) => {
                return Err(Error::NotWaited {
                    harness: harness.name().to_string(),
                    source,
                }
                .into());
            }
        }
    }
}

fn run(
    environment: &Environment,
    harness: Harness,
    model: &str,
    prompt: &str,
    name: &str,
    (log, err): (&std::path::Path, &std::path::Path),
) -> R<Answered> {
    let root = environment.root.as_path();
    let mut file = create_output(log)?;
    orquesta_core::io(writeln!(file, "{}", header(harness)), log)?;
    let mut mounts = Mounts::with(Writes::Only(Vec::new()));
    let label = format!("ask/{name}");
    mounts.step = Some(label.clone());
    let started = Instant::now();
    let mut child = command(
        harness,
        &RunCommand {
            root,
            model,
            prompt,
            resume: None,
            agents: None,
            settings: None,
            mounts: &mounts,
            origin: &environment.origin,
        },
    )?
    .stdout(Stdio::from(file))
    .stderr(create_output(err)?)
    .spawn()
    .map_err(|source| Error::NotLaunched {
        harness: harness.name().to_string(),
        source,
    })?;
    if let Some(mut input) = child.stdin.take() {
        let payload = prepare_prompt(harness, prompt);
        orquesta_core::io(input.write_all(&payload), log)?;
    }
    let status = wait(&mut child, harness, &label, root, started)?;
    let (out, errors) = (
        read_text(log).if_exists()?.unwrap_or_default(),
        read_text(err).if_exists()?.unwrap_or_default(),
    );
    let seen = read_run(harness, &out, &errors);
    if let Some(reason) = provider_error(harness, &out) {
        return Err(Error::Failed {
            harness: harness.name().to_string(),
            reason,
        }
        .into());
    }
    let text = seen.final_text.trim().to_string();
    if text.is_empty() {
        return Err(if status.success() {
            Error::Unanswered
        } else {
            Error::Failed {
                harness: harness.name().to_string(),
                reason: format!("exited with {status}"),
            }
        }
        .into());
    }
    Ok(Answered {
        read: files_read(harness, &out, root),
        text,
        cost_usd: seen.session_cost.unwrap_or(seen.cost_usd),
        seconds: started.elapsed().as_secs(),
        agent: if harness == Harness::Claude {
            model.to_string()
        } else {
            format!("{} · {model}", harness.name())
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project(policy: Option<&str>) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        if let Some(p) = policy {
            fs::create_dir_all(d.path().join(".orquesta")).unwrap();
            fs::write(d.path().join(".orquesta/policy.yaml"), p).unwrap();
        }
        d
    }

    #[test]
    fn the_files_read_are_the_targets_of_read_tools_once_each() {
        let d = project(None);
        let root = d.path().canonicalize().unwrap();
        let tool = |name: &str, file: &std::path::Path| {
            serde_json::json!({"type": "assistant", "message": {"content": [
                {"type": "tool_use", "name": name, "input": {"file_path": file.to_str().unwrap()}}
            ]}})
            .to_string()
        };
        let log = [
            tool("Read", &root.join("a.rs")),
            tool("Write", &root.join("w.rs")),
            tool("Read", &root.join("a.rs")),
            tool("Read", &root.join("b.rs")),
        ]
        .join("\n");
        assert_eq!(
            files_read(Harness::Claude, &log, &root),
            vec!["a.rs", "b.rs"]
        );
    }

    fn refused(r: R<(Harness, String)>) -> Error {
        match r {
            Err(crate::Error::Ask(e)) => e,
            other => panic!("expected an ask error, got {other:?}"),
        }
    }

    #[test]
    fn without_a_role_the_model_of_the_page_answers_and_decides_its_harness() {
        let d = project(None);
        assert_eq!(
            choose(d.path(), Some(" haiku ")).unwrap(),
            (Harness::Claude, "haiku".to_string())
        );
        assert!(matches!(refused(choose(d.path(), None)), Error::NoModel));
        assert!(matches!(
            refused(choose(d.path(), Some("  "))),
            Error::NoModel
        ));
    }

    #[test]
    fn the_model_the_policy_gives_the_explore_role_wins_over_the_page() {
        let d = project(Some(
            "models:\n  by_role:\n    explore: {harness: agy, model: judge}\n",
        ));
        assert_eq!(
            choose(d.path(), Some("haiku")).unwrap(),
            (Harness::Agy, "judge".to_string())
        );
        assert_eq!(
            choose(d.path(), None).unwrap(),
            (Harness::Agy, "judge".to_string()),
            "the role is enough: the page need not say a model"
        );
    }

    #[test]
    fn a_model_that_asks_for_confirmation_is_refused_because_nobody_can_confirm_it() {
        let d = project(None);
        assert!(matches!(
            refused(choose(d.path(), Some("opus"))),
            Error::NeedsConfirmation { .. }
        ));
        let d = project(Some("models:\n  allowed: [haiku]\n"));
        assert!(choose(d.path(), Some("haiku")).is_ok());
        assert!(matches!(
            refused(choose(d.path(), Some("sonnet"))),
            Error::NeedsConfirmation { .. }
        ));
    }
}
