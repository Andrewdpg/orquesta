//! Everything orquesta knows about each harness: how to assemble its command, how to read its log and
//! where its models and credentials come from. The `enum Arnes` is data from `orquesta-domain`; here it
//! is dispatched once, in [`imp`], to one implementation per file.
//!
//! The functions that read a log ([`read_run`], [`progress`], [`touches`] and [`trace`]) receive the
//! harness of the step; it comes from the header that opens every log ([`harness_from_header`]).

mod agy;
mod claude;
mod opencode;

use crate::R;
use crate::connection::Login;
use crate::container::Mounts;
use crate::credentials;
use crate::origin::Origin;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::{Progress, Run, Touches, Trace};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The models that the local provider says it has, without the shape the UI gives them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Models {
    pub models: Vec<String>,
    pub source: String,
    pub error: Option<String>,
}

/// A credential that a harness declares for `orquesta providers`.
pub struct Credential {
    pub name: &'static str,
    pub state: R<Option<credentials::Origin>>,
    pub fix: &'static str,
}

/// What the command of a run needs. The prompt does not travel in the arguments: the caller writes it
/// to the process's standard input after launching it.
pub struct RunCommand<'a> {
    pub root: &'a Path,
    pub model: &'a str,
    pub prompt: &'a str,
    pub resume: Option<&'a str>,
    pub agents: Option<&'a Path>,
    pub settings: Option<&'a Path>,
    pub mounts: &'a Mounts,
    pub origin: &'a Origin,
}

impl RunCommand<'_> {
    /// The session to resume, if it looks like an id. It comes from a log the agent wrote, and goes
    /// to the harness as an argument: one that starts with `-` would be read as a flag.
    pub(crate) fn resume_id(&self) -> Option<&str> {
        self.resume.filter(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
                && !s.starts_with('-')
        })
    }
}

/// What a harness can do. Each implementation lives in its own file and does not know the others.
pub trait HarnessImpl: Sync {
    fn command(&self, c: &RunCommand) -> R<Command>;
    fn interactive_command(
        &self,
        root: &Path,
        session: &str,
        mounts: &Mounts,
        origin: &Origin,
    ) -> R<Command>;
    fn read_run(&self, log: &str, err: &str) -> Run;
    fn provider_error(&self, log: &str) -> Option<String>;
    fn progress(&self, log: &str) -> Progress;
    fn touches(&self, log: &str, root: &Path) -> Touches;
    fn trace(&self, log: &str, root: &Path, max: usize) -> Trace;
    fn supports_team(&self) -> bool;
    fn harness_for_model(&self, model: &str) -> Option<Harness>;
    fn models(&self) -> Models;
    /// How it is connected: see [`crate::connection`].
    fn login(&self) -> R<Login>;
    /// The shell line that tests the credential with a minimal request.
    fn smoke_test(&self) -> &'static str;
    /// `meter` is the URL of the run's cost meter, if the harness talks to a provider
    /// that is metered (see `crate::meter`).
    fn credentials(
        &self,
        c: &mut Command,
        root: &Path,
        reads: &[PathBuf],
        meter: Option<&str>,
    ) -> R<()>;
    fn declared_credentials(&self) -> Vec<Credential>;
    fn prepare_prompt<'a>(&self, prompt: &'a str) -> std::borrow::Cow<'a, [u8]> {
        std::borrow::Cow::Borrowed(prompt.as_bytes())
    }
}

/// The only `match` that translates the serializable data to its implementation.
fn imp(harness: Harness) -> &'static dyn HarnessImpl {
    match harness {
        Harness::Claude => &claude::Claude,
        Harness::Opencode => &opencode::Opencode,
        Harness::Agy => &agy::Agy,
    }
}

/// All the harnesses, in the order they are shown and in which their model prefixes are tried.
pub fn all() -> [Harness; 3] {
    [Harness::Claude, Harness::Opencode, Harness::Agy]
}

pub fn command(harness: Harness, c: &RunCommand) -> R<Command> {
    imp(harness).command(c)
}

