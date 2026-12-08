//! What orquesta knows about Antigravity CLI (agy): its command line, the stream-json it writes,
//! its model catalog and its credential.

use super::{
    Credential, HarnessImpl, Models, RunCommand, first_line, note_command, note_file, trim,
    visible_path,
};
use crate::connection::{Login, Oauth};
use crate::origin::Origin;
use crate::{Error, R};
use crate::{container, credentials};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::{Progress, Run, Touches, Trace, TraceEvent};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(super) struct Agy;

impl HarnessImpl for Agy {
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

    fn provider_error(&self, log: &str) -> Option<String> {
        provider_error(log)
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
        (model.starts_with("agy/") || model == "agy").then_some(Harness::Agy)
    }

    fn models(&self) -> Models {
        models()
    }

    fn login(&self) -> R<Login> {
        // Without a token, agy prints the link and waits for the code (60 s); with the token, it runs
        // the `ok`, which serves as the test. It is mounted as in a run: all of the store's `~/.gemini`.
        Ok(Login::Oauth(Oauth {
            command: "agy -p ok",
            mounts: vec![
                (credentials_dir()?, "/home/agente/.gemini", false),
                (binary_path()?, "/usr/local/bin/agy", true),
            ],
            token: None,
        }))
    }

    fn smoke_test(&self) -> &'static str {
        "agy -p ok"
    }

    fn credentials(
        &self,
        c: &mut Command,
        _root: &Path,
        _reads: &[PathBuf],
        _meter: Option<&str>,
    ) -> R<()> {
        credentials(c)
    }

    fn declared_credentials(&self) -> Vec<Credential> {
        let state = token_path().map(|p| {
            if p.is_file() {
                Some(credentials::Origin::Store)
            } else {
                None
            }
        });
        vec![Credential {
            name: "agy",
            state,
            fix: "agy",
        }]
    }

    fn prepare_prompt<'a>(&self, prompt: &'a str) -> Cow<'a, [u8]> {
        prepare_prompt(prompt)
    }
}

pub(super) fn credentials_dir() -> R<PathBuf> {
    credentials::dir_of("agy")
}

pub(super) fn token_path() -> R<PathBuf> {
    Ok(credentials_dir()?.join("antigravity-cli/antigravity-oauth-token"))
}

pub(super) fn binary_path() -> R<PathBuf> {
    let local = crate::home::home()?.join(".local/bin/agy");
    if local.is_file() {
        return Ok(local);
    }
    let usr = PathBuf::from("/usr/local/bin/agy");
    if usr.is_file() {
        return Ok(usr);
    }
    Ok(local)
}

#[derive(Serialize, Deserialize)]
struct PromptEvent<'a> {
    event: &'static str,
    message: PromptMessage<'a>,
}

#[derive(Serialize, Deserialize)]
struct PromptMessage<'a> {
    content: &'a str,
}

pub(super) fn prepare_prompt(prompt: &str) -> Cow<'_, [u8]> {
    let event = PromptEvent {
        event: "user",
        message: PromptMessage { content: prompt },
    };
    let mut v = serde_json::to_vec(&event)
        .discard(Discard::Accessory)
        .unwrap_or_else(|| prompt.as_bytes().to_vec());
    v.push(b'\n');
    Cow::Owned(v)
}

pub(super) fn command(c: &RunCommand) -> R<Command> {
    let token = token_path()?;
    if !token.is_file() {
        return Err(Error::MissingAgyCredential { path: token });
    }
    let md = fs::metadata(&token).map_err(|source| {
        Error::Core(orquesta_core::Error::Io {
            path: token.clone(),
            source,
        })
    })?;
    crate::credentials::require_private(&token, &md)?;

    let mut cmd = container::wrap(c.root, false, "agy", c.mounts, Some(Harness::Agy), c.origin)?;
    arguments(&mut cmd, c);
    Ok(cmd)
}

fn arguments(c: &mut Command, command: &RunCommand) {
    let model = command.model.strip_prefix("agy/").unwrap_or(command.model);
    c.args([
        "-p=",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--dangerously-skip-permissions",
        "--model",
        model,
    ]);
    if let Some(s) = command.resume_id() {
        c.args(["--conversation", s]);
    }
    c.stdin(Stdio::piped());
}

