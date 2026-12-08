//! What orquesta knows about Claude Code: its command line, the stream-json it writes, its model
//! catalog and its credential.

use super::{
    Credential, HarnessImpl, Models, RunCommand, first_line, note_command, note_file, trim,
    visible_path,
};
use crate::connection::{Login, Oauth};
use crate::origin::Origin;
use crate::{Error, R};
use crate::{container, credentials, models};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::{Progress, Run, Touches, Trace, TraceEvent};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The credential that Claude expects in the container's environment.
const KEY: &str = "CLAUDE_CODE_OAUTH_TOKEN";

/// Consecutive `api_retry` attempts after which a run counts as failed.
const API_RETRIES: u64 = 3;

pub(super) struct Claude;

impl HarnessImpl for Claude {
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

    /// Claude reports most errors in the final `result` event, but when the API fails it keeps the
    /// process alive retrying (`system`/`api_retry`) and never gets there. After a few retries in a
    /// row it is a provider failure, not a hiccup.
    fn provider_error(&self, log: &str) -> Option<String> {
        log.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).discard(Discard::NotTheShape))
            .filter(|e| e["type"] == "system" && e["subtype"] == "api_retry")
            .filter(|e| e["attempt"].as_u64().unwrap_or(0) >= API_RETRIES)
            .map(|e| {
                let why = e["error"].as_str().unwrap_or("unknown");
                format!("Claude kept retrying its API call and gave up waiting (error: {why})")
            })
            .next()
    }

    fn read_run(&self, log: &str, _err: &str) -> Run {
        read_run(log)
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
        true
    }

    fn harness_for_model(&self, model: &str) -> Option<Harness> {
        // Provider prefixes take precedence: an alias without `/` that starts with `opencode` or
        // `openrouter` cannot fall into Claude.
        (!model.contains('/')
            && !model.starts_with("opencode")
            && !model.starts_with("openrouter")
            && !model.starts_with("agy"))
        .then_some(Harness::Claude)
    }

    fn models(&self) -> Models {
        models()
    }

    fn login(&self) -> R<Login> {
        Ok(Login::Oauth(Oauth {
            command: "claude setup-token",
            mounts: vec![],
            token: Some((extract_token, token_path()?)),
        }))
    }

    fn smoke_test(&self) -> &'static str {
        "claude -p ok --max-turns 1"
    }

    fn credentials(
        &self,
        c: &mut Command,
        root: &Path,
        _reads: &[PathBuf],
        meter: Option<&str>,
    ) -> R<()> {
        if let Some((token, _)) = credentials::find(KEY, &token_path()?)? {
            c.env(KEY, token).args(["-e", KEY]);
        }
        // Speaks to the provider through the host's meter (review 11, step 11).
        if let Some(url) = meter {
            c.env("ANTHROPIC_BASE_URL", url)
                .args(["-e", "ANTHROPIC_BASE_URL"]);
        }
        // The subagents' model is Claude's policy: it does not travel to the other harnesses.
        if let Some(model) = models::subagents(root)?.and_then(|s| s.model) {
            c.args(["-e", &format!("CLAUDE_CODE_SUBAGENT_MODEL={model}")]);
        }
        Ok(())
    }

    fn declared_credentials(&self) -> Vec<Credential> {
        vec![Credential {
            name: "claude",
            state: token_path()
                .and_then(|r| credentials::find(KEY, &r))
                .map(|c| c.map(|(_, origin)| origin)),
            fix: "claude",
        }]
    }
}

// Inside the container there is no allowlist: every allowlist left the agent without data (eval and
// first real use). The real barrier is the read-only `.git`; this list is the second one, because it
// works by prefix.
const FORBIDDEN: &[&str] = &[
    "Bash(git push:*)",
    "Bash(git commit:*)",
    "Bash(git checkout:*)",
    "Bash(git switch:*)",
    "Bash(git reset:*)",
    "Bash(git worktree:*)",
    "Bash(git branch -D:*)",
    "Bash(git fetch:*)",
];

pub(super) fn read_run(log: &str) -> Run {
    let events = log
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).discard(Discard::NotTheShape));
    from_claude(events)
}

