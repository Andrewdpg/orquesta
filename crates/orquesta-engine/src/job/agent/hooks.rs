//! What the agent reads but cannot touch, and which lives outside the project: `agents.json`, the
//! hooks and the subagent settings (in the project's state), and the job's state folder.

use super::super::prompts::quotes;
use crate::R;
use orquesta_core::JobId;
use orquesta_core::file::write_atomic;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_domain::roles;
use orquesta_env::container::Mounts;
use orquesta_env::harness::{hooks_settings, supports_team};
use orquesta_env::models;
use std::fs;
use std::path::{Path, PathBuf};

/// Hooks and settings: in the project's state (a divergence tmpfs would shadow the job's).
pub(super) fn hooks_dir(root: &Path, id: &str) -> PathBuf {
    orquesta_core::state::from_project_or_local(root, orquesta_core::paths::HOOKS).join(id)
}

/// The catalog's roles for `--agents`. It is rewritten only if it changed: the parallel runs of a
/// divergence read it while the others start.
pub(in crate::job) fn agents(root: &Path, id: &str, harness: Harness) -> R<Option<PathBuf>> {
    // ponytail: passes the whole catalog; with many imported roles, pass only the ones in the plan.
    let catalog: Vec<roles::Role> = orquesta_env::roles::catalog(root)?
        .roles()
        .cloned()
        .collect();
    if !supports_team(harness) || catalog.is_empty() {
        return Ok(None);
    }
    let base = hooks_dir(root, id);
    orquesta_core::io(fs::create_dir_all(&base), &base)?;
    let p = base.join(orquesta_core::paths::AGENTS);
    let json = roles::agents_json(&catalog);
    if orquesta_core::file::read_text(&p).if_exists()?.as_deref() != Some(json.as_str()) {
        write_atomic(&p, &json)?;
    }
    // The host's absolute path is valid inside too: the project is mounted at the same path.
    Ok(Some(
        p.canonicalize().discard(Discard::Accessory).unwrap_or(p),
    ))
}

/// The job's folder (read-only) and the project's hooks, which live outside the project.
pub(super) fn mount_state(
    m: &mut Mounts,
    root: &Path,
    id: &JobId,
    paths: &orquesta_core::paths::OpenJob,
) {
    m.state = Some(paths.dir());
    let hooks = hooks_dir(root, id).canonicalize();
    m.reads.extend(hooks.discard(Discard::Accessory));
}

/// The hook that runs before launching a subagent: it enforces the policy on the model and takes a slot.
const HOOK_PRE: &str = r#"#!/bin/sh
json=$(cat)
{model}exit 0
"#;

/// The close of a call to `Agent`. In a synchronous subagent it arrives after it finished; in an
/// asynchronous one, on launch, with the `agentId`: the slot is freed on `SubagentStop`. So the cap
/// does not depend on the head waiting.
const HOOK_POST: &str = r#"#!/bin/sh
caps=${ORQUESTA_CAPS:-/run/orquesta-caps}
json=$(cat)
id=$(printf '%s' "$json" | jq -r '.tool_use_id // empty')
status=$(printf '%s' "$json" | jq -r '.tool_response.status // empty')
agent=$(printf '%s' "$json" | jq -r '.tool_response.agentId // empty')
if [ "$status" = "completed" ]; then
  for d in "$caps"/slot-*; do
    if [ -f "$d/tool" ] && [ "$(cat "$d/tool")" = "$id" ]; then
      rm -rf "$d"
    fi
  done
  [ -n "$agent" ] && rm -f "$caps/stop-$agent"
elif [ -n "$agent" ]; then
  for d in "$caps"/slot-*; do
    if [ -f "$d/tool" ] && [ "$(cat "$d/tool")" = "$id" ]; then
      printf '%s\n' "$agent" > "$d/agent"
      # A very fast subagent may finish before this Post: the Stop left the mark.
      if [ -f "$caps/stop-$agent" ]; then
        rm -rf "$d"
        rm -f "$caps/stop-$agent"
      fi
    fi
  done
fi
exit 0
"#;