pub(super) fn interactive_command(
    root: &Path,
    session: &str,
    m: &container::Mounts,
    origin: &Origin,
) -> R<Command> {
    let mut c = container::wrap(root, true, "agy", m, Some(Harness::Agy), origin)?;
    c.args(["--conversation", session]);
    Ok(c)
}

pub(super) fn credentials(c: &mut Command) -> R<()> {
    let bin = binary_path()?;
    let dir = credentials_dir()?;
    c.args([
        "-v",
        &format!("{}:/usr/local/bin/agy:ro", bin.display()),
        "-v",
        // ponytail: the containers in parallel share this `~/.gemini`. When agy refreshes the token it
        // rewrites it; two refreshes at once leave valid tokens (Google does not rotate the refresh
        // token) and the last one wins. Copy per container with a lock if a token breaks from a
        // half-finished write, or if a harness whose provider rotates the refresh token shows up.
        // It is mounted like all of `~/.gemini`: if only `antigravity-cli` were mounted, docker would
        // create `.gemini` as root and agy could not write its `config/`. The conversations stay here
        // and `--conversation` can resume from another container.
        &format!("{}:/home/agente/.gemini", dir.display()),
    ]);
    Ok(())
}

pub(super) fn read_run(log: &str, err: &str) -> Run {
    let mut c = Run::default();
    let mut deltas_head = String::new();

    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        match e["event"].as_str() {
            Some("init") => {
                if let Some(id) = e["conversation_id"].as_str().filter(|s| !s.is_empty()) {
                    c.session = Some(id.to_string());
                }
            }
            Some("step_update") => {
                let update = &e["step_update"];
                if let Some(id) = update["conversation_id"].as_str().filter(|s| !s.is_empty()) {
                    c.session = Some(id.to_string());
                }
                if update["step_type"] == "agent_response"
                    && let Some(delta) = update["text_delta"].as_str()
                {
                    deltas_head.push_str(delta);
                }
            }
            Some("result") => {
                let res = &e["result"];
                c.closed = true;
                if let Some(id) = res["conversation_id"].as_str().filter(|s| !s.is_empty()) {
                    c.session = Some(id.to_string());
                }
                if let Some(dur) = res["duration_seconds"].as_f64() {
                    c.seconds = dur.round() as u64;
                }
                if let Some(resp) = res["response"].as_str().filter(|s| !s.is_empty()) {
                    c.final_text = resp.to_string();
                } else if let Some(err_msg) = res["error"].as_str().filter(|s| !s.is_empty()) {
                    c.final_text = err_msg.to_string();
                }
            }
            _ => {}
        }
    }

    if c.final_text.is_empty() {
        if !deltas_head.is_empty() {
            c.final_text = deltas_head;
        } else if !err.trim().is_empty() {
            c.final_text = err.trim().to_string();
        }
    }
    c
}

pub(super) fn provider_error(log: &str) -> Option<String> {
    let mut err = None;
    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        if e["event"] == "result" && e["result"]["status"] == "ERROR" {
            if let Some(msg) = e["result"]["error"].as_str().filter(|s| !s.is_empty()) {
                err = Some(msg.to_string());
            }
        } else if e["event"] == "error"
            && let Some(msg) = e["error"]["message"]
                .as_str()
                .or_else(|| e["error"].as_str())
        {
            err = Some(msg.to_string());
        }
    }
    err
}

pub(super) fn progress(log: &str) -> Progress {
    let mut p = Progress::default();
    let mut last_tool_step: Option<i64> = None;

    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        p.events += 1;
        if let Some(kind) = e["event"].as_str() {
            p.last = kind.to_string();
        }
        match e["event"].as_str() {
            Some("step_update") => {
                let update = &e["step_update"];
                if update["step_type"] == "tool" {
                    let idx = update["step_index"].as_i64();
                    if idx != last_tool_step {
                        p.tools += 1;
                        last_tool_step = idx;
                    }
                }
                if update["state"] == "ERROR" || !update["error"].is_null() {
                    p.errors += 1;
                }
            }
            Some("result") => {
                p.ready = true;
                if e["result"]["status"] != "SUCCESS" || !e["result"]["error"].is_null() {
                    p.errors += 1;
                }
            }
            Some("error") => {
                p.errors += 1;
            }
            _ => {}
        }
    }
    p
}

