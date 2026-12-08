# Plans, research and linked jobs

## Plans

A job is a list of steps in a YAML file. `new` writes the smallest plan, an author and a review. For anything longer you write the steps and their dependencies yourself, approve the plan, and orquesta runs it.

This example has one agent write the tests before another implements the code:

```yaml
steps:
  - name: instrument
    harness: claude
    model: claude-sonnet-5-5
    session: new
    task: Write the tests for the sum function in src/calc.py.
    writes: [tests/, .orquesta-instrument/]
    instrument: true
  - name: author
    harness: claude
    model: claude-sonnet-5-5
    session: new
    task: Implement the sum function in src/calc.py.
    writes: [src/]
    measures: instrument
    # optional; {files} are the files the step changed, quoted
    mutation: 'set --; for f in {files}; do set -- "$@" -f "$f"; done; cargo mutants "$@"'
```

```
orquesta propose sum @combination.yaml [--module billing]   # validates and saves; runs nothing
orquesta approve sum                       # you can edit .orquesta/jobs/sum/combination.yaml first
orquesta run sum [--json] [--parallel N] [--max-cost USD]
orquesta approve sum                       # when everything ran, approve the job
```

To have an agent write the plan, create the job with `--plan`: `orquesta new sum --plan "Implement the sum with tests"`. The proposal is saved as `combination.proposed.yaml` for you to review and approve. `orquesta edit <job> [@file]` opens the plan in `$EDITOR`, or replaces it with a file.

### Step keys

Every step has a `name`. What else it takes depends on what it does. An unknown key is an error.

| Key | Meaning |
|---|---|
| `harness`, `model`, `session` (`new` or `author`), `task` | The agent that runs the step |
| `role` | A role from the catalog (`orquesta roles available`) |
| `depends_on` | Explicit dependencies. If one step declares it, all must, and a step with none uses `[]` |
| `writes` | Folders (not files) the step may write to; without it, the whole project |
| `produces` | Files the step leaves inside `writes`. They are copied to `.orquesta/` when it finishes and frozen by an approval |
| `context` | Read-only files or folders from outside the project |
| `focus`, `decision` | A review focus; the decision (`Q-n`) a fix applies |
| `approves` | A step for a person: names an earlier step whose output you approve. No agent runs |
| `freezes` | Paths that an approval freezes |
| `before`, `after` | Checks, each with `name`, `command` and `wait` (`pass`, `failure` or `{code: N}`) |
| `shape` | What the step must leave: `free`, `review` or `answer` |
| `instrument`, `measures`, `experiment`, `mutation` | An instrument, and the step that is measured against it |
| `divergence`, `map_divergence` | One run per approach, then a judge (`divergence`) or a join (`map_divergence`) |
| `proposes_map`, `researches` | Merge the map proposals; research an approved map with one agent per area |
| `proposes_structure`, `structure`, `deliverable` | Propose the structure of a deliverable; write a deliverable and check it against an approved structure |

Every plan, whoever wrote it, has to meet these rules. A violation names the rule and the step.

1. An agent step in a fresh session that writes outside `.orquesta*`, or declares no `writes`, must be followed by a review in a fresh session. Divergence steps are exempt: orquesta confines them to their own folder. When you propose a plan by hand, orquesta adds the missing automatic review for you.
2. Every agent step declares `writes`, except divergence steps.
3. A step with `measures` has its instrument before it.
4. A step with `deliverable` has an approved structure before it.
5. If there is a `researches` step, the divergence, the map, its approval and the research come immediately before it, and all of that comes before the deliverable.

The engine also enforces the following. The instrument must measure something: it fails before the author implements and passes after. The author cannot touch the instrument's paths, which are read-only in its container. The mutation command runs only on the files the measured step changed. And once a plan is approved it is frozen: if you edit it, `run` refuses until you approve it again, and the steps before the first changed one are not repeated. Every approval and rejection is appended to `.orquesta/approvals.jsonl`.

### Exit codes

`run` exits with:

| Code | Meaning |
|---|---|
| 0 | Finished |
| 3 | A gate halted it; the evidence is in the error or the JSON |
| 4 | The plan changed since you approved it |
| 5 | It reached an `approves` step and waits for `orquesta approve` |
| 6 | Paused: by you, by the tool-call limit, or after a period with no activity |
| 7 | The environment is missing |
| 8 | A step was cut short by a question |

Any other error uses the code of its class, following `sysexits`: 64 invalid request, 65 conflict with what exists, 66 not found, 69 missing environment, 70 agent or internal failure, 75 project busy, 77 no permission. The full table is in `crates/orquesta/tests/error_table.txt`. Running again resumes where it stopped.

### Divergence

When you are deciding on a mechanism, you may want approaches that actually compete. A step with `divergence` runs one agent per approach, then a judge:

```yaml
  - name: retries
    harness: claude
    model: claude-sonnet-5-5
    session: new
    task: Propose how to handle a payment that fails.
    divergence: [generalize, change-deliverable, eliminate]   # other approaches: opposite, minimal
```

