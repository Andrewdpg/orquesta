//! Whether Docker is ready for the agents and how the base image is coming along, for the first-run
//! screen. Reading the state starts nothing; the build starts only when someone asks for it, once at a
//! time, in a thread of this process, and what it prints is kept in memory (a bounded tail).
//!
//! The CLI's own `ensure_image` (`container`) builds the same image quietly when a run needs it.

use crate::container::{DOCKERFILE, IMAGE, image_with_fingerprint};
use orquesta_core::{Discard, Discardable};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long `docker info` may take before the daemon is taken as not answering.
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
/// The last lines of the build output that are kept.
const TAIL: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NotInstalled,
    NotRunning,
    ImageMissing,
    Ready,
}

/// What a command did within the time given.
#[derive(Debug, PartialEq, Eq)]
enum Ran {
    Missing,
    Success,
    Failed,
    TimedOut,
}

fn run_quiet(program: &str, args: &[&str], limit: Duration) -> Ran {
    let spawned = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            return if e.kind() == std::io::ErrorKind::NotFound {
                Ran::Missing
            } else {
                Ran::Failed
            };
        }
    };
    let deadline = Instant::now() + limit;
    loop {
        // An error asking is taken as the process not answering: it is stopped like one that is late.
        match child.try_wait().discard(Discard::SafeSide) {
            Some(Some(status)) => {
                return if status.success() {
                    Ran::Success
                } else {
                    Ran::Failed
                };
            }
            Some(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Some(None) | None => {
                child.kill().ignore(Discard::Cleanup); // ignored: a process already gone is what we want
                child.wait().ignore(Discard::Cleanup); // ignored: reaping it
                return Ran::TimedOut;
            }
        }
    }
}

fn probe_with(program: &str, tag: &str) -> State {
    match run_quiet(program, &["info"], PROBE_TIMEOUT) {
        Ran::Missing => return State::NotInstalled,
        Ran::Failed | Ran::TimedOut => return State::NotRunning,
        Ran::Success => {}
    }
    match run_quiet(program, &["image", "inspect", tag], PROBE_TIMEOUT) {
        Ran::Success => State::Ready,
        _ => State::ImageMissing,
    }
}

/// Docker's state for the base image of this build of orquesta.
pub fn state() -> State {
    probe_with("docker", &image_with_fingerprint())
}

/// The build as a person following it needs to see it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub running: bool,
    /// `[step/steps]` of the last step Docker announced.
    pub step: Option<u32>,
    pub steps: Option<u32>,
    pub tail: Vec<String>,
    /// `None` while it runs or before any build; `Some(true)` built; `Some(false)` failed (see `tail`).
    pub finished: Option<bool>,
}

// Why: one base image exists per machine, so one build at a time (`start_with` refuses a second).
static BUILD: Mutex<Progress> = Mutex::new(Progress {
    running: false,
    step: None,
    steps: None,
    tail: Vec::new(),
    finished: None,
});

fn lock() -> std::sync::MutexGuard<'static, Progress> {
    match BUILD.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// The build in progress, or the last one.
pub fn progress() -> Progress {
    lock().clone()
}

/// `#5 [2/9] RUN …` (also `#5 [stage 2/9] …`) says which step Docker is on.
fn step_marker(line: &str) -> Option<(u32, u32)> {
    let rest = line.strip_prefix('#')?;
    let (_, rest) = rest.split_once(' ')?;
    let inner = rest.strip_prefix('[')?.split_once(']')?.0;
    let (k, n) = inner.split_whitespace().last()?.split_once('/')?;
    Some((
        k.parse().discard(Discard::NotTheShape)?,
        n.parse().discard(Discard::NotTheShape)?,
    ))
}

fn note(line: String) {
    let mut p = lock();
    if let Some((k, n)) = step_marker(&line) {
        p.step = Some(k);
        p.steps = Some(n);
    }
    p.tail.push(line);
    if p.tail.len() > TAIL {
        p.tail.remove(0);
    }
}