pub fn interactive_command(
    harness: Harness,
    root: &Path,
    session: &str,
    mounts: &Mounts,
    origin: &Origin,
) -> R<Command> {
    imp(harness).interactive_command(root, session, mounts, origin)
}

pub fn read_run(harness: Harness, log: &str, err: &str) -> Run {
    imp(harness).read_run(log, err)
}

/// The last error that the provider sent inside the log, if there is one: the agent may still be alive
/// after writing it, so whoever watches the step cuts it off instead of waiting for it.
pub fn provider_error(harness: Harness, log: &str) -> Option<String> {
    imp(harness).provider_error(log)
}

/// Counts the progress of a run from its log. It is pure and tolerant: a line still half-written
/// (the process is still flushing it) or garbage does not break the progress of the whole fan-out.
pub fn progress(harness: Harness, log: &str) -> Progress {
    imp(harness).progress(log)
}

/// The files the agent wrote or edited and the shell commands it ran. Reads do not count:
/// "touched" is what it wrote.
pub fn touches(harness: Harness, log: &str, root: &Path) -> Touches {
    imp(harness).touches(log, root)
}

/// The path of a subagent, as data: text and tools in order, without the closing or the
/// raw results. `max` limits the saved events.
pub fn trace(harness: Harness, log: &str, root: &Path, max: usize) -> Trace {
    imp(harness).trace(log, root, max)
}

/// The first line of every new log: the harness that wrote it. It is not JSON, so the stream-json
/// readers ignore it; it is read before looking at the content.
const HEADER: &str = "# orquesta-harness: ";

/// The header that opens a log. It is written before launching the agent, with the step's harness.
pub fn header(harness: Harness) -> String {
    format!("{HEADER}{}", harness.name())
}

/// The harness that wrote a new log, if it has a header. An old log does not have one.
pub fn harness_from_header(log: &str) -> Option<Harness> {
    let first = log.lines().next()?;
    first
        .strip_prefix(HEADER)?
        .trim()
        .parse::<Harness>()
        .discard(Discard::NotTheShape)
}

pub use claude::hooks_settings;

pub fn supports_team(harness: Harness) -> bool {
    imp(harness).supports_team()
}

/// The harness that corresponds to a model, if the name is enough to decide it. A model with `/`
/// that is not OpenCode's leaves the step's harness as it was.
pub fn harness_for_model(model: &str) -> Option<Harness> {
    all()
        .into_iter()
        .find_map(|harness| imp(harness).harness_for_model(model))
}

pub fn models(harness: Harness) -> Models {
    imp(harness).models()
}

/// Configures the harness's credential. Claude returns where it stored it; OpenCode leaves it in its
/// own `auth.json`.
pub fn login(harness: Harness) -> R<Login> {
    imp(harness).login()
}

pub fn smoke_test(harness: Harness) -> &'static str {
    imp(harness).smoke_test()
}

/// The environment variables and the configuration that the container of the running harness receives.
pub fn credentials(
    harness: Harness,
    c: &mut Command,
    root: &Path,
    reads: &[PathBuf],
    meter: Option<&str>,
) -> R<()> {
    imp(harness).credentials(c, root, reads, meter)
}

/// The credentials the harness declares, for the state that `orquesta providers` shows.
pub fn declared_credentials(harness: Harness) -> Vec<Credential> {
    imp(harness).declared_credentials()
}

/// Prepares the payload of the prompt that is written to the process's standard input.
pub fn prepare_prompt(harness: Harness, prompt: &str) -> std::borrow::Cow<'_, [u8]> {
    imp(harness).prepare_prompt(prompt)
}

pub(super) fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            chars.by_ref().find(|c| c.is_ascii_alphabetic());
        } else {
            out.push(c);
        }
    }
    out
}

pub(super) fn visible(root: Option<&Path>, path: &str) -> String {
    root.and_then(|r| {
        Path::new(path)
            .strip_prefix(r)
            .discard(Discard::NotTheShape)
    })
    .map(|r| r.to_string_lossy().into_owned())
    .unwrap_or_else(|| path.to_string())
}

