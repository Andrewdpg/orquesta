# Workspaces, worktrees and context

## Workspaces

A workspace is a manifest, not an index of your disk. It lives in `workspace.yaml`. `orquesta workspace init [dir] [--name N] [--yes]` proposes one from the git repos under a folder, and writes it only with `--yes`:

```yaml
name: ACME
projects:
  - id: payments
    name: Payments API
    root: payments
  - id: portal
    name: Collections portal
    root: portal
releases:
  - name: "4.2"
    projects: [payments, portal]
    gates:
      - id: security
        name: Security review
        done: false
```

A project's `root` is relative to the manifest's folder, absolute, or starts with `~/`. A project that does not exist shows its own error and does not break the others. `orquesta workspace [--workspace <dir>] [--json]` reads the manifest and shows the projects, their jobs, what is pending and the releases.

## Context outside the repository

A project's container sees the project and nothing else. In a workspace whose instructions, analyses or notes live outside each repo, say an `AGENTS.md` at the workspace root and a folder of notes next to the repos, you have two options.

To read them, pass `--context <path>` on a job. The path is mounted read-only at the same location. To give every job of a project the same paths, keep a list with `orquesta project context --add <path>` (also `--remove`; with no flags it lists them), or use "Read-only context" in the project's settings page. That list is stored in orquesta's data folder, not in the repo, because a path on this machine does not belong in the code. Each path is checked as `--context` is checked (it must exist and be outside the project), and every step of every job receives it read-only.

A workspace can also declare context for all its projects in `workspace.yaml`:

```yaml
context: [AGENTS.md, ../notes]    # absolute, ~/…, or relative to the workspace folder
```

Every job of every project the workspace declares gets those paths read-only, however the job was started, while the workspace is open. A project that is in two open workspaces gets both lists. A path that does not exist is an error that names it, and a path inside the project is left out, since the project already shows it. The project's settings page lists the workspace's context read-only; to change it, edit the YAML.

Writing is different: you can only write inside the project. `--writes` takes folders of the project and refuses anything else (`… is outside the project`). If a job must write into the notes folder, declare that folder as a project of the workspace, with its own `root`, and let a job of that project do the writing. A job that reads it links to that one with `--part-of`.

## Services on your machine

For an agent, `localhost` is the container itself, not your machine. Whatever a task needs running, such as a database or an API, goes in `.orquesta/services.yaml` (`image`, `port`, `environment`, `files`). orquesta starts it on the project's network and tells the agent where it is in `ORQUESTA_SERVICE_<NAME>`, as `container:port`.

A service that only exists on your machine, such as an app with your logged-in session or a database behind a VPN, uses `host_port` instead of an image:

```yaml
- {name: app, host_port: 3000}
```

It starts nothing. The agent receives `ORQUESTA_SERVICE_APP=host.docker.internal:3000`, and Docker is told how to resolve that name (`--add-host host.docker.internal:host-gateway`). This opens a path from the container to your machine, so it only works with the version of `services.yaml` you accepted: on the preparation page, or with `orquesta prepare accept --yes`. The app must listen on an address the container can reach, not only on `127.0.0.1`, and some firewalls, `ufw` for one, also need a rule for Docker's bridge.

If you would rather not open that path, take the measurement on your machine and give the result back with `orquesta fix <job> "<what you measured>"`.

## Worktrees

To work on a module without touching the rest, give it a git worktree. Use `orquesta worktree add <branch> [--base <ref>]`, or `orquesta new <job> … --worktree <branch> [--base <ref>]` to create the worktree and the job together. In the UI, "New worktree" on a project's page does the same, and the task box has "In a new worktree (branch)" under Options.

The worktree goes in a sibling folder of the main repo named `<main-folder>-<branch>`, with `/` and other awkward characters turned into `-` (`app` and `feature/x` give `app-feature-x`). A new branch starts at `--base`, by default the main repo's `HEAD`. An existing branch is checked out as it is and `--base` does not apply. The command fails and creates nothing if that folder already exists or the branch is checked out in another worktree.

A worktree is a project of its own, with its own id, state and services. It is added, under the branch's name, to every open workspace that declares the main project, and the UI shows it nested under it. `git` runs on the host only on the main repo; from a worktree, the main repo is reached through the validated `.git` pointer.

## Links that leave the project

Containers only see the project, so a symlink pointing outside it leads nowhere inside them. The usual case is a worktree's `node_modules -> ../app/node_modules`. orquesta looks for such links up to three levels deep. It does not enter `.git` or any folder the project's `.gitignore` ignores, such as `.venv`, though an ignored link itself is still reported.

A run that could write through one of these links stops before it launches, with an error that names the links. That covers baselines and checks, an author with no `writes`, and a `writes` folder that contains the link. Without this, `pnpm install` would fail with "File exists" or write into the other tree. Steps that only read, such as reviews, audits and research, still run.

The project page lists these links and offers two actions, hidden in read-only mode:

- "Replace link with a real folder" deletes the link itself, never its target, and leaves an empty folder for the environment to fill (`pnpm install`). It acts only on a link the scan reports, and waits until the project is free.
- "Allow reading" lets runs that do not write the link read its target, mounted read-only at its own path. You are accepting that link and that exact target. The acceptance lives in orquesta's trust registry (`$ORQUESTA_HOME/trust.json`), outside the project, so a link an agent creates during a run is never mounted until you allow it. A target that contains the project, or lies inside a `.git`, cannot be allowed.
