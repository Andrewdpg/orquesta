//! What orquesta knows about OpenCode: its command line, the stream-json it writes, its list of
//! models and its credential.

use super::{
    Credential, HarnessImpl, Models, RunCommand, first_line, note_command, note_file, trim,
    visible_path,
};
use crate::R;
use crate::connection::Login;
use crate::credentials::Origin as CredentialOrigin;
use crate::origin::Origin;
use crate::{container, credentials};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::{Progress, Run, Touches, Trace, TraceEvent};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The key that OpenCode can receive through the environment. Its normal credential lives in `auth.json`.
const OPENROUTER: &str = "OPENROUTER_API_KEY";

pub(super) struct Opencode;

impl HarnessImpl for Opencode {
    fn command(&self, c: &RunCommand) -> R<Command> {
        command(c)
    }

    fn interactive_command(
        &self,
        root: &Path,
        session: &str,
        mounts: &container::Mounts,
        origin: &Origin,
    ) -> R<Command> {
        interactive_command(root, session, mounts, origin)
    }

    /// The last message of a provider `error` event in a stretch of log, if there is one. OpenCode sends
    /// it as `{"type":"error","error":{...}}` and it may still be alive after writing it.
    fn provider_error(&self, log: &str) -> Option<String> {
        let mut text = None;
        for line in log.lines() {
            let Some(e) =
                serde_json::from_str::<serde_json::Value>(line).discard(Discard::NotTheShape)
            else {
                continue;
            };
            if e["type"] != "error" {
                continue;
            }
            if let Some(m) = e["error"]["data"]["message"]
                .as_str()
                .or_else(|| e["error"]["message"].as_str())
                .or_else(|| e["error"]["data"]["responseBody"].as_str())
            {
                text = Some(m.to_string());
            }
        }
        text
    }

    fn read_run(&self, log: &str, err: &str) -> Run {
        read_run(log, err)
    }

    fn progress(&self, log: &str) -> Progress {
        progress(log)
    }

    fn touches(&self, log: &str, root: &Path) -> Touches {
        touches(log, root)
    }

    fn trace(&self, log: &str, root: &Path, max: usize) -> Trace {
        trace(log, root, max)
    }

    fn supports_team(&self) -> bool {
        false
    }

    fn harness_for_model(&self, model: &str) -> Option<Harness> {
        (model.starts_with("opencode") || model.starts_with("openrouter"))
            .then_some(Harness::Opencode)
    }

    fn models(&self) -> Models {
        models()
    }

    fn login(&self) -> R<Login> {
        Ok(Login::ApiKey {
            providers: &["opencode-go", "opencode", "openrouter"],
            path: auth_path()?,
        })
    }

    fn smoke_test(&self) -> &'static str {
        "opencode run ok"
    }

    fn credentials(
        &self,
        c: &mut Command,
        _root: &Path,
        reads: &[PathBuf],
        meter: Option<&str>,
    ) -> R<()> {
        if let Some((k, _)) = openrouter()? {
            c.env(OPENROUTER, k).args(["-e", OPENROUTER]);
        }
        // `opencode-go` does not use OPENROUTER_API_KEY: its credential lives in auth.json. It goes through
        // OPENCODE_AUTH_CONTENT and is not mounted: the mount made docker create `~/.local/share/opencode`
        // as root in a new volume, and opencode could not write there.
        if let Some(content) = credentials::read(&auth_path()?)? {
            c.env("OPENCODE_AUTH_CONTENT", content)
                .args(["-e", "OPENCODE_AUTH_CONTENT"]);
        }
        c.env("OPENCODE_CONFIG_CONTENT", config(reads, meter))
            .args(["-e", "OPENCODE_CONFIG_CONTENT"]);
        Ok(())
    }

    fn declared_credentials(&self) -> Vec<Credential> {
        // Connected if there is an OpenRouter key in the environment or any provider in the
        // `auth.json` of the store (opencode-go does not go through OpenRouter).
        let state = openrouter().and_then(|o| match o {
            Some((_, CredentialOrigin::Environment)) => Ok(Some(CredentialOrigin::Environment)),
            _ => Ok(credentials::read(&auth_path()?)?
                .filter(|t| {
                    serde_json::from_str::<Value>(t)
                        .discard(Discard::SafeSide)
                        .and_then(|v| v.as_object().map(|m| !m.is_empty()))
                        .unwrap_or(false)
                })
                .map(|_| CredentialOrigin::Store)),
        });
        vec![Credential {
            name: "opencode",
            state,
            fix: "opencode",
        }]
    }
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