pub(super) fn note_file(t: &mut Touches, file: &str, root: Option<&Path>) {
    let a = visible(root, file);
    if !t.files.contains(&a) {
        t.files.push(a);
    }
}

pub(super) fn note_command(t: &mut Touches, c: &str) {
    // A multi-line command takes up half the screen: the first line is enough to know what ran.
    let first = c.lines().next().unwrap_or("").trim();
    let short: String = if first.chars().count() > 120 {
        format!("{}…", first.chars().take(119).collect::<String>())
    } else {
        first.to_string()
    };
    if !short.is_empty() && !t.commands.contains(&short) {
        t.commands.push(short);
    }
}

pub(super) fn visible_path(root: Option<&Path>, path: &str) -> String {
    root.and_then(|r| {
        Path::new(path)
            .strip_prefix(r)
            .discard(Discard::NotTheShape)
    })
    .map(|r| r.to_string_lossy().replace('\\', "/"))
    .unwrap_or_else(|| path.to_string())
}

pub(super) fn first_line(s: &str, max: usize) -> String {
    let first = s.lines().next().unwrap_or("").trim();
    if first.chars().count() <= max {
        first.to_string()
    } else {
        format!(
            "{}…",
            first
                .chars()
                .take(max.saturating_sub(1))
                .collect::<String>()
        )
    }
}