// Why: not `container::ensure_image`: that one is quiet and blocks to return a typed error; this one
// streams docker's output to the UI's progress. Both tag the base image with `image_with_fingerprint`.
fn build_with(program: &str, tag: &str, dockerfile: &str) -> bool {
    let spawned = Command::new(program)
        .args(["build", "--progress=plain", "-t", IMAGE, "-t", tag, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            note(format!("cannot run `{program}`: {e}"));
            return false;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        // Leaving the block closes stdin, which tells docker that the Dockerfile is complete.
        if let Err(e) = stdin.write_all(dockerfile.as_bytes()) {
            note(format!("cannot send the Dockerfile: {e}"));
        }
    }
    if let Some(stderr) = child.stderr.take() {
        for line in BufReader::new(stderr).lines() {
            match line {
                Ok(l) => note(l),
                Err(e) => {
                    note(format!("cannot read the build output: {e}"));
                    break;
                }
            }
        }
    }
    match child.wait() {
        Ok(status) => status.success(),
        Err(e) => {
            note(format!("cannot wait for the build: {e}"));
            false
        }
    }
}

fn start_with(program: &'static str, tag: String, dockerfile: &'static str) -> bool {
    {
        let mut p = lock();
        if p.running {
            return false;
        }
        *p = Progress {
            running: true,
            ..Progress::default()
        };
    }
    std::thread::spawn(move || {
        let built = build_with(program, &tag, dockerfile);
        let mut p = lock();
        p.running = false;
        p.finished = Some(built);
    });
    true
}

/// Starts building the base image if no build is running. `false` means one already is.
pub fn start_build() -> bool {
    start_with("docker", image_with_fingerprint(), DOCKERFILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &std::path::Path, body: &str) -> String {
        let p = dir.join("docker");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p.display().to_string()
    }

    #[test]
    fn the_state_tells_apart_missing_stopped_without_image_and_ready() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(probe_with("/nonexistent/docker", "t"), State::NotInstalled);
        let down = script(d.path(), "exit 1");
        assert_eq!(probe_with(&down, "t"), State::NotRunning);
        let no_image = script(d.path(), r#"[ "$1" = info ] && exit 0; exit 1"#);
        assert_eq!(probe_with(&no_image, "t"), State::ImageMissing);
        let ready = script(d.path(), "exit 0");
        assert_eq!(probe_with(&ready, "t"), State::Ready);
    }

    #[test]
    fn a_daemon_that_does_not_answer_is_not_running() {
        let d = tempfile::tempdir().unwrap();
        let hung = script(d.path(), "sleep 30");
        let t = Instant::now();
        assert_eq!(
            run_quiet(&hung, &["info"], Duration::from_millis(300)),
            Ran::TimedOut
        );
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    /// One test for the build because its state is the process's: it follows the steps, keeps the
    /// tail bounded, refuses a second build while one runs, and says whether it worked.
    #[test]
    fn a_build_reports_its_steps_runs_once_and_says_how_it_ended() {
        let d = tempfile::tempdir().unwrap();
        let ok: &'static str = Box::leak(
            script(
                d.path(),
                r##"cat >/dev/null; echo "#1 [1/3] RUN a" >&2; echo "#2 [2/3] RUN b" >&2; sleep 1; for i in $(seq 1 300); do echo "line $i" >&2; done; exit 0"##,
            )
            .into_boxed_str(),
        );
        assert!(start_with(ok, "t".into(), "FROM x"));
        assert!(
            !start_with(ok, "t".into(), "FROM x"),
            "a second build is not started"
        );
        assert!(progress().running);
        while progress().running {
            std::thread::sleep(Duration::from_millis(50));
        }
        let p = progress();
        assert_eq!(
            (p.step, p.steps, p.finished),
            (Some(2), Some(3), Some(true))
        );
        assert_eq!(p.tail.len(), TAIL);
        assert_eq!(p.tail.last().unwrap(), "line 300");

        let bad: &'static str = Box::leak(
            script(
                d.path(),
                r#"cat >/dev/null; echo "error: no network" >&2; exit 1"#,
            )
            .into_boxed_str(),
        );
        assert!(start_with(bad, "t".into(), "FROM x"));
        while progress().running {
            std::thread::sleep(Duration::from_millis(50));
        }
        let p = progress();
        assert_eq!(p.finished, Some(false));
        assert_eq!(
            p.tail,
            ["error: no network"],
            "a new build starts from a clean tail"
        );
    }

    #[test]
    fn the_step_is_read_from_the_plain_output() {
        assert_eq!(step_marker("#5 [2/9] RUN apt-get update"), Some((2, 9)));
        assert_eq!(step_marker("#7 [stage-1 3/12] COPY a b"), Some((3, 12)));
        assert_eq!(step_marker("#5 0.123 some output"), None);
        assert_eq!(step_marker("#5 DONE 1.2s"), None);
        assert_eq!(step_marker("Step 3/9"), None);
    }
}