pub(super) fn touches(log: &str, root: &Path) -> Touches {
    let root = root.canonicalize().discard(Discard::Accessory);
    let mut t = Touches::default();

    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        if e["event"] == "step_update" && e["step_update"]["step_type"] == "tool" {
            let update = &e["step_update"];
            let tool = update["tool_name"]
                .as_str()
                .or_else(|| update["tool_info"]["name"].as_str())
                .unwrap_or("");
            let params = &update["tool_info"]["parameters"];
            note_touch(&mut t, tool, params, root.as_deref());
        }
    }
    t
}

pub(super) fn note_touch(t: &mut Touches, tool: &str, params: &Value, root: Option<&Path>) {
    let file = [
        "TargetFile",
        "target_file",
        "FilePath",
        "filePath",
        "file_path",
        "Path",
        "path",
        "file",
        "File",
    ]
    .iter()
    .find_map(|k| params.get(*k).and_then(|v| v.as_str()));

    let writes = matches!(
        tool,
        "write_to_file"
            | "write_file"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "sed_file"
            | "str_replace_editor"
            | "edit_file"
    );
    if writes && let Some(a) = file {
        note_file(t, a, root);
    }
    if tool == "run_command"
        && let Some(c) = params
            .get("CommandLine")
            .or_else(|| params.get("command"))
            .and_then(|v| v.as_str())
    {
        note_command(t, c);
    }
}

pub(super) fn trace(log: &str, root: &Path, max: usize) -> Trace {
    let mut t = Trace::default();

    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        if e["event"] == "step_update" {
            let update = &e["step_update"];
            if update["step_type"] == "tool" && update["state"] == "DONE" {
                t.total += 1;
                if t.events.len() < max {
                    let tool = update["tool_name"]
                        .as_str()
                        .or_else(|| update["tool_info"]["name"].as_str())
                        .unwrap_or("tool");
                    let params = &update["tool_info"]["parameters"];
                    let state = update["state"].as_str().map(String::from);
                    let error = Some(!update["error"].is_null() || update["state"] == "ERROR");
                    t.events.push(TraceEvent::Tool {
                        tool: tool.into(),
                        summary: tool_summary(tool, params, Some(root)),
                        state,
                        error,
                    });
                }
            }
        }
    }
    t
}

pub(super) fn tool_summary(tool: &str, params: &Value, root: Option<&Path>) -> String {
    let text = |k: &str| params.get(k).and_then(Value::as_str);
    let file = || {
        [
            "TargetFile",
            "target_file",
            "FilePath",
            "filePath",
            "file_path",
            "Path",
            "path",
            "file",
            "File",
        ]
        .iter()
        .find_map(|k| text(k))
        .map(|a| visible_path(root, a))
    };
    let summary = match tool {
        "run_command" => text("CommandLine")
            .or_else(|| text("command"))
            .map(|c| first_line(c, 240)),
        "write_to_file"
        | "write_file"
        | "replace_file_content"
        | "multi_replace_file_content"
        | "sed_file"
        | "edit_file" => file(),
        "grep_search" => text("query")
            .or_else(|| text("Query"))
            .map(|q| format!("buscar `{q}`")),
        "find_by_name" => text("pattern")
            .or_else(|| text("Pattern"))
            .map(|p| format!("pattern `{p}`")),
        "view_file" => file().map(|a| format!("leer {a}")),
        _ => serde_json::to_string(params)
            .discard(Discard::View)
            .map(|s| trim(&s, 200)),
    };
    summary.unwrap_or_else(|| "sin detalle".into())
}

