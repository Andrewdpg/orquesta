//! The project's context provider: a command that receives the task of a step and returns markdown with
//! what the agent needs to look at, so that it does not explore the repo from scratch. It is declared in
//! `.orquesta/context.yaml`, which the person writes (the agents cannot write `.orquesta/`):
//!
//! ```yaml
//! refresh: [codegraph, sync]        # optional: runs first, e.g. to bring an index up to date
//! command: [codegraph, context]     # the task goes as the last argument; the output is markdown
//! seconds: 60                       # optional: cap for each command
//! ```
//!
//! It runs **in a container** with the project's image, the project read-only and without
//! credentials (review 11, C1.13): `context.yaml` arrives with the repo and the command reads files
//! that the agents write, so it is not run on the host. It is optional: without the file, or if the
//! command fails, the step runs anyway and without context (with a notice).
//!
//! ponytail: it is a concrete extension point, not a plugin system. Generalize it when
//! a second real case appears (e.g. credential providers) and design it from both.

use orquesta_core::{Discard, Discardable};
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const FILE: &str = "context.yaml";
/// The task that the command receives: a step's task can be a whole document.
const TASK_CAP: usize = 2000;
/// The markdown that enters the prompt.
const OUTPUT_CAP: usize = 30_000;
const SECONDS: u64 = 60;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    refresh: Vec<String>,
    command: Vec<String>,
    #[serde(default)]
    seconds: Option<u64>,
}

/// Builds the process that runs a program of the provider.
type Launcher<'a> = dyn Fn(&str) -> Result<Command, String> + 'a;

/// The provider's `docker run`: the project read-only (except `.codegraph`, the cache that
/// `refresh` updates), without a harness and therefore without credentials.
fn in_container(root: &Path, program: &str) -> Result<Command, String> {
    crate::container::wrap(
        root,
        false,
        program,
        &mounts(),
        None,
        &crate::origin::Origin::cli(),
    )
    .map_err(|e| e.to_string())
}

// Why: it runs in a container (C1.13), not on the host, so the repo's `context.yaml` gets network and
// the project's home volume (see `container::home_volume`) but no credentials and a read-only project;
// `trust::require` is not asked because nothing it can reach is the person's.
fn mounts() -> crate::container::Mounts {
    crate::container::Mounts::with(crate::container::Writes::Only(Vec::new()))
}

/// The context section for a step's prompt, or empty if there is no provider or it failed.
pub fn section_for(root: &Path, task: &str) -> String {
    for_with(root, task, &|program| in_container(root, program))
}

fn for_with(root: &Path, task: &str, launch: &Launcher<'_>) -> String {
    let path = orquesta_core::paths::Project::new(root)
        .orquesta()
        .join(FILE);
    let text = match orquesta_core::file::read_text(&path).if_exists() {
        Ok(Some(t)) => t,
        Ok(None) => return String::new(),
        Err(e) => return notify(&format!("cannot read {}: {e}", path.display())),
    };
    let c: Config = match serde_saphyr::from_str(&text) {
        Ok(c) => c,
        Err(e) => return notify(&format!("{} is malformed: {e}", path.display())),
    };
    if c.command.is_empty() {
        return notify(&format!("{}: `command` is empty", path.display()));
    }
    let cap = Duration::from_secs(c.seconds.unwrap_or(SECONDS).max(1));
    if !c.refresh.is_empty()
        && let Err(e) = run(launch, &c.refresh, None, cap)
    {
        notify(&format!("`{}` failed: {e}", c.refresh.join(" ")));
    }
    let task: String = task.chars().take(TASK_CAP).collect();
    match run(launch, &c.command, Some(&task), cap) {
        Ok(md) if !md.trim().is_empty() => section(&c.command.join(" "), &md),
        Ok(_) => String::new(),
        Err(e) => notify(&format!("`{}` failed: {e}", c.command.join(" "))),
    }
}

fn section(command: &str, md: &str) -> String {
    let md: String = md.trim().chars().take(OUTPUT_CAP).collect();
    format!(
        "\n\n## Project context\n\n`{command}` put it together for this task before you started: begin here and open files only for what is missing.\n\n{md}\n"
    )
}