/// The real end of the subagent. It carries `agent_id`, not `tool_use_id`: if the Post has not yet
/// associated the slot, it leaves a mark for the Post to free it when it arrives (the Stop of a
/// synchronous one arrives first).
const HOOK_STOP: &str = r#"#!/bin/sh
caps=${ORQUESTA_CAPS:-/run/orquesta-caps}
json=$(cat)
agent=$(printf '%s' "$json" | jq -r '.agent_id // empty')
[ -z "$agent" ] && exit 0
# The mark goes before looking at the caps: if the Post associates the agentId right now, it will see it and
# release. The other way round left a window in which neither of the two released.
: > "$caps/stop-$agent"
for d in "$caps"/slot-*; do
  if [ -f "$d/agent" ] && [ "$(cat "$d/agent")" = "$agent" ]; then
    rm -rf "$d"
    rm -f "$caps/stop-$agent"
    exit 0
  fi
done
exit 0
"#;

/// The configuration and state of a run's subagents, if the policy limits them.
pub(super) struct Settings {
    pub(super) settings: PathBuf,
    /// Slot state, to mount with write access at `/run/orquesta-caps`.
    pub(super) caps: Option<PathBuf>,
}

/// The hooks and their configuration for `--settings`. `disableAllHooks: false` is explicit: the agent
/// can write its own `~/.claude/settings.json` and turn the hooks off there, and `--settings` wins
/// (tested on 2026-10-18). The cap is a configuration barrier, not a guarantee: the agent runs as
/// the same user and could touch the state if it finds it.
pub(super) fn subagent_settings(
    root: &Path,
    id: &str,
    name: &str,
    harness: Harness,
) -> R<Option<Settings>> {
    if !supports_team(harness) {
        return Ok(None);
    }
    let Some(pol) = models::subagents(root)? else {
        return Ok(None);
    };
    let base = hooks_dir(root, id).join(name);
    orquesta_core::io(fs::create_dir_all(&base), &base)?;
    let d = base
        .canonicalize()
        .discard(Discard::Accessory)
        .unwrap_or(base);
    let hook_command = |p: &Path| format!("sh {}", quotes(&p.display().to_string()));
    let pre = d.join(format!("subagents-{name}.sh"));
    let mut script = String::new();
    if let Some(model) = &pol.model {
        script.push_str(&format!(
            r#"m=$(printf '%s' "$json" | jq -r '.tool_input.model // empty')
if [ -n "$m" ]; then
  echo "orquesta: this project's subagents use {model} (set in {dir}/policy.yaml); do not ask for model ($m)" >&2
  exit 2
fi
"#,
            dir = orquesta_core::paths::DIR
        ));
    }
    if let Some(n) = pol.parallel {
        script.push_str(&format!(
            r#"caps=${{ORQUESTA_CAPS:-/run/orquesta-caps}}
mkdir -p "$caps"
id=$(printf '%s' "$json" | jq -r '.tool_use_id // empty')
if [ -z "$id" ]; then
  echo "orquesta: the subagents hook did not receive tool_use_id" >&2
  exit 2
fi
i=1
while [ "$i" -le {n} ]; do
  d="$caps/slot-$i"
  if mkdir "$d" 2>/dev/null; then
    printf '%s\n' "$id" > "$d/tool"
    exit 0
  fi
  i=$((i + 1))
done
echo "orquesta: there are already {n} subagent(s) running; wait for one to finish" >&2
exit 2
"#
        ));
    }
    let text = HOOK_PRE.replace("{model}", &script);
    write_atomic(&pre, &text)?;
    let mut post_and_stop = None;
    let mut caps = None;
    if pol.parallel.is_some() {
        let t = d.join("caps");
        // A state from a previous run does not count: the process ended and so did its subagents.
        fs::remove_dir_all(&t).ignore(Discard::Cleanup); // ignored: temporary cleanup; the step's error wins
        orquesta_core::io(fs::create_dir_all(&t), &t)?;
        let (post, stop) = (
            d.join(format!("subagents-{name}-post.sh")),
            d.join(format!("subagents-{name}-stop.sh")),
        );
        write_atomic(&post, HOOK_POST)?;
        write_atomic(&stop, HOOK_STOP)?;
        post_and_stop = Some((hook_command(&post), hook_command(&stop)));
        caps = Some(t);
    }
    let settings = hooks_settings(
        &hook_command(&pre),
        post_and_stop
            .as_ref()
            .map(|(a, b)| (a.as_str(), b.as_str())),
    );
    let p = d.join(format!("claude-settings-{name}.json"));
    write_atomic(&p, &settings)?;
    Ok(Some(Settings { settings: p, caps }))
}