pub(super) fn read_run(log: &str, err: &str) -> Run {
    let events = log
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).discard(Discard::NotTheShape));
    from_opencode(events, err)
}

fn from_opencode(events: impl Iterator<Item = Value>, err: &str) -> Run {
    let mut c = Run::default();
    let (mut t0, mut t1) = (None, None);
    let mut rejections_in_log = Vec::new();
    for e in events {
        if let Some(s) = e["sessionID"].as_str() {
            c.session = Some(s.into());
        }
        if let Some(t) = e["timestamp"].as_u64() {
            t0.get_or_insert(t);
            t1 = Some(t);
        }
        let p = &e["part"];
        match e["type"].as_str() {
            Some("step_finish") => {
                c.closed = true;
                c.cost_usd += p["cost"].as_f64().unwrap_or(0.0);
            }
            Some("text") => {
                if let Some(t) = p["text"].as_str() {
                    c.final_text = t.into();
                }
            }
            Some("tool_use")
                if p["state"]["error"]
                    .as_str()
                    .is_some_and(|m| m.contains("rejected permission")) =>
            {
                let what = p["state"]["input"]["command"].as_str().unwrap_or("");
                rejections_in_log.push(format!("{}: {what}", p["tool"].as_str().unwrap_or("?")));
            }
            Some("error") => {
                // OpenCode does not send the reason through stderr: it leaves it in the `error` event.
                // Without this the UI said “ver <archivo>.err”, which is often empty.
                let message = e["error"]["data"]["message"]
                    .as_str()
                    .or_else(|| e["error"]["message"].as_str())
                    .or_else(|| e["error"]["data"]["responseBody"].as_str());
                if let Some(m) = message {
                    c.final_text = format!("OpenCode: {m}");
                }
            }
            _ => {}
        }
    }
    if let (Some(a), Some(b)) = (t0, t1) {
        c.seconds = b.saturating_sub(a) / 1000;
    }
    // The same rejection appears in stderr (with the reason) and in the log (without it): stderr is preferred.
    c.rejections = err
        .lines()
        .filter(|l| l.contains("auto-rejecting"))
        .map(|l| strip_ansi(l).trim().to_string())
        .collect();
    if c.rejections.is_empty() {
        c.rejections = rejections_in_log;
    }
    c
}

pub(super) fn progress(log: &str) -> Progress {
    let mut p = Progress::default();
    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        p.events += 1;
        // OpenCode does not wrap the tool in a message: it puts it as its own event.
        if e["type"] == "tool_use" {
            p.tools += 1;
        }
        // The failure of a tool comes in its `state.error`, not as an error event.
        let failure = !e["part"]["state"]["error"].is_null();
        if e["is_error"].as_bool() == Some(true) || e["type"] == "error" || failure {
            p.errors += 1;
        }
        if let Some(t) = e["type"].as_str() {
            p.last = t.to_string();
        }
        if e["type"] == "result" {
            p.ready = true;
        }
    }
    p
}

/// The files the agent wrote or edited and the shell commands it ran. OpenCode puts them in their own
/// event with `part.tool`; reads do not count.
pub(super) fn touches(log: &str, root: &Path) -> Touches {
    let root = root.canonicalize().discard(Discard::Accessory);
    let mut t = Touches::default();
    for line in log.lines().filter(|l| l.contains("tool_use")) {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        if e["type"] == "tool_use" {
            note_touch(
                &mut t,
                e["part"]["tool"].as_str().unwrap_or(""),
                &e["part"]["state"]["input"],
                root.as_deref(),
            );
        }
    }
    t
}

