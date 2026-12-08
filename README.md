# orquesta

An orchestrator for coding agents. It drives harnesses such as Claude Code, OpenCode and Antigravity, each step in its own container, and coordinates several of them on one piece of work: one writes, another reviews in a clean session, a third fixes what the review found, and you approve.

The name is the Spanish word for orchestra. Several players with different parts follow one score, and someone conducts. Here the score is a plan you read and approve before anything runs, the players are agents (they can be different harnesses and models), and you are the conductor. orquesta keeps the order, hands out the parts and stops at the points you decided, instead of leaving that to the agents themselves.

It has a CLI and a web UI, in English and Spanish.

## What it does

- Runs any of the three harnesses, with the model chosen per step and a policy for which models a project may use.
- Sandboxes each step in Docker. The container sees the project and the paths you add, nothing else.
- Turns a task into a plan: steps, dependencies, and human approval gates. An approved plan is frozen.
- Reviews with a fresh context. A finding without evidence is sent back, and the agent that fixes has to check each finding before applying it.
- Supports test-first work (with optional mutation testing), competing proposals compared by a judge, and research where every finding quotes its source.
- Lets agents ask questions and waits for you when it matters.
- Uses the project's own checks (tests, lint) as gates, with caps on cost, tool calls and review rounds.
- Chains jobs into journeys (investigate, design, build), tracks dependencies between them, and handles several projects and git worktrees from a workspace.

## Install

You need Docker (working without `sudo`), Rust 1.89 or later and Node 22. Linux is the only tested platform.

```
git clone <this repository> && cd orquesta
./install.sh
```

`install.sh` builds the UI, which the server embeds, and runs `cargo install --path crates/orquesta --locked`. The first run builds the `orquesta-agents` image, which takes a few minutes.

## First job

```
orquesta providers connect claude        # sign in once
cd your-project                          # any folder, git or not
orquesta new fix-login --harness claude --model claude-sonnet-5-5 "Fix the login redirect"
orquesta approve fix-login               # after looking at `orquesta changes fix-login`
orquesta ui                              # the same, in the browser
```

`new` runs the author and an automatic review, then prints the cost, the files touched and the agent's last message. The changes are in your working tree. `orquesta --help` lists the other commands.

## Documentation

- [Getting started](docs/getting-started.md)
- [Plans, research and linked jobs](docs/plans-and-jobs.md)
- [Project files, baselines, model policy and journeys](docs/project-files.md)
- [Workspaces, worktrees and context outside the repo](docs/workspaces.md)
- [The web UI](docs/ui.md)
- [Server, API and configuration](docs/server-and-api.md)
- [Security model and known limitations](docs/security.md), worth reading before you point it at code you do not trust

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Agents working on this repository should read [AGENTS.md](AGENTS.md). Vulnerabilities: [SECURITY.md](SECURITY.md).

## License

MIT, see [LICENSE](LICENSE).
