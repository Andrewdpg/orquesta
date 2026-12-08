# Project files, baselines and journeys

## What orquesta keeps in a project

```
.orquesta/
  project.yaml        the project's identity (id; `orquesta project id`, `orquesta project copy`)
  baselines.yaml      environment, checks, guidelines, attempts
  services.yaml       auxiliary services (name, image, command, port, environment, files, restore) and host ports (name, host_port)
  policy.yaml         model policy and `subagents: {model, parallel}`
  Dockerfile          the project's toolchain (otherwise the base image is used)
  image/              files the Dockerfile may COPY (the build context)
  roles/  templates/  diagrams.yaml
  chains/  intents/   journey and intent templates
  jobs/<id>/          one folder per job: state.json, combination.yaml, runs, reviews
  approvals.jsonl     every approval and rejection
```

A repository you cloned can bring its own `Dockerfile`, `services.yaml` and `image/`. orquesta does not use them until you accept that exact version, because the Dockerfile runs with network access at build time and `services.yaml` can expose host ports and variables. See [security](security.md).

`orquesta prepare propose` has an agent propose the Dockerfile, services and baselines. `prepare test` tests the proposal, and `prepare accept --yes` accepts what is on disk (without `--yes` it only shows it). When you save a proposal, orquesta first builds its Dockerfile and shows the build output if it fails. If parts of the proposal are invalid or missing, it asks before dropping them. A service file taken from inside the project (a relative `files.from`) is copied outside it, with your confirmation, because the agent can write inside the project.

`orquesta check <job>` runs the job's baselines. `orquesta services up|down|state|restore|recreate` manages the auxiliary services, whose files live outside the project.

## Baselines

```yaml
environment:                       # runs first, in order
  - name: install
    command: pnpm install --frozen-lockfile
    inputs: [pnpm-lock.yaml]       # skipped in a job while the command and these files are unchanged
checks:
  - { name: web-tests, command: pnpm test, paths: [web/] }   # only for jobs whose scope touches web/
guidelines: [CONTRIBUTING.md]
attempts: 3
```

### Known failures

Checks that already fail on the untouched tree are measured once at the start and are not held against the job. For any other known failure, `orquesta accept-base <job> --check <name> [--note ...]` (or the banner on the job page) accepts it for that job only. It is then skipped and shown with who accepted it; `--revoke` judges it again.

### Logs

A check's log keeps its last 200 lines, plus the surefire and Vitest summary lines from what was cut.

### When the project cannot verify

`orquesta new --require-verification` (the "Require verification" box in the new-job form) marks a job that must be verified. If the project declares no checks, or the environment cannot run them, the job pauses after the first step that writes, with the reason, instead of going on to review unverified. Either declare checks in `baselines.yaml`, or run them yourself and give the author the result: `orquesta fix <job> "the failing test and its line"`.

### They run in your tree

`environment` and `checks` run in a container with the project mounted read-write, so `pnpm install` or `mvn` write `node_modules`, `target/` and similar into your own folder (or, through a link, into the folder it points to; see [workspaces](workspaces.md#links-that-leave-the-project)). This is not isolated. Declare `inputs` so they do not run more often than needed.

## Model policy

A project can say which models its jobs use in `.orquesta/policy.yaml`. An unknown key is an error; the `subagents` section can live in the same file.

```yaml
models:
  by_default: sonnet            # shown in the UI; it does not change what a step runs
  allowed: [sonnet, haiku]      # a plan step on another model is marked in the plan review
  require_confirmation: [opus]  # approving a plan with one of these needs an explicit confirmation
  allow_mixing: false           # with false, a plan that mixes models is marked
  by_role:                      # roles: `review`, `fix` and `explore` (the steps that map or research)
    review: {harness: agy, model: strong}   # or just `review: strong`
    fix: cheap
```

Without a `models` section nothing is restricted, except that `opus` always asks for confirmation (`orquesta approve <job> --confirm-models`).

What a step runs is decided in this order:

1. The flags: `--harness` and `--model` on `new`, `review`, `fix`, `continue` and `catch-up`, or the "Agent for this step" selector on the job page.
2. `by_role`, for a review or a fix that did not say.
3. The job's own model.

The steps of an intent (Build, Fix, Investigate, or your own in `.orquesta/intents/`) that say `role: review` or `role: explore` take that role's model when the plan is written, so a template never names a model. A step with no role takes the job's. A `fix` takes the role's model only when it is from the same harness as the author's session, so that it can resume that session. The policy marks and asks; it never rewrites a plan you approved.

## Journeys

Work often goes through the same few jobs: understand the problem, design the change, implement it. A journey template creates them in one go. It is a file in `.orquesta/chains/` named `<name>.yaml`. A project can have as many as it wants, and none unless you write them. A journey is a starting point, not a fixed flow.

Each job names the intent it starts with (`build`, `design`, `fix`, `investigate`, or your own in `.orquesta/intents/`) and, optionally, a `task` and the intent's `options`. It does not redefine steps, so changing an intent changes every journey that uses it.

```yaml
# .orquesta/chains/investigate-then-build.yaml
description: Investigate, then build
jobs:
  - {name: investigation, intent: investigate, task: "What do we need to know to do this? {task}"}
  - {name: implementation, intent: build, options: [tdd]}
```

By default a job starts from the one before it. To branch, use `after`: the names of earlier jobs (several names join branches), or `[]` for none. Jobs that name the same predecessor start in parallel, and each is reviewed and approved on its own.

```yaml
jobs:
  - {name: understand, intent: investigate}
  - {name: contracts, intent: build}
  - {name: front, intent: build, after: [contracts]}
  - {name: back, intent: build, after: [contracts]}
  - {name: payments-service, intent: build, after: [contracts]}
```

The steps inside one job can branch as well, with `depends_on` in the plan. The difference is the boundary: the steps of a job share one approval and one set of changes, while the jobs of a journey are reviewed and approved separately.

```
orquesta chain <template> "<task>" [--name N] [--module M] [--after JOB] [--worktree] [--harness H] [--model M]
```

This, or "New journey" on the project page, creates the jobs `<name>-<job>`, each linked with `part_of` to the jobs it starts from. `{task}` in a job's `task` is replaced by what you wrote, and a job with no `task` gets exactly that text. The name comes from the task unless you pass `--name`. `--module` is only a label that groups the jobs. With `--worktree`, the jobs are created in a new git worktree named after the journey.

Creating a journey launches nothing and costs nothing. Each job is born as an ordinary job with the plan its intent proposes. If a job's intent needs tests (`fix`) and the project declares no checks, that job starts as the intent's fallback, `build`, and the answer says so. After that you approve and run the jobs in order, skip one, edit a plan or add another job, as with any job.

A template that is not valid (a typo in a field, an empty `jobs`, a repeated name, an intent that does not exist or cannot be used) is listed with the reason and the file. If any of the job ids already exist, the whole journey is refused.