/// The configuration of OpenCode inside the container: inside, everything is allowed except what changes
/// the repo. Outside the project, only the declared reads; the read-only mount is the barrier.
/// The configuration of OpenCode: the permissions and, with a meter, the `baseURL` of OpenRouter pointing
/// to it (review 11, step 11).
pub(super) fn config(reads: &[PathBuf], meter: Option<&str>) -> String {
    let mut external = serde_json::json!({"*": "deny"});
    for p in reads {
        let p = p
            .canonicalize()
            .discard(Discard::Accessory)
            .unwrap_or_else(|| p.clone());
        // opencode asks for permission by the file's directory, not by the file: a loose file
        // enables its directory. Inside only what is mounted is visible, so it opens nothing more.
        let p = if p.is_file() {
            p.parent().map(Path::to_path_buf).unwrap_or(p)
        } else {
            p
        };
        let p = p.display().to_string();
        external[format!("{p}/*")] = "allow".into();
        external[p] = "allow".into();
    }
    let mut c = serde_json::json!({"permission": {
        "*": "allow",
        "external_directory": external,
        "bash": {"*": "allow", "git push*": "deny", "git commit*": "deny", "git reset*": "deny", "git checkout*": "deny"},
    }});
    if let Some(url) = meter {
        c["provider"] =
            serde_json::json!({"openrouter": {"options": {"baseURL": format!("{url}/v1")}}});
    }
    c.to_string()
}

/// OpenCode's `auth.json`, which stores the credentials of `opencode-go` and `openrouter` when
/// `opencode auth login` is run. The containers do not share the operator's HOME: it has to be passed
/// through the environment, or the providers that do not use `OPENROUTER_API_KEY` fail inside.
/// The opencode `auth.json` in the installation's store: the machine's one is not read.
pub(super) fn auth_path() -> R<PathBuf> {
    Ok(credentials::dir_of("opencode")?.join("auth.json"))
}

/// The OpenRouter key: the environment variable, or the one that `opencode auth login` stored in the store.
// ponytail: does not query the remaining credit (`/api/v1/key` of OpenRouter) because it needs an HTTP
// client, which is not among the dependencies. Add it when running out of credit halts runs.
fn openrouter() -> R<Option<(String, CredentialOrigin)>> {
    if let Some(k) = std::env::var(OPENROUTER)
        .discard(Discard::Accessory)
        .filter(|k| !k.is_empty())
    {
        return Ok(Some((k, CredentialOrigin::Environment)));
    }
    let Some(text) = credentials::read(&auth_path()?)? else {
        return Ok(None);
    };
    let auth: Value = serde_json::from_str(&text)
        .discard(Discard::SafeSide)
        .unwrap_or_default();
    Ok(auth["openrouter"]["key"]
        .as_str()
        .map(|k| (k.to_string(), CredentialOrigin::Store)))
}

pub(super) fn trace(log: &str, root: &Path, max: usize) -> Trace {
    let final_text = read_run(log, "").final_text;
    let mut t = Trace::default();
    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        match e["type"].as_str() {
            Some("text") => {
                let text = e["part"]["text"].as_str().unwrap_or("").trim();
                if !text.is_empty() && text != final_text.trim() {
                    t.total += 1;
                    if t.events.len() < max {
                        t.events.push(TraceEvent::Text { text: text.into() });
                    }
                }
            }
            Some("tool_use") => {
                t.total += 1;
                if t.events.len() < max {
                    let part = &e["part"];
                    let tool = part["tool"].as_str().unwrap_or("tool");
                    t.events.push(TraceEvent::Tool {
                        tool: tool.into(),
                        summary: tool_summary(tool, &part["state"]["input"], Some(root)),
                        state: Some(part["state"]["status"].as_str().unwrap_or("").to_string()),
                        error: Some(!part["state"]["error"].is_null()),
                    });
                }
            }
            _ => {}
        }
    }
    t
}