fn notify(text: &str) -> String {
    eprintln!("notice: context provider: {text}; the step continues without context");
    String::new()
}

/// Runs `argv` (plus `last`, if any) in `root` and returns its standard output, or an error if it fails
/// or exceeds `cap`.
fn run(
    launch: &Launcher<'_>,
    argv: &[String],
    last: Option<&str>,
    cap: Duration,
) -> Result<String, String> {
    let (program, args) = argv.split_first().ok_or("sin programa")?;
    let mut child = launch(program)?
        .args(args)
        .args(last)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut output = child.stdout.take().ok_or("sin salida")?;
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        output.read_to_end(&mut v).ignore(Discard::Accessory); // ignored: what was read before an error is still usable
        v
    });
    let deadline = Instant::now() + cap;
    let state = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if Instant::now() >= deadline {
            child.kill().ignore(Discard::Cleanup); // ignored: if it finished just now, there is nothing to kill
            child.wait().ignore(Discard::Cleanup); // ignored: only reaps the process
            return Err(format!("timed out after {} s", cap.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let v = reader
        .join()
        .discard(Discard::Accessory)
        .unwrap_or_default();
    if !state.success() {
        return Err(format!("exited with {state}"));
    }
    Ok(String::from_utf8_lossy(&v).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the unit tests the program runs directly in the temporary directory: what is tested
    /// is the reading of the configuration, the cap and the section; the container is tested separately.
    fn section_for(root: &Path, task: &str) -> String {
        for_with(root, task, &|program| {
            let mut c = Command::new(program);
            c.current_dir(root);
            Ok(c)
        })
    }

    fn project(config: Option<&str>) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let o = d.path().join(".orquesta");
        std::fs::create_dir_all(&o).unwrap();
        if let Some(c) = config {
            std::fs::write(o.join(FILE), c).unwrap();
        }
        d
    }

    #[test]
    fn without_provider_no_context() {
        assert_eq!(section_for(project(None).path(), "x"), "");
    }

    #[test]
    fn command_receives_task_and_output_enters_as_section() {
        let d = project(Some(
            "refresh: [sh, -c, 'echo done > refreshed']\ncommand: [sh, -c, 'echo \"# map of $0\"']\n",
        ));
        let s = section_for(d.path(), "fix the login");
        assert!(s.contains("## Project context"), "{s}");
        assert!(s.contains("# map of fix the login"), "{s}");
        assert!(d.path().join("refreshed").exists(), "refresh did not run");
    }

    #[test]
    fn command_that_fails_or_takes_long_does_not_halt_step() {
        let d = project(Some("command: [sh, -c, 'exit 3']\n"));
        assert_eq!(section_for(d.path(), "x"), "");
        let d = project(Some("command: [sleep, '5']\nseconds: 1\n"));
        let start = Instant::now();
        assert_eq!(section_for(d.path(), "x"), "");
        assert!(start.elapsed() < Duration::from_secs(4));
        let d = project(Some("command: not-a-list\n"));
        assert_eq!(section_for(d.path(), "x"), "");
    }

    /// Review 11, C1.13: the `context.yaml` of a project (which can arrive with a clone, and whose
    /// command reads files that the agents write) is not run on the host.
    #[test]
    fn provider_runs_in_read_only_container_without_credentials() {
        let d = project(None);
        let r = d.path().canonicalize().unwrap();
        let c = crate::container::docker_command(
            &r,
            false,
            "codegraph",
            &mounts(),
            None,
            &crate::origin::Origin::cli(),
            "image",
        )
        .unwrap();
        assert_eq!(c.get_program(), "docker");
        let args: Vec<String> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let r = r.display().to_string();
        assert!(args.contains(&format!("{r}:{r}:ro")), "{args:?}");
        assert!(c.get_envs().next().is_none(), "no credentials");
        assert_eq!(args.last().map(String::as_str), Some("codegraph"));
    }
}
