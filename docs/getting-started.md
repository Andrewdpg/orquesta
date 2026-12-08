# Getting started

## Requirements

- Docker, usable without `sudo`. Linux is the only tested platform.
- Rust 1.89 or later and Node 22, to build orquesta.
- An account with at least one agent: Claude Code, OpenCode (with an API key) or Antigravity. For Antigravity, `agy` must also be installed on the host, in `~/.local/bin` or `/usr/local/bin`: orquesta mounts that binary into the container.

## Install

Run `./install.sh` from the repository root. It builds the UI, which the server embeds, and installs the binary with `cargo install`. To do it by hand:

```
npm ci --prefix ui && npm run build --prefix ui
cargo install --path crates/orquesta --locked
```

If you skip the UI build, the Rust build stops and tells you to run it.

The first time an agent runs, orquesta builds the `orquesta-agents` image. That takes a few minutes.

## Connect a provider

`orquesta providers connect <harness>` signs in and keeps the credential in orquesta's own store: `~/.local/share/orquesta/credentials/<harness>/`, or the same path under `$XDG_DATA_HOME` or `$ORQUESTA_HOME`, with 700/600 permissions. orquesta never reads the credentials your machine already has (`~/.claude`, opencode's `auth.json`, `~/.gemini`).

Each installation has its own, so a laptop and a server can use different subscriptions. If you do want to reuse an old credential, `orquesta providers import <harness>` copies it into the store; nothing is copied unless you ask.

- `claude` runs `claude setup-token` in a container. Open the link it prints, paste the code, and orquesta keeps the token. It waits up to 120 s for the link and 180 s for you to finish; after that it stops with "login did not finish in time" and you run `connect` again, which gives a new link. A `CLAUDE_CODE_OAUTH_TOKEN` in the environment takes precedence.
- `agy` runs `agy` in a container. Open the link and paste the code within 60 s, which is agy's own limit.
- `opencode`: pass `--provider opencode-go`, `opencode` or `openrouter`, then paste the API key. An `OPENROUTER_API_KEY` in the environment takes precedence.

`orquesta providers test <harness>` checks a credential with a minimal request, and `disconnect` removes it. `orquesta providers` on its own shows what you have and where each credential comes from, without printing any value.

## Defaults

Optional defaults live in `~/.config/orquesta/config.yaml`. An unknown key is an error.

```yaml
harness: claude
model: claude-sonnet-5-5
parallel: 4
max_tools: 600
language: en
```

`new` takes `harness` and `model` from here when you leave out `--harness` and `--model`. Fan-outs use `parallel` unless `--parallel` or `ORQUESTA_PARALLEL` says otherwise. The messages use `--lang` if given, then `language` from this file, then `LANG`, then English.

In a git repository, the first `orquesta new` adds `.orquesta/jobs/` and the `.orquesta-*/` output folders to the clone's `.git/info/exclude` and says so. Your `.gitignore` is not touched. `.orquesta/project.yaml` holds the project's id and stays visible: commit it or exclude it yourself.

## A job, start to finish

Run commands from the project's root.

```
orquesta new organisms --harness claude --model claude-sonnet-5-5 @task.md
```

The task is quoted text, or `@file` to read it from a file. The author agent runs; when it ends, orquesta prints the cost, session, time, the files it touched and its last message. What it wrote is in your working tree, as if you had written it.

Every job is a plan. `new` builds one with the author followed by an automatic review in a fresh session, and runs both. Add steps later with `review`, `fix`, `continue` or `add-step`.

Useful flags of `new`:

| Flag | Meaning |
|---|---|
| `--plan <text\|@file>` | Don't run: an agent proposes a plan and you approve it |
| `--intent <name>` | Don't run: write a proposal from an intent template (`build`, `design`, `fix`, `investigate`, or your own in `.orquesta/intents/`). `fix` needs checks in `.orquesta/baselines.yaml`; without them the job starts as `build` and says so |
| `--option tdd` | An option of the intent (`build` has `tdd`: a failing test first). Repeat the flag or separate with commas |
| `--writes docs,tests` | Mount the project read-only, except those folders |
| `--context /path/plan.md` | Extra read-only files or folders, mounted at the same path |
| `--module <label>` | A free label; the UI groups and filters by it |
| `--part-of id,id@project` | Jobs this one is part of (see [linked jobs](plans-and-jobs.md#linked-jobs)) |
| `--max-cost <usd>` | Cost cap for the whole job |
| `--harness`, `--model` | Which agent runs the step |
| `--worktree <branch>` `[--base <ref>]` | Create the job in a new git worktree (see [worktrees](workspaces.md#worktrees)); `--module` defaults to the branch |

`--max-cost` is checked before each agent starts. If the cost so far has reached the cap, the agent is not launched and the job halts with the reason. A run that is already going can overshoot the cap. agy is a subscription and reports no cost in USD, so the cap cannot stop it. For agy, and for any agent that wanders off, there is also a limit on tool calls per step: after 600 (`ORQUESTA_MAX_TOOLS=N` or `max_tools: N` in the config; `0` turns it off) the step and its container stop and the run exits with 6, a pause. `orquesta resume` continues it.

### Review

```
orquesta review organisms
```

Adds a review step and runs it. A reviewer in a fresh session looks for what the author missed and leaves its report in `.orquesta/jobs/organisms/`. It sees the project read-only and writes into a folder of orquesta's own, mounted over `.orquesta-review/<job>/<step>/`, so the report never lands in your tree; only an empty mount point, owned by you, remains there.

Every finding must give evidence, the consequence, and what it would change. If something is missing, orquesta asks once for a fix, and if that fails too the step does not advance. `--harness` and `--model` let a different agent review. `--focus quality` or `--focus @rubric.md` adds a focus without relaxing the evidence rules.

### Fix

```
orquesta fix organisms
```

Adds a fix step and runs it. An agent in a fresh session gets the review, the author's task and its handoff note. It has to verify each finding before applying it, because the reviewer is sometimes wrong, and it answers every finding with what it applied and what it discarded. If the review leaves a decision open, pass it in the same command: `orquesta fix organisms "decision: ..."` or `--decision Q-3`. To hand the author something you measured yourself, such as a failing test, pass it as the message: `orquesta fix organisms "the test X fails at line 40"`.

### Approve and close

```
orquesta approve organisms
orquesta close organisms
```

`approve` records who approved and when. `close` archives the job; it deletes nothing.

## Following a job

- `orquesta status [--json]` lists every job with its stage, runs, cost, time and rejections. During a fan-out it also shows how many elements are done and how long ago each agent last did something.
- `orquesta pending [--json]` shows only what is waiting for you: why, what to look at, and what changes if you act.
- `orquesta activity` shows the step that is running: the fan-out, the last event, idle time, and the files and commands each agent touched.
- `orquesta changes <job>` shows what changed in the repositories and is not committed yet.
- `orquesta pause <job> [--reason <text>]` stops launching new agents and waits for the ones already running. What is done stays saved and the run exits with 6. `orquesta resume <job>` continues from there. Anything that already passed its check, such as a research area or a divergence approach, is not repeated.
- `orquesta open <job>` opens the author's session interactively, so you can talk to it before reviewing.
- `orquesta link <job> --part-of id,id@project [--keep-base]` and `orquesta module <job> [label]` change a job's links and label.