pub(super) fn command(c: &RunCommand) -> R<Command> {
    let mut command = container::wrap(
        c.root,
        false,
        "opencode",
        c.mounts,
        Some(Harness::Opencode),
        c.origin,
    )?;
    arguments(&mut command, c);
    Ok(command)
}

/// The harness arguments. The prompt does not go here: the caller writes it to the standard input.
fn arguments(c: &mut Command, command: &RunCommand) {
    c.args(["run", "--format", "json", "-m", command.model]);
    if let Some(s) = command.resume_id() {
        c.args(["--session", s]);
    }
    c.stdin(Stdio::piped());
}

pub(super) fn interactive_command(
    root: &Path,
    session: &str,
    m: &container::Mounts,
    origin: &Origin,
) -> R<Command> {
    // The session lives in the container's volume, not in the host.
    let mut c = container::wrap(root, true, "opencode", m, Some(Harness::Opencode), origin)?;
    c.args(["--session", session]);
    Ok(c)
}

pub(super) fn models() -> Models {
    match Command::new("opencode").arg("models").output() {
        Ok(o) if o.status.success() => {
            let mut v: Vec<String> = String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect();
            v.sort();
            v.dedup();
            Models {
                models: v,
                source: "opencode models".into(),
                error: None,
            }
        }
        Ok(o) => Models {
            models: vec![],
            source: "opencode models".into(),
            error: Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        },
        Err(e) => Models {
            models: vec![],
            source: "opencode models".into(),
            error: Some(e.to_string()),
        },
    }
}

pub(super) fn tool_summary(tool: &str, input: &Value, root: Option<&Path>) -> String {
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let file = || {
        text("file_path")
            .or_else(|| text("filePath"))
            .map(|a| visible_path(root, a))
    };
    let summary = match tool {
        "bash" => text("command").map(|c| first_line(c, 240)),
        "read" | "write" | "edit" | "multiedit" | "patch" => file(),
        "glob" => text("pattern").map(|p| format!("pattern `{p}`")),
        "grep" => text("pattern").map(|p| format!("buscar `{p}`")),
        "webfetch" => text("url").map(|u| format!("leer {u}")),
        "websearch" => text("query").map(|q| format!("buscar en la web: {q}")),
        "task" => text("description").map(|d| format!("delegate: {d}")),
        "todowrite" => Some("actualizar la lista de pendientes".into()),
        _ => serde_json::to_string(input)
            .discard(Discard::View)
            .map(|s| trim(&s, 200)),
    };
    summary.unwrap_or_else(|| "sin detalle".into())
}