fn from_claude(events: impl Iterator<Item = Value>) -> Run {
    let mut c = Run {
        accumulated_cost: true,
        ..Run::default()
    };
    // With a team, the last `result` can come back empty and the real notice (e.g. the session limit)
    // arrives as text from the head.
    let mut last_head_text = String::new();
    for e in events {
        if e["type"] == "assistant" && e["parent_tool_use_id"].is_null() {
            for part in e["message"]["content"].as_array().into_iter().flatten() {
                if let Some(t) = part["text"].as_str() {
                    last_head_text = t.to_string();
                }
            }
        }
        if let Some(s) = e["session_id"].as_str() {
            c.session = Some(s.into());
        }
        // With an agent team, the head wakes up with every message from a teammate, and each wake-up
        // brings its `result`: the cost comes accumulated (teammates included) and the duration is that
        // of the turn.
        if e["type"] == "result" {
            c.closed = true;
            let total = e["total_cost_usd"].as_f64().unwrap_or(0.0);
            c.session_cost = Some(c.session_cost.map_or(total, |s| s.max(total)));
            c.seconds += e["duration_ms"].as_u64().unwrap_or(0) / 1000;
            if let Some(t) = e["result"].as_str().filter(|t| !t.is_empty()) {
                c.final_text = t.into();
            }
            for d in e["permission_denials"].as_array().into_iter().flatten() {
                let name = d["tool_name"].as_str().unwrap_or("?");
                // A denied `Task` is a policy hook (the subagents' model or the cap): it is not a tool
                // permission and does not have to ask for `--seen`.
                if name == "Task" {
                    continue;
                }
                let i = &d["tool_input"];
                let what = i["command"]
                    .as_str()
                    .or(i["file_path"].as_str())
                    .unwrap_or("");
                let r = format!("{name}: {what}");
                // It is not known whether each `result` repeats the rejections of the earlier turns.
                if !c.rejections.contains(&r) {
                    c.rejections.push(r);
                }
            }
        }
    }
    if c.final_text.is_empty() {
        c.final_text = last_head_text;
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
        let content = e["message"]["content"].as_array();
        if e["type"] == "assistant" {
            p.tools += content
                .into_iter()
                .flatten()
                .filter(|part| part["type"] == "tool_use")
                .count();
        }
        // A tool's failure comes in its `tool_result`, with `is_error`.
        let failure_in_part = content
            .into_iter()
            .flatten()
            .any(|part| part["is_error"].as_bool() == Some(true));
        if e["is_error"].as_bool() == Some(true) || e["type"] == "error" || failure_in_part {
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

/// The files the agent wrote or edited and the shell commands it ran. Claude puts them in an
/// `assistant` event with `tool_use`; reads do not count.
pub(super) fn touches(log: &str, root: &Path) -> Touches {
    let root = root.canonicalize().discard(Discard::Accessory);
    let mut t = Touches::default();
    for line in log.lines().filter(|l| l.contains("tool_use")) {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        if e["type"] == "assistant" {
            for part in e["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["type"] == "tool_use")
            {
                note_touch(
                    &mut t,
                    part["name"].as_str().unwrap_or(""),
                    &part["input"],
                    root.as_deref(),
                );
            }
        }
    }
    t
}

pub(super) fn trace(log: &str, root: &Path, max: usize) -> Trace {
    let final_text = read_run(log).final_text;
    let mut t = Trace::default();
    for line in log.lines() {
        let Some(e) = serde_json::from_str::<Value>(line).discard(Discard::NotTheShape) else {
            continue;
        };
        if e["type"] != "assistant" {
            continue;
        }
        for part in e["message"]["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("text") => {
                    let text = part["text"].as_str().unwrap_or("").trim();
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
                        let tool = part["name"].as_str().unwrap_or("tool");
                        t.events.push(TraceEvent::Tool {
                            tool: tool.into(),
                            summary: tool_summary(tool, &part["input"], Some(root)),
                            state: None,
                            error: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    t
}

pub(super) fn command(c: &RunCommand) -> R<Command> {
    if credentials::find(KEY, &token_path()?)?.is_none() {
        return Err(Error::MissingClaudeCredential {
            variable: KEY.to_string(),
        });
    }
    let mut command = container::wrap(
        c.root,
        false,
        "claude",
        c.mounts,
        Some(Harness::Claude),
        c.origin,
    )?;
    arguments(&mut command, c);
    Ok(command)
}

/// The harness arguments. The prompt does not go here: the caller writes it to standard input.
fn arguments(c: &mut Command, command: &RunCommand) {
    // No MCP: with the account's token, Claude also connects Gmail, Calendar and Docs.
    c.args([
        "-p",
        "--strict-mcp-config",
        "--permission-mode",
        "bypassPermissions",
    ]);
    c.args([
        "--model",
        command.model,
        "--output-format",
        "stream-json",
        "--verbose",
    ]);
    if let Some(s) = command.resume_id() {
        c.args(["--resume", s]);
    }
    // The catalog's roles: the head can create teammates of those types.
    if let Some(a) = command.agents {
        c.arg("--agents").arg(a);
    }
    if let Some(a) = command.settings {
        c.arg("--settings").arg(a);
    }
    c.arg("--disallowedTools").args(FORBIDDEN);
    c.stdin(Stdio::piped());
}

pub(super) fn interactive_command(
    root: &Path,
    session: &str,
    m: &container::Mounts,
    origin: &Origin,
) -> R<Command> {
    // The session lives in the container's volume, not on the host.
    let mut c = container::wrap(root, true, "claude", m, Some(Harness::Claude), origin)?;
    c.args(["--resume", session]);
    Ok(c)
}

pub(super) fn models() -> Models {
    let home = match crate::home::home() {
        Ok(h) => h,
        Err(e) => {
            return Models {
                models: claude_fallback(),
                source: "fallback".into(),
                error: Some(e.to_string()),
            };
        }
    };
    let dir = home.join(".claude/cache/model-catalog");
    // The cached catalog is incidental: without it the fallback list remains.
    let mut files: Vec<PathBuf> = orquesta_core::file::list(&dir)
        .if_exists()
        .discard(Discard::Accessory)
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort_by_key(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .discard(Discard::Accessory)
    });
    for p in files.into_iter().rev() {
        let Some(text) = orquesta_core::file::read_text(&p).for_view() else {
            continue;
        };
        let Some(v) = serde_json::from_str::<Value>(&text).discard(Discard::Accessory) else {
            continue;
        };
        let Some(models) = v["catalog"]["config"]["models"].as_array() else {
            continue;
        };
        let mut out: Vec<String> = models
            .iter()
            .filter_map(|m| m["id"].as_str().map(String::from))
            .collect();
        out.dedup();
        for alias in ["sonnet", "opus", "haiku"] {
            if !out.iter().any(|m| m == alias) {
                out.push(alias.into());
            }
        }
        if !out.is_empty() {
            return Models {
                models: out,
                source: format!("Claude catalog ({})", p.display()),
                error: None,
            };
        }
    }
    Models {
        models: claude_fallback(),
        source: "fallback".into(),
        error: None,
    }
}

fn claude_fallback() -> Vec<String> {
    [
        orquesta_domain::models::DEFAULT_MODEL,
        "claude-opus-5-5",
        "claude-haiku-5-5",
        "claude-fable-5-1",
        "sonnet",
        "opus",
        "haiku",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// The token that `claude setup-token` prints at the end (`sk-ant-oat01-…`).
fn extract_token(output: &str) -> Option<String> {
    let i = output.find("sk-ant-oat")?;
    let t: String = output[i..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    (t.len() > 40).then_some(t)
}

/// The `claude setup-token` token in the installation's store.
pub(super) fn token_path() -> R<PathBuf> {
    Ok(credentials::dir_of("claude")?.join("token"))
}

pub(super) fn tool_summary(tool: &str, input: &Value, root: Option<&Path>) -> String {
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    let file = || {
        text("file_path")
            .or_else(|| text("filePath"))
            .map(|a| visible_path(root, a))
    };
    let summary = match tool {
        "Bash" => text("command").map(|c| first_line(c, 240)),
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => file(),
        "Glob" => text("pattern").map(|p| format!("pattern `{p}`")),
        "Grep" => text("pattern").map(|p| format!("search `{p}`")),
        "WebFetch" => text("url").map(|u| format!("read {u}")),
        "WebSearch" => text("query").map(|q| format!("web search: {q}")),
        "Task" => text("description").map(|d| format!("delegate: {d}")),
        "TodoWrite" => Some("update the to-do list".into()),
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
    let writes = matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit");
    if writes && let Some(a) = file {
        note_file(t, a, root);
    }
    if tool == "Bash"
        && let Some(c) = input.get("command").and_then(|v| v.as_str())
    {
        note_command(t, c);
    }
}

/// Claude's `--settings` with the subagent hooks: `pre` always; `post` and `stop` only if there are
/// slots left. `disableAllHooks: false` is explicit: the agent can turn the hooks off in its own
/// `~/.claude/settings.json` and `--settings` wins. It is Claude's schema, which is why it lives here.
pub fn hooks_settings(pre: &str, post_and_stop: Option<(&str, &str)>) -> String {
    let mut hooks = serde_json::json!({
        "PreToolUse": [{ "matcher": "Agent", "hooks": [{ "type": "command", "command": pre }] }]
    });
    if let Some((post, stop)) = post_and_stop {
        hooks["PostToolUse"] = serde_json::json!([
            { "matcher": "Agent", "hooks": [{ "type": "command", "command": post }] }
        ]);
        hooks["SubagentStop"] = serde_json::json!([
            { "hooks": [{ "type": "command", "command": stop }] }
        ]);
    }
    serde_json::json!({ "disableAllHooks": false, "hooks": hooks }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_api_retry_is_a_provider_error() {
        let retry = |n: u64| {
            format!(r#"{{"type":"system","subtype":"api_retry","attempt":{n},"error":"unknown"}}"#)
        };
        assert_eq!(Claude.provider_error(&retry(1)), None);
        assert_eq!(Claude.provider_error(&retry(2)), None);
        assert!(
            Claude
                .provider_error(&retry(3))
                .unwrap()
                .contains("unknown")
        );
    }

    #[test]
    fn reads_claude_result_with_its_rejections() {
        let log = r#"{"type":"system","subtype":"init","session_id":"s-1"}
{"type":"result","session_id":"s-1","total_cost_usd":2.5,"duration_ms":61000,"result":"done","permission_denials":[{"tool_name":"Bash","tool_input":{"command":"git -C x branch -a"}}]}"#;
        let c = read_run(log);
        assert_eq!(c.session.as_deref(), Some("s-1"));
        assert_eq!(
            (c.session_cost, c.seconds, c.final_text.as_str()),
            (Some(2.5), 61, "done")
        );
        assert_eq!(c.rejections, vec!["Bash: git -C x branch -a"]);
    }

    #[test]
    fn denied_task_by_policy_hook_is_not_rejected_permission() {
        let log = r#"{"type":"result","session_id":"s","total_cost_usd":0.1,"duration_ms":1000,"result":"done","permission_denials":[{"tool_name":"Task","tool_use_id":"t","tool_input":{"description":"b"}},{"tool_name":"Bash","tool_input":{"command":"rm x"}}]}"#;
        let c = read_run(log);
        assert_eq!(c.rejections, vec!["Bash: rm x"]);
    }

    #[test]
    fn in_team_mode_adds_turns_and_takes_accumulated_cost() {
        let log = r#"{"type":"result","session_id":"s","total_cost_usd":1.0,"duration_ms":22000,"result":"a","permission_denials":[]}
{"type":"result","session_id":"s","total_cost_usd":1.5,"duration_ms":4000,"result":"Should I add the 6?","permission_denials":[]}"#;
        let c = read_run(log);
        assert_eq!(
            (c.session_cost, c.seconds, c.final_text.as_str()),
            (Some(1.5), 26, "Should I add the 6?")
        );
    }

    #[test]
    fn if_results_come_empty_reason_comes_from_last_head_text() {
        // What happened in becas: the session limit arrived as head text and the `result`s were empty.
        let log = r#"{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"I launched the agents."}]}}
{"type":"assistant","parent_tool_use_id":"x","message":{"content":[{"type":"text","text":"text from a teammate"}]}}
{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"You've hit your session limit"}]}}
{"type":"result","session_id":"s","total_cost_usd":5.2,"duration_ms":1000,"result":"","permission_denials":[]}"#;
        assert_eq!(read_run(log).final_text, "You've hit your session limit");
        // If there is a `result` with text, that one takes precedence.
        let ok = r#"{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"thinking"}]}}
{"type":"result","session_id":"s","total_cost_usd":1.0,"duration_ms":1000,"result":"done","permission_denials":[]}
{"type":"result","session_id":"s","total_cost_usd":1.1,"duration_ms":1000,"result":"","permission_denials":[]}"#;
        assert_eq!(read_run(ok).final_text, "done");
    }

    #[test]
    fn progress_counts_tools_errors_and_end() {
        assert_eq!(
            crate::harness::progress(Harness::Claude, ""),
            orquesta_domain::run::Progress::default()
        );
        // Neither a half-written line nor junk discards what could be read.
        let p = crate::harness::progress(Harness::Claude, "not json\n{\"type\":\"system\"");
        assert_eq!(p, orquesta_domain::run::Progress::default());

        let log = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"going"},{"type":"tool_use","name":"Read"},{"type":"tool_use","name":"Bash"}]}}
{"type":"user","message":{"content":[{"type":"tool_result","is_error":true,"content":"failed"}]}}
{"type":"error","error":"was cut off"}
{"type":"result","session_id":"s"}"#;
        let p = crate::harness::progress(Harness::Claude, log);
        assert_eq!((p.events, p.tools, p.errors), (4, 2, 2));
        assert_eq!((p.last.as_str(), p.ready), ("result", true));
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
        let mut cmd = Command::new("claude");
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
    fn claude_touches_are_what_it_wrote_and_ran() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let log = serde_json::json!({
            "type": "assistant",
            "message": { "content": [
                { "type": "tool_use", "name": "Edit", "input": { "file_path": root.join("a.md").to_str().unwrap() } },
                { "type": "tool_use", "name": "Read", "input": { "file_path": root.join("read.md").to_str().unwrap() } },
                { "type": "tool_use", "name": "Bash", "input": { "command": "cargo test\nsecond line" } }
            ]}
        })
        .to_string();
        let t = crate::harness::touches(Harness::Claude, &log, d.path());
        assert_eq!(t.files, vec!["a.md"]);
        assert_eq!(t.commands, vec!["cargo test"]);
    }
}