pub(super) fn trim(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

/// The tests that change the process's `HOME` and `XDG_DATA_HOME` (this one and
/// `missing_credential_and_wrong_permissions` in `harness/agy.rs`) run one at a time with this shared mutex.
#[cfg(test)]
pub(crate) static HOME_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{IMAGE, Mounts, Writes, docker_command};

    #[test]
    fn a_resume_id_that_is_not_an_id_is_not_passed() {
        let m = Mounts::with(Writes::WholeProject);
        let o = Origin::cli();
        let r = |s| RunCommand {
            root: Path::new("/p"),
            model: "m",
            prompt: "",
            resume: Some(s),
            agents: None,
            settings: None,
            mounts: &m,
            origin: &o,
        };
        assert_eq!(r("ses_1-a.B").resume_id(), Some("ses_1-a.B"));
        for bad in ["--dangerously", "a b", "", "a;b"] {
            assert_eq!(r(bad).resume_id(), None, "{bad}");
        }
    }

    #[test]
    fn each_harness_recognizes_only_its_provider_error() {
        let log = r#"{"type":"error","error":{"data":{"message":"no quota"}}}"#;
        assert_eq!(
            provider_error(Harness::Opencode, log).as_deref(),
            Some("no quota")
        );
        assert_eq!(provider_error(Harness::Claude, log), None);
    }

    #[test]
    fn each_harness_gets_only_its_credentials() {
        let _turn = HOME_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let home = tempfile::tempdir().unwrap();
        orquesta_core::state::set_thread_home(Some(home.path().join("data/orquesta")));
        let store = home.path().join("data/orquesta/credentials");
        crate::credentials::save(&store.join("claude/token"), "fake-token").unwrap();
        crate::credentials::save(
            &store.join("opencode/auth.json"),
            r#"{"openrouter":{"type":"api","key":"fake-key"}}"#,
        )
        .unwrap();
        let previous = std::env::var_os("HOME");
        let previous_data = std::env::var_os("XDG_DATA_HOME");
        unsafe {
            std::env::set_var("HOME", home.path());
            std::env::set_var("XDG_DATA_HOME", home.path().join("data"));
        }
        let d = tempfile::tempdir().unwrap();
        let orquesta = d.path().join(".orquesta");
        std::fs::create_dir_all(&orquesta).unwrap();
        std::fs::write(
            orquesta.join("policy.yaml"),
            "subagents:\n  model: subagent-model\n",
        )
        .unwrap();
        let args = |harness| {
            let c = docker_command(
                d.path(),
                false,
                "sh",
                &Mounts::with(Writes::WholeProject),
                harness,
                &Origin::cli(),
                IMAGE,
            )
            .unwrap();
            c.get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let claude = args(Some(Harness::Claude));
        let opencode = args(Some(Harness::Opencode));
        let agy = args(Some(Harness::Agy));
        let without_harness = args(None);
        for (variable, value) in [("HOME", previous), ("XDG_DATA_HOME", previous_data)] {
            match value {
                Some(v) => unsafe { std::env::set_var(variable, v) },
                None => unsafe { std::env::remove_var(variable) },
            }
        }
        let has = |args: &[String], v: &str| args.windows(2).any(|p| p == ["-e", v]);
        assert!(has(&claude, "CLAUDE_CODE_OAUTH_TOKEN"), "{claude:?}");
        assert!(
            has(&claude, "CLAUDE_CODE_SUBAGENT_MODEL=subagent-model"),
            "{claude:?}"
        );
        assert!(!has(&claude, "OPENROUTER_API_KEY"), "{claude:?}");
        assert!(!has(&claude, "OPENCODE_AUTH_CONTENT"), "{claude:?}");
        assert!(!has(&claude, "OPENCODE_CONFIG_CONTENT"), "{claude:?}");
        assert!(
            !claude.iter().any(|a| a.contains("credentials/agy")),
            "{claude:?}"
        );
        assert!(!has(&opencode, "CLAUDE_CODE_OAUTH_TOKEN"), "{opencode:?}");
        assert!(
            !has(&opencode, "CLAUDE_CODE_SUBAGENT_MODEL=subagent-model"),
            "{opencode:?}"
        );
        assert!(has(&opencode, "OPENROUTER_API_KEY"), "{opencode:?}");
        assert!(has(&opencode, "OPENCODE_AUTH_CONTENT"), "{opencode:?}");
        assert!(has(&opencode, "OPENCODE_CONFIG_CONTENT"), "{opencode:?}");
        assert!(
            !opencode.iter().any(|a| a.contains("credentials/agy")),
            "{opencode:?}"
        );
        assert!(agy.iter().any(|a| a.contains("credentials/agy")), "{agy:?}");
        assert!(
            !without_harness.iter().any(|a| a.contains("CLAUDE_")
                || a.contains("OPENROUTER")
                || a.contains("OPENCODE")
                || a.contains("credentials/agy")),
            "{without_harness:?}"
        );
    }

    #[test]
    fn log_header_identifies_harness() {
        assert_eq!(header(Harness::Claude), "# orquesta-harness: claude");
        assert_eq!(header(Harness::Opencode), "# orquesta-harness: opencode");
        assert_eq!(header(Harness::Agy), "# orquesta-harness: agy");
        assert_eq!(
            harness_from_header(&format!(
                "{}\n{{\"sessionID\":\"x\"}}",
                header(Harness::Claude)
            )),
            Some(Harness::Claude)
        );
        assert_eq!(
            harness_from_header(&format!("{}\n{{\"event\":\"init\"}}", header(Harness::Agy))),
            Some(Harness::Agy)
        );
        assert_eq!(harness_from_header("{\"sessionID\":\"x\"}"), None);
    }

    #[test]
    fn provider_prefixes_win_over_model_without_slash() {
        assert_eq!(harness_for_model("opencode-lite"), Some(Harness::Opencode));
        assert_eq!(harness_for_model("openrouter"), Some(Harness::Opencode));
        assert_eq!(
            harness_for_model("openrouter/free"),
            Some(Harness::Opencode)
        );
        assert_eq!(harness_for_model("sonnet"), Some(Harness::Claude));
        assert_eq!(
            harness_for_model("agy/gemini-3.8-flash-high"),
            Some(Harness::Agy)
        );
        assert_eq!(harness_for_model("agy"), Some(Harness::Agy));
        assert_eq!(harness_for_model("openai/gpt"), None);
    }
}