Each approach runs in parallel in a fresh session, writes only to its own folder and cannot see the others. You need at least three distinct approaches. orquesta checks that every proposal has the sections `## Approach`, `## What changes`, `## What it costs` and `## When it fits`, and that the judge answers each pair with `**Difference.**` and `**Verdict.**`, where the verdict is `distinct` or `variants`. If any pair is `variants`, `run` halts with exit code 3 and the decision is yours.

`map_divergence` does the same for a research map, using lenses such as `actors`, `risks` and `dependencies`, with no judge.

### A deliverable with a structure

One step proposes a structure, you approve it, and another step fulfils it. `harness`, `model`, `session` and `task` go on every agent step as usual; they are left out here.

```yaml
  - name: structure
    writes: [.orquesta-structure/]
    proposes_structure: true
  - name: approval
    approves: structure          # run exits with 5 until you approve
  - name: write
    task: Write the payments design.
    structure: structure
    deliverable: docs/payments   # checked against the approved structure when it ends
  - name: review
    writes: [.orquesta-review/]
    shape: review
```

Diagram formats and their validators come from `.orquesta/diagrams.yaml` and from the template the structure names. The author cannot declare them. `orquesta shape <template> <deliverable>` checks a deliverable by hand.

## Research

A research is a map of areas, each investigated by its own agent, and every finding has to quote its source. A map step (`proposes_map`, which follows a `map_divergence`) proposes the areas, you approve the map, and a `researches` step runs one agent per area. If a finding quotes something its source does not say, it goes back to that agent once. If it fails again, the step halts and names the area and the finding. Areas that already passed are not repeated when you retry.

## Scope

A job can carry a scope: the paths it works on, the paths it must not touch, and paths it may only read. Set it when you create the job (`--scope-in`, `--scope-out`, `--scope-context`, each repeatable) or later with `orquesta scope <job> --in … --out … --context …`. An empty scope means no limit.

The scope is part of the job's contract. The plan is validated against it, and every step's prompt states it. When the scope changes after steps have run, each run records the scope it ran under, so you can see which reports predate the change. `orquesta scope-ack <job> --step …` keeps the reports of the listed steps as they are under the new scope, and `orquesta adopt-scope <job> --in … --question Q-n` sets a scope and closes the listed questions as out of scope.

## Review rounds

A round is one finished review. A job may run three of them before orquesta asks a person what to do; past that, `fix`, `review` and the other follow-ups stop. `orquesta rounds <job> --more N [--note why]` releases more rounds (who, when and why are recorded), or you can approve the job with the findings that remain open, which are kept as observations on the job.

## Questions and decisions

An agent can leave open questions in `questions.yaml`, each with a level:

- `short` blocks until you answer.
- `partial` blocks the step that depends on it.
- `free` stays open and blocks nothing.

`orquesta decisions <job>` lists them, and `orquesta decide <job> Q-n` answers one:

```
orquesta decide organisms Q-1 --answer "yes, with an idempotency key"
orquesta decide organisms Q-2 --assumption "retries are idempotent"   # leaves an ASSUMPTION(<job>/Q-2) mark
orquesta decide organisms Q-3 --delegate        # the author decides
orquesta decide organisms Q-4 --research        # an agent researches the answer
orquesta decide organisms Q-5 --out-of-scope    # closes it without an answer
```

Deciding on an approved or closed job reopens it, and the earlier approval stays in the history.

## Linked jobs

A job can be part of other jobs (`--part-of other,other@project`). Linking orders nothing: you decide when each job runs and is approved.

### Context

Every author and reviewer step of the job gets what each origin wrote, mounted read-only at the same path, plus the origin's handoff notes in the prompt. The host never follows a symlink an agent wrote. The job page lists, under "Starts from", the files and notes each origin provides.

### An out-of-date base

Suppose an origin is approved again with a different deliverable after your job took it. The job is then marked "base out of date: <origin>" in `status --json` (`out_of_date`), in the project's job list and on the job page. Nothing runs by itself. You choose:

- *Rework with the new base*: `orquesta catch-up <job>` gives the diff to an agent in a new session, which fixes what it affects.
- *Keep as is*: `orquesta link <job> --part-of <origin> --keep-base` marks the origin's current approval as seen and runs nothing. A plain `link` to an origin that is already linked does not absorb its changes.

### Two writers in one folder

If you start a writer (`new` without `--plan`, `run`, `resume`, `fix`, `continue` or `catch-up`) while another open job in the same folder has uncommitted changes nobody approved, the request is refused with a 409 that names those jobs. The UI asks you to confirm; on the CLI, pass `--confirm-shared-tree`. While one action runs in a project, a second one is refused outright ("project busy"). A git worktree is its own folder, so two worktrees never share a tree.

## Roles and templates

`orquesta roles available` lists the roles in the system, and `orquesta roles import <role> --reason <why>` copies one into your catalog (add `--project` to put it in `.orquesta/roles/` instead). `orquesta templates extract` makes a deliverable template from a structure, and `orquesta templates confirm` confirms one that was offered. Templates go to your catalog too unless you pass `--project`, which uses `.orquesta/templates/`.