pub(super) fn note_touch(t: &mut Touches, tool: &str, input: &Value, root: Option<&Path>) {
    let file = ["file_path", "filePath", "notebook_path"]
        .iter()
        .find_map(|k| input.get(*k).and_then(|v| v.as_str()));
    let writes = matches!(tool, "edit" | "write" | "patch" | "multiedit");
    if writes && let Some(a) = file {
        note_file(t, a, root);
    }
    if tool == "bash"
        && let Some(c) = input.get("command").and_then(|v| v.as_str())
    {
        note_command(t, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_opencode_adding_steps_and_prefers_stderr_rejection() {
        let log = r#"{"type":"step_start","timestamp":1000,"sessionID":"ses_a","part":{}}
{"type":"step_finish","timestamp":2000,"sessionID":"ses_a","part":{"cost":1.25}}
{"type":"tool_use","timestamp":2500,"sessionID":"ses_a","part":{"tool":"bash","state":{"error":"The user rejected permission to use this specific tool call.","input":{"command":"git log"}}}}
{"type":"text","timestamp":3000,"sessionID":"ses_a","part":{"text":"done"}}
{"type":"step_finish","timestamp":31000,"sessionID":"ses_a","part":{"cost":0.75}}"#;
        let err = "\x1b[93m\x1b[1m! \x1b[0mpermission requested: external_directory (/x/*); auto-rejecting\n";
        let c = read_run(log, err);
        assert_eq!(c.session.as_deref(), Some("ses_a"));
        assert_eq!(
            (c.cost_usd, c.seconds, c.final_text.as_str()),
            (2.0, 30, "done")
        );
        assert_eq!(
            c.rejections,
            vec!["! permission requested: external_directory (/x/*); auto-rejecting"]
        );
        assert_eq!(read_run(log, "").rejections, vec!["bash: git log"]);

        let error = r#"{"type":"error","sessionID":"ses_a","error":{"name":"APIError","data":{"message":"This API key has expired. Create a new API key.","statusCode":401}}}"#;
        assert!(
            read_run(error, "")
                .final_text
                .contains("API key has expired")
        );
    }

    #[test]
    fn log_without_result_is_still_in_progress() {
        // The second is a loose `tool_use`, as OpenCode writes them; the third is a tool
        // with an error in its `state`.
        let p = crate::harness::progress(
            Harness::Opencode,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"thinking"}]}}
{"type":"tool_use","part":{"tool":"bash"}}
{"type":"tool_use","part":{"tool":"bash","state":{"error":"permission rejected"}}}"#,
        );
        assert_eq!((p.events, p.tools, p.errors), (3, 2, 1));
        assert_eq!((p.last.as_str(), p.ready), ("tool_use", false));
    }

    #[test]
    fn opencode_touches_use_their_names() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let edit_event = serde_json::json!({
            "type": "tool_use",
            "part": { "tool": "edit", "state": { "input": { "filePath": root.join("b.md").to_str().unwrap() } } }
        });
        let run_event = serde_json::json!({
            "type": "tool_use",
            "part": { "tool": "bash", "state": { "input": { "command": "rg -n x" } } }
        });
        let t = crate::harness::touches(
            Harness::Opencode,
            &format!("{edit_event}\n{run_event}"),
            d.path(),
        );
        assert_eq!(t.files, vec!["b.md"]);
        assert_eq!(t.commands, vec!["rg -n x"]);
    }

    #[test]
    fn prompt_does_not_travel_in_args_and_large_one_is_built() {
        let d = tempfile::tempdir().unwrap();
        let prompt = format!("prompt-marker {}", "x".repeat(300 * 1024));
        let mounts = container::Mounts::with(container::Writes::WholeProject);
        let origin = Origin::cli();
        let c = RunCommand {
            root: d.path(),
            model: "m",
            prompt: &prompt,
            resume: None,
            agents: None,
            settings: None,
            mounts: &mounts,
            origin: &origin,
        };
        let mut cmd = Command::new("opencode");
        arguments(&mut cmd, &c);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            !args.iter().any(|a| a.contains("prompt-marker")),
            "the prompt ended up in the arguments: {args:?}"
        );
    }

    #[test]
    fn opencode_can_read_context_and_nothing_else_from_outside() {
        let outside = tempfile::tempdir().unwrap();
        let c = outside.path().canonicalize().unwrap().display().to_string();
        let v: serde_json::Value =
            serde_json::from_str(&config(&[outside.path().to_path_buf()], None)).unwrap();
        let e = &v["permission"]["external_directory"];
        assert_eq!(e["*"], "deny");
        assert_eq!(e[&c], "allow");
        assert_eq!(e[format!("{c}/*")], "allow");
        let file = outside.path().join("AGENTS.md");
        std::fs::write(&file, "x").unwrap();
        let v: serde_json::Value = serde_json::from_str(&config(&[file], None)).unwrap();
        assert_eq!(
            v["permission"]["external_directory"][format!("{c}/*")],
            "allow"
        );
        let sin: serde_json::Value = serde_json::from_str(&config(&[], None)).unwrap();
        assert_eq!(
            sin["permission"]["external_directory"],
            serde_json::json!({"*": "deny"})
        );
    }

    #[test]
    fn provider_error_comes_from_event_not_text() {
        let log = r#"{"type":"step_start"}
{"type":"error","error":{"name":"APIError","data":{"message":"This API key has expired."}}}
{"type":"text","part":{"text":"continuing"}}"#;
        assert_eq!(
            Opencode.provider_error(log).as_deref(),
            Some("This API key has expired.")
        );
        assert_eq!(Opencode.provider_error("{\"type\":\"text\"}"), None);
    }
}