pub(super) fn models() -> Models {
    let fallback = agy_fallback();
    let cmd = if let Some(bin) = binary_path().discard(Discard::Accessory) {
        Command::new(bin)
    } else {
        Command::new("agy")
    };
    let mut cmd = cmd;
    cmd.arg("models");
    // The provider's catalog is accessory: if `agy models` does not run, the fallback one is used.
    match cmd.output().discard(Discard::Accessory) {
        Some(o) if o.status.success() => {
            let mut v = Vec::new();
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                let clean = super::strip_ansi(line);
                let clean = clean.trim();
                if clean.is_empty()
                    || clean.starts_with('⠋')
                    || clean.starts_with('⠙')
                    || clean.contains("Fetching available models")
                {
                    continue;
                }
                if let Some(id) = clean.split_whitespace().next()
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
                {
                    v.push(format!("agy/{id}"));
                }
            }
            v.sort();
            v.dedup();
            if !v.is_empty() {
                return Models {
                    models: v,
                    source: "agy models".into(),
                    error: None,
                };
            }
        }
        _ => {}
    }
    Models {
        models: fallback,
        source: "fallback".into(),
        error: None,
    }
}

fn agy_fallback() -> Vec<String> {
    [
        "agy/gemini-3.8-flash-high",
        "agy/gemini-3.8-flash-medium",
        "agy/gemini-3.8-flash-low",
        "agy/claude-sonnet-4-6",
        "agy/claude-opus-4-6-thinking",
        "agy/gpt-oss-120b-medium",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const FIXTURE_LOG: &str = include_str!("fixtures/log-edits-file.jsonl");

    #[test]
    fn session_read_final_text_and_seconds_of_real_fixture() {
        let c = read_run(FIXTURE_LOG, "");
        assert_eq!(
            c.session.as_deref(),
            Some("d2fe0cd3-46ea-41c0-a606-e9233802ac20")
        );
        assert!(c.closed);
        assert_eq!(c.seconds, 9);
        assert_eq!(c.cost_usd, 0.0);
        assert!(c.session_cost.is_none());
        assert!(!c.accumulated_cost);
        assert!(
            c.final_text
                .contains("Se agregó la línea `chau` al final de [a.txt]")
        );
    }

    #[test]
    fn progress_of_real_fixture() {
        let p = progress(FIXTURE_LOG);
        assert_eq!(p.events, 10);
        assert_eq!(p.tools, 1);
        assert_eq!(p.errors, 0);
        assert_eq!(p.last, "result");
        assert!(p.ready);
    }

    #[test]
    fn touches_of_real_fixture() {
        let d = tempfile::tempdir().unwrap();
        let t = touches(FIXTURE_LOG, d.path());
        assert_eq!(t.commands, vec!["echo \"chau\" >> a.txt && cat a.txt"]);
        assert!(t.files.is_empty());
    }

    #[test]
    fn touches_with_file_tools() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let log = format!(
            "{}\n{}\n",
            serde_json::json!({
                "event": "step_update",
                "step_update": {
                    "step_index": 1,
                    "state": "DONE",
                    "step_type": "tool",
                    "tool_name": "write_to_file",
                    "tool_info": {
                        "name": "write_to_file",
                        "parameters": {
                            "TargetFile": root.join("hola.txt").to_str().unwrap()
                        }
                    }
                }
            }),
            serde_json::json!({
                "event": "step_update",
                "step_update": {
                    "step_index": 2,
                    "state": "DONE",
                    "step_type": "tool",
                    "tool_name": "replace_file_content",
                    "tool_info": {
                        "name": "replace_file_content",
                        "parameters": {
                            "FilePath": root.join("chau.txt").to_str().unwrap()
                        }
                    }
                }
            })
        );
        let t = touches(&log, d.path());
        assert_eq!(t.files, vec!["hola.txt", "chau.txt"]);
    }

    #[test]
    fn trace_with_tool() {
        let d = tempfile::tempdir().unwrap();
        let tr = trace(FIXTURE_LOG, d.path(), 10);
        assert_eq!(tr.total, 1);
        assert_eq!(tr.events.len(), 1);
        match &tr.events[0] {
            TraceEvent::Tool {
                tool,
                summary,
                state,
                error,
            } => {
                assert_eq!(tool, "run_command");
                assert_eq!(summary, "echo \"chau\" >> a.txt && cat a.txt");
                assert_eq!(state.as_deref(), Some("DONE"));
                assert_eq!(*error, Some(false));
            }
            _ => panic!("expected a tool"),
        }
    }

    #[test]
    fn provider_error_comes_from_result() {
        let log = r#"{"event":"result","result":{"conversation_id":"","status":"ERROR","response":"","error":"invalid model selection (--model \"nonexistent-model\"): not recognized","duration_seconds":0,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0,"thinking_tokens":0,"cache_read_tokens":0,"total_tokens":0},"finished_reason":"error"}}"#;
        assert_eq!(
            provider_error(log).as_deref(),
            Some("invalid model selection (--model \"nonexistent-model\"): not recognized")
        );
        let c = read_run(log, "");
        assert_eq!(
            c.final_text,
            "invalid model selection (--model \"nonexistent-model\"): not recognized"
        );
        assert_eq!(provider_error(FIXTURE_LOG), None);
    }

    #[test]
    fn prompt_does_not_travel_in_args_and_is_serialized_to_ndjson() {
        let d = tempfile::tempdir().unwrap();
        let prompt = "Hello, add chau to a.txt\nsecond line";
        let mounts = container::Mounts::with(container::Writes::WholeProject);
        let origin = Origin::cli();
        let c = RunCommand {
            root: d.path(),
            model: "agy/gemini-3.8-flash-high",
            prompt,
            resume: Some("session-123"),
            agents: None,
            settings: None,
            mounts: &mounts,
            origin: &origin,
        };
        let mut cmd = Command::new("agy");
        arguments(&mut cmd, &c);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            !args.iter().any(|a| a.contains("Hello")),
            "the prompt ended up in the arguments: {args:?}"
        );
        assert_eq!(
            args,
            [
                "-p=",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--dangerously-skip-permissions",
                "--model",
                "gemini-3.8-flash-high",
                "--conversation",
                "session-123"
            ]
        );

        let payload = prepare_prompt(prompt);
        let text = String::from_utf8(payload.into_owned()).unwrap();
        assert!(text.ends_with('\n'), "must be one NDJSON line");
        let v: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(v["event"], "user");
        assert_eq!(v["message"]["content"], prompt);
    }

    #[test]
    fn missing_credential_and_wrong_permissions() {
        let _turn = crate::harness::HOME_ENV
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let home = tempfile::tempdir().unwrap();
        orquesta_core::state::set_thread_home(Some(home.path().join("casa")));
        let previous = std::env::var_os("HOME");
        unsafe { std::env::set_var("HOME", home.path()) };

        let d = tempfile::tempdir().unwrap();
        let mounts = container::Mounts::with(container::Writes::WholeProject);
        let origin = Origin::cli();
        let c = RunCommand {
            root: d.path(),
            model: "agy/gemini-3.8-flash-high",
            prompt: "test",
            resume: None,
            agents: None,
            settings: None,
            mounts: &mounts,
            origin: &origin,
        };

        // 1. Token missing
        let err = command(&c).unwrap_err();
        assert!(
            matches!(err, Error::MissingAgyCredential { .. }),
            "expected MissingAgyCredential, got: {err:?}"
        );

        // 2. Permissions open (644 instead of 600)
        let token_path = crate::credentials::dir_of("agy")
            .unwrap()
            .join("antigravity-cli/antigravity-oauth-token");
        fs::create_dir_all(token_path.parent().unwrap()).unwrap();
        fs::write(&token_path, "fake-token-for-test").unwrap();
        fs::set_permissions(&token_path, fs::Permissions::from_mode(0o644)).unwrap();
        let err = command(&c).unwrap_err();
        assert!(
            matches!(err, Error::CredentialPermissions { .. }),
            "expected CredentialPermissions, got: {err:?}"
        );

        // 3. Permissions 600
        fs::set_permissions(&token_path, fs::Permissions::from_mode(0o600)).unwrap();
        // command() tries container::wrap, which resolves the project image -> docker image inspect.
        // We check that it passed the credential validation (it did not fail with MissingAgyCredential
        // nor CredentialPermissions).
        let res = command(&c);
        match res {
            Ok(_) => {}
            Err(Error::DockerNotRunnable { .. }) => {}
            Err(e) => panic!("failed on credentials: {e:?}"),
        }

        match previous {
            Some(h) => unsafe { std::env::set_var("HOME", h) },
            None => unsafe { std::env::remove_var("HOME") },
        }
    }
}
