pub(super) mod error;
mod finals;
mod prompts;

pub use prompts::approved_structure;

use super::logs::runs;
use super::prompts::{ANSWER_SHAPE, PROMPT_DELIVERABLE, REVIEW_SHAPE};
use super::read::read_structure;
use super::types::{AgentStep, Deliverable, Shape};
use orquesta_core::JobId;

use crate::R;
use crate::decisions as decisions_engine;
use finals::{Finals, final_instructions};
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::Last;
use orquesta_domain::check::Check;
use orquesta_domain::combination::{Combination, DeclaredShape, Step, StepKind};
use orquesta_domain::structure::Diagrams;
use orquesta_domain::{combination, findings, roles, structure};
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::structure as structure_environment;
use prompts::{
    build_structure_prompt, initial_prompt, kind_prompt, measurement_settings, review_extras,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// An author step that only writes its report (`.orquesta-*` or nothing): its doubts are findings in
/// the report. It gets no questions channel and cannot grow the plan, so it can neither cut itself with
/// a `short` question nor add steps nobody approved.
pub(super) fn is_report_only(p: &Step) -> bool {
    p.is_authoring() && !crate::job::read::is_writer(p)
}

/// Whether the step has a questions channel: an author that also writes, or a reviewer.
pub(super) fn asks_questions(p: &Step) -> bool {
    (p.is_authoring() && !is_report_only(p)) || p.shape == DeclaredShape::Review
}

/// What the author said it had done: the last final text of one of its runs.
fn author_summary(root: &Path, id: &JobId, c: &Combination, name: &str) -> Option<String> {
    runs(root, id).into_iter().rev().find_map(|(log, run)| {
        // `runs` returns the name without `.jsonl`; `log_owner` expects it with the extension.
        let (i, _) = super::logs::log_owner(&format!("{log}.jsonl"), c.steps())?;
        (c.steps()[i].name == name && !run.final_text.is_empty()).then_some(run.final_text)
    })
}

/// Whether `to` is among the transitive dependencies of `from`.
fn reaches(deps: &BTreeMap<String, Vec<String>>, from: &str, to: &str) -> bool {
    if from == to {
        return true;
    }
    let mut seen = Vec::new();
    let mut stack = deps.get(from).cloned().unwrap_or_default();
    while let Some(n) = stack.pop() {
        if n == to {
            return true;
        }
        if seen.contains(&n) {
            continue;
        }
        seen.push(n.clone());
        if let Some(ds) = deps.get(&n) {
            stack.extend(ds.iter().cloned());
        }
    }
    false
}

/// Step `i` of the combination, with its pieces. The role is context: its body goes before the task.
pub(super) fn assemble_step<'a>(
    root: &Path,
    id: &JobId,
    c: &'a Combination,
    i: usize,
    author_session: &str,
    last_baselines: Option<&Last>,
    catalog: &[roles::Role],
) -> R<AgentStep<'a>> {
    let p = &c.steps()[i];
    let agent = p
        .agent()
        .ok_or_else(|| crate::job::assemble::error::Error::StepRunsNoAgent {
            step: p.name.clone(),
        })?;
    let (harness, model) = (agent.harness, agent.model.as_str());
    // The role and the session are validated before reading the context, as in the previous run: if a
    // step has two problems at once, the message reported does not change.
    let (mut prompt, resume) = initial_prompt(root, id, c, i, author_session, agent, catalog)?;
    // A session being resumed already has its context: only a new one receives it.
    if resume.is_none() {
        prompt.push_str(&orquesta_env::context::section_for(root, &agent.task));
    }
    // The scope goes to every step, also to a resumed session: it may have changed since.
    let scope = super::read::load(root, id)?.scope;
    prompt.push_str(&super::prompts::scope_instructions(&scope));
    let mut ctx = CtxPrompt::read(root, id, c, i, last_baselines)?;
    let (before_map, after_map) = review_extras(&ctx, p)?;
    let is_map = matches!(p.kind, StepKind::ProposesMap { .. });
    if is_map {
        prompt.push_str(&before_map);
    }
    prompt.push_str(&kind_prompt(&ctx, p)?);
    if !is_map {
        prompt.push_str(&before_map);
    }
    prompt.push_str(&after_map);
    let (freezes, after, no_mutate) = measurement_settings(&ctx, p)?;
    let shape = step_shape(&ctx, p, &mut prompt)?;
    let deliverable = ctx.deliverable.take();
    let finals = final_instructions(&ctx, p, &mut prompt)?;
    Ok(mount_agent_step(
        &ctx,
        p,
        Assembled {
            harness,
            model,
            prompt,
            resume,
            shape,
            deliverable,
            freezes,
            after,
            no_mutate,
            finals,
            scope_revision: scope.revision,
        },
    ))
}

/// The pieces of a step already assembled, so they are not passed loose to the constructor.
struct Assembled<'a> {
    harness: orquesta_domain::harness::Harness,
    model: &'a str,
    prompt: String,
    resume: Option<String>,
    shape: Shape,
    deliverable: Option<Deliverable>,
    freezes: Vec<PathBuf>,
    after: Vec<Check>,
    no_mutate: Vec<String>,
    finals: Finals,
    scope_revision: u32,
}

/// What is read once per step and shared by the prompt functions.
struct CtxPrompt<'a> {
    root: &'a Path,
    id: &'a JobId,
    c: &'a Combination,
    i: usize,
    last_baselines: Option<&'a Last>,
    operator: Diagrams,
    instrument: Option<combination::Manifest>,
    structure_prompt: Option<String>,
    deliverable_prompt: Option<String>,
    deliverable: Option<Deliverable>,
    decisions: Option<Vec<orquesta_domain::decisions::Decision>>,
}

impl<'a> CtxPrompt<'a> {
    /// Reads from disk everything the step's prompt needs (it is why it is not `new`).
    fn read(
        root: &'a Path,
        id: &'a JobId,
        c: &'a Combination,
        i: usize,
        last_baselines: Option<&'a Last>,
    ) -> R<Self> {
        let p = &c.steps()[i];
        let has_instrument = c.steps()[..i]
            .iter()
            .any(|q| matches!(q.kind, StepKind::Instrument { .. }));
        let measured = p.measurement().and_then(|m| m.measured).is_some();
        let instrument = if has_instrument || measured {
            let saved_entry = Project::new(root).job(id).instrument();
            Some(combination::read_manifest(
                &orquesta_core::file::read_text(&saved_entry).require()?,
            )?)
        } else {
            None
        };
        // The manifest is read before the operator's formats, as before splitting `assemble_step`:
        // if both fail, the visible error is the same.
        let operator = structure_environment::operator(root)?;
        let structure_prompt = match p.structure_file() {
            Some(file) => Some(build_structure_prompt(root, &file, &operator)?),
            None => None,
        };
        let (deliverable_prompt, deliverable) = match p.declared_deliverable() {
            Some((q, path)) => {
                let approved = approved_structure(root, id, q)?;
                let text = orquesta_core::file::read_text(&approved).require()?;
                // The validators are the ones frozen when it was proposed, not today's from the
                // catalog. The person may have edited the structure before approving it: it is read
                // again with the same rules.
                let frozen = Project::new(root).job(id).diagrams(q);
                let diagrams =
                    structure::read_diagrams(&orquesta_core::file::read_text(&frozen).require()?)?;
                let e = read_structure(&text, &diagrams).map_err(|source| {
                    crate::job::error::Error::PlanUnreadable {
                        path: approved.clone(),
                        source: Box::new(source),
                    }
                })?;
                let rel = approved
                    .strip_prefix(root)
                    .discard(Discard::NotTheShape)
                    .unwrap_or(&approved)
                    .display()
                    .to_string();
                let prompt = PROMPT_DELIVERABLE
                    .replace("{structure}", &rel)
                    .replace("{deliverable}", path);
                (
                    Some(prompt),
                    Some(Deliverable {
                        path: PathBuf::from(path),
                        structure: e,
                        diagrams,
                    }),
                )
            }
            None => (None, None),
        };
        let is_author = p.is_authoring();
        let reviewer = p.shape == DeclaredShape::Review;
        let decisions = if is_author || reviewer {
            Some(decisions_engine::current(root, id)?)
        } else {
            None
        };
        Ok(CtxPrompt {
            root,
            id,
            c,
            i,
            last_baselines,
            operator,
            instrument,
            structure_prompt,
            deliverable_prompt,
            deliverable,
            decisions,
        })
    }
}

/// The report folder of a review step: the host's `review-out/<step>` over the project path the plan
/// names for it.
fn review_mount(ctx: &CtxPrompt<'_>, p: &Step) -> Option<(PathBuf, PathBuf)> {
    (p.shape == DeclaredShape::Review)
        .then(|| p.writes.as_deref()?.first())
        .flatten()
        .map(|dir| {
            (
                Project::new(ctx.root).job(ctx.id).review_out(&p.name),
                ctx.root.join(dir.trim_end_matches('/')),
            )
        })
}

/// What a review step still writes in the project: its other declared paths, if any. The report folder
/// is not one of them, because it is mounted from the host.
fn reviewer_writes(p: &Step) -> Option<Vec<String>> {
    (p.shape == DeclaredShape::Review).then(|| {
        p.writes
            .as_deref()
            .unwrap_or_default()
            .iter()
            .skip(1)
            .cloned()
            .collect()
    })
}

fn review_of(q: &Step) -> String {
    format!(
        "{}/review.md",
        q.writes.as_deref().unwrap_or_default()[0].trim_end_matches('/')
    )
}

/// The shape of the output; along the way it adds to the prompt what the shape asks for.
fn step_shape(ctx: &CtxPrompt<'_>, p: &Step, prompt: &mut String) -> R<Shape> {
    let structure_file = p.structure_file();
    let map_file = p.map_file();
    Ok(match p.shape {
        _ if matches!(p.kind, StepKind::Instrument { .. }) => Shape::Manifest {
            file: format!("{}/instrument.yaml", combination::INSTRUMENT_DIR),
        },
        _ if structure_file.is_some() => Shape::Structure {
            file: structure_file.unwrap_or_default(),
            operator: ctx.operator.clone(),
        },
        _ if map_file.is_some() => Shape::Map {
            file: map_file.unwrap_or_default(),
        },
        DeclaredShape::Free => Shape::Free,
        DeclaredShape::Review => {
            prompt.push_str(&format!(
                "\n\n{}",
                REVIEW_SHAPE.replace("{review}", &review_of(p))
            ));
            Shape::ReviewOutcome { file: review_of(p) }
        }
        DeclaredShape::Answer => {
            prompt.push_str(&format!("\n\n{ANSWER_SHAPE}"));
            let deps = ctx.c.graph().dependencies.clone();
            let previous = ctx.c.steps()[..ctx.i]
                .iter()
                .rev()
                .find(|q| q.shape == DeclaredShape::Review && reaches(&deps, &p.name, &q.name))
                .ok_or_else(|| crate::job::assemble::error::Error::AnswerWithoutReview {
                    step: p.name.clone(),
                })?;
            let copy = Project::new(ctx.root).job(ctx.id).review(&previous.name);
            let n = findings::count(&orquesta_core::file::read_text(&copy).require()?).map_err(
                |source| crate::job::assemble::error::Error::FindingsNotCounted {
                    path: copy.clone(),
                    source: Box::new(source.into()),
                },
            )?;
            let review = Project::new(ctx.root).relative(&copy).display().to_string();
            prompt.push_str(&format!("\n\nIts review is in `{review}`."));
            Shape::Answer { findings: n }
        }
    })
}

fn mount_agent_step<'a>(ctx: &CtxPrompt<'_>, p: &Step, assembled: Assembled<'a>) -> AgentStep<'a> {
    let Assembled {
        harness,
        model,
        prompt,
        resume,
        shape,
        deliverable,
        freezes,
        after,
        no_mutate,
        finals,
        scope_revision,
    } = assembled;
    let is_author = p.is_authoring();
    let reviewer = p.shape == DeclaredShape::Review;
    AgentStep {
        name: p.name.clone(),
        harness,
        model,
        prompt,
        resume,
        mounts: Mounts {
            reads: finals.reads,
            freezes,
            questions: ((is_author && !is_report_only(p)) || reviewer)
                .then(|| Project::new(ctx.root).job(ctx.id).questions(&p.name)),
            commit: finals
                .commits
                .then(|| Project::new(ctx.root).job(ctx.id).commit()),
            grow: finals
                .can_grow
                .then(|| Project::new(ctx.root).job(ctx.id).grow()),
            notes: finals
                .note
                .is_some()
                .then(|| Project::new(ctx.root).job(ctx.id).notes()),
            reviewer,
            review: review_mount(ctx, p),
            ..Mounts::with(Writes::from_declaration(
                reviewer_writes(p).as_deref().or(p.writes.as_deref()),
            ))
        },
        before: p.before.clone(),
        after,
        mutation: p.measurement().and_then(|m| m.mutation),
        no_mutate,
        changes: finals.guard.then(|| finals.guard_step.clone()),
        shape,
        deliverable,
        note: finals.note,
        receives_decisions: finals.receives_decisions,
        scope_revision,
    }
}

#[cfg(test)]
mod snapshot_tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use std::fs;

    fn root() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(Project::new(d.path()).job(&id("t")).dir()).unwrap();
        // The prompt reads the job's scope: the job has to exist.
        let job = orquesta_domain::job::Job::new(
            orquesta_domain::harness::Harness::Claude,
            "m".into(),
            "task".into(),
            String::new(),
            orquesta_domain::job::RunStage::Proposal,
        );
        crate::job::persistence::save(&orquesta_core::Owner::for_test(), d.path(), &id("t"), &job)
            .unwrap();
        // Review snapshots include the search for SUPUESTO marks in the repo: an empty one is created
        // so the text does not depend on whether the temporary file is inside a git repo or not.
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(d.path())
                .status()
                .unwrap()
                .success()
        );
        d
    }

    fn combo(text: &str) -> Combination {
        crate::combination::read(Path::new("."), text).unwrap()
    }

    /// The prompt with the job's state folder (outside the project, different in each run) written as
    /// `.orquesta/jobs/t`: the snapshots do not depend on where it is.
    fn prompt(root: &Path, c: &Combination, i: usize) -> String {
        let dir = Project::new(root).job(&id("t")).dir();
        assemble_step(root, &id("t"), c, i, "", None, &[])
            .unwrap()
            .prompt
            .replace(&dir.display().to_string(), ".orquesta/jobs/t")
    }
    #[test]
    fn the_scope_reaches_the_prompt_of_every_agent_step() {
        let d = root();
        let owner = orquesta_core::Owner::for_test();
        let mut job = crate::job::load(d.path(), &id("t")).unwrap();
        job.scope = job
            .scope
            .changed(&["becas".into()], &["movilidad".into()], &[])
            .unwrap();
        crate::job::persistence::save(&owner, d.path(), &id("t"), &job).unwrap();
        let c = combo(
            "steps:\n  - {name: a, harness: claude, model: m, session: new, task: T, writes: [becas/], depends_on: []}\n  - {name: r, harness: claude, model: m, session: new, task: R, shape: review, writes: [.orquesta-review/r/], depends_on: [a]}\n",
        );
        for i in 0..2 {
            let p = prompt(d.path(), &c, i);
            assert!(p.contains("Work only on: `becas`"), "{p}");
            assert!(p.contains("do not change or analyze: `movilidad`"), "{p}");
        }
    }

    #[test]
    fn the_project_context_reaches_every_step_prompt_and_mount() {
        let d = root();
        let outside = tempfile::tempdir().unwrap();
        let file = outside
            .path()
            .join("verify.py")
            .canonicalize()
            .unwrap_or_else(|_| {
                std::fs::write(outside.path().join("verify.py"), "").unwrap();
                outside.path().join("verify.py").canonicalize().unwrap()
            });
        let shown = file.to_string_lossy().into_owned();
        crate::project_context::set(d.path(), std::slice::from_ref(&shown)).unwrap();
        let c = combo(
            "steps:\n  - {name: a, harness: claude, model: m, session: new, task: T, writes: [src/], depends_on: []}\n  - {name: r, harness: claude, model: m, session: new, task: R, shape: review, writes: [.orquesta-review/r/], depends_on: [a]}\n",
        );
        for i in 0..2 {
            let step = assemble_step(d.path(), &id("t"), &c, i, "", None, &[]).unwrap();
            assert!(step.prompt.contains(&shown), "{}", step.prompt);
            assert!(step.mounts.reads.iter().any(|p| p == &file), "step {i}");
        }
    }

    #[test]
    fn a_report_only_author_is_not_asked_for_a_commit_message() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: w, harness: claude, model: m, session: new, task: T, writes: [src/], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: A, writes: [.orquesta-audit/], depends_on: []}\n",
        );
        assert!(prompt(d.path(), &c, 0).contains("suggested commit message"));
        let report = prompt(d.path(), &c, 1);
        assert!(!report.contains("suggested commit message"), "{report}");
    }

    #[test]
    fn author_session_error_wins_over_structure_error_without_approval() {
        let d = root();
        // Two errors at once: there is no author session to resume, and the deliverable's structure
        // is not approved yet. The message has to be the session's one, as before splitting
        // `assemble_step`.
        let c = combo(
            "steps:\n  - {name: author, harness: claude, model: m, session: new, task: DO_SOMETHING, writes: [.orquesta-a/], depends_on: []}\n  - {name: structure, harness: claude, model: m, session: new, task: PROPOSE_STRUCTURE, writes: [.orquesta-estructura/], proposes_structure: true, depends_on: []}\n  - {name: approve, approves: structure, depends_on: [structure]}\n  - {name: delivery, harness: claude, model: m, session: author, task: WRITE_DELIVERABLE, writes: [docs/], structure: structure, deliverable: docs/, depends_on: [approve]}\n",
        );
        let e = match assemble_step(d.path(), &id("t"), &c, 3, "", None, &[]) {
            Err(e) => e,
            Ok(_) => panic!("the assembly had to fail"),
        };
        assert_eq!(
            e.message(orquesta_core::Locale::En),
            "step `delivery`: there is no author session to resume yet"
        );
    }

    /// Review 11, step 10: the review that reaches two writers in parallel looks for design conflicts
    /// between them; the one with a single writer does not.
    #[test]
    fn review_of_parallel_branches_seeks_design_conflicts() {
        let d = root();
        let plan = |client_deps: &str| {
            combo(&format!(
                "steps:\n  - {{name: api, harness: claude, model: m, session: new, task: CHANGE_THE_API, writes: [api/], depends_on: []}}\n  - {{name: cliente, harness: claude, model: m, session: new, task: CHANGE_THE_CLIENT, writes: [cliente/], depends_on: [{client_deps}]}}\n  - {{name: review, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/t/review/], depends_on: [cliente, api]}}\n"
            ))
        };
        let p = prompt(d.path(), &plan(""), 2);
        assert!(
            p.contains("design conflicts")
                && p.contains("- `api`: CHANGE_THE_API")
                && p.contains("- `cliente`: CHANGE_THE_CLIENT"),
            "{p}"
        );
        // In sequence there are no parallel branches.
        assert!(!prompt(d.path(), &plan("api"), 2).contains("Parallel branches"));
    }

    #[test]
    fn snapshot_agent() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: author, harness: claude, model: m, session: new, task: DO_SOMETHING, writes: [src/], depends_on: []}\n",
        );
        assert_eq!(
            prompt(d.path(), &c, 0),
            r####"DO_SOMETHING

The project is mounted read-only: you can write only to `src/` and to the questions directory `.orquesta/jobs/t/questions/author`.

Before implementing, read the request, the context and the repo. If something that changes the design or affects later parts or phases is not settled, ask it before writing code. First look for the answer in the project (documents, folders, databases).

Write your questions only to `.orquesta/jobs/t/questions/author/questions.yaml`, with this shape:

- id: Q-1
  question: "…"
  level: short            # short | partial | free
  options: ["…", "…"]   # optional
  depends: "which parts or phases depend on the answer"
  is_discovered: "…"      # optional: where an agent of this job finds it out
  answers: "…"            # optional: who or what answers it when the source is out of reach

`is_discovered` is where an agent of this job finds it out, with what it has mounted (the project, its documents, public sources): a standard, a regulation, some documentation, something of the project you did not find. Orquesta researches it before asking the person, and such a question does not halt your step. If the source is out of reach (a system without access, like Jira without credentials or an external database; or a person), do not use `is_discovered`: put in `answers` who or what answers it. Leave both empty only if a person decides it: preferences, their own policies, scope. Never put them together.

A `short` question changes the underlying model and halts the step; a `partial` one affects only one part and lets the rest finish; a `free` one halts nothing and the job can finish with it open. Every doubt you leave open in what you write, register it in `questions.yaml` too; if your deliverable lists questions, each one carries its orquesta `Q-n`. The next free id is `Q-1`; if you bring no `id`, orquesta assigns the next free one. While you wait for the answer, move forward with everything that does not depend on it. When that runs out, finish and say what was left waiting on which question. Do not carry on with an assumption the person did not choose.

Only where you use an assumption the person chose (`mark: assumption`), leave a comment with `ASSUMPTION(t/Q-n): <short phrase>` in the syntax of the language you are touching; if the question is inherited, the mark carries the owner job, as in its id: `ASSUMPTION(<job>/Q-n)`. You can share an inference of your own as information, but do not build on it or mark it. That questions directory is the exception to the step's write limit.

There are no registered decisions yet.

When you finish, write to `.orquesta/jobs/t/commit/author.yaml` a suggested commit message for each repo you touched, with this shape:

<repo>: <message>

Use `.` for the project and the relative path for a nested repo (for example `repos/api`). The message is in the imperative and says what changes and why.

When you finish, write your handoff note to `.orquesta/jobs/t/notes/author.md`: what you know and did not end up written in what you delivered. Whoever continues this job starts from scratch with this note, without your conversation. Brief, in three parts: what you read and what matters from it, what you ruled out and why, what was left half done. Write the essentials in the note itself: do not point to another file to understand it, because whoever continues will not open it. Orquesta checks that it exists.

If you cannot do what you were asked because the environment lacks something (a package, a tool, a check), do not work around it: write `.orquesta/jobs/t/notes/author.needs.yaml` and stop. Its shape: `needs:` and a list of entries `{kind, name, why, check}`. `kind` is `apt`, `pip` or `npm` (`name` is the package), `dockerfile-line` (`name` is one line starting with RUN, ENV or ARG) or `baseline` (`name` is a lowercase slug and `check` the command that measures it). `why` says what you needed it for. `check` is optional for packages: a command that must pass once it is installed. Orquesta turns it into a proposal; a person saves it and then this step runs again.

If doing your task well needs something the plan does not have (research, exploring variants, another step), do not do it on your own with subagents: request it in `.orquesta/jobs/t/grow/author.yaml` with this shape, which orquesta accepts:

```yaml
why: "Before defining what gets encrypted, we need the legal framework in force."
keep_going: true
steps:
  - name: research-legal
    harness: claude
    model: sonnet
    session: new
    task: "Research the legal framework in force and leave the sources."
    writes: [.orquesta-research/legal/]
```

Read-only steps run on their own, with a cap; the ones that write to the project are approved by a person.

`insert_before`, in a new step, names plan steps that have to wait for it: it only works for steps that have not started yet and it only adds waits.

`keep_going: true` adds a step that continues your work when the new steps finish, with your handoff note; it only works if this step is the author or resumes its session (`session: author`)."####,
            "the agent class prompt changed from HEAD"
        );
    }
    #[test]
    fn snapshot_instrument() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: instrument, harness: claude, model: m, session: new, task: WRITE_INSTRUMENT, writes: [tests/, .orquesta-instrument/], instrument: true, depends_on: []}\n",
        );
        assert_eq!(
            prompt(d.path(), &c, 0),
            r####"WRITE_INSTRUMENT

You are the measuring instrument of this job: another agent will implement afterwards, without being able to touch what you write, and what certifies its work is your instrument. Write it from what was requested and the design, not from an implementation. Include the cases that must fail and, if it is an experiment, a control that shows the phenomenon can happen in this environment.

When you finish, write the manifest to `.orquesta-instrument/instrument.yaml`, with this shape, which orquesta checks:

paths: [the instrument's paths, relative; include the configuration that building and running depend on (package.json, pytest.ini, conftest.py, Cargo.toml…), because they are frozen for the author]
build: the command that builds it; it has to pass already
run: the command that runs it; it has to FAIL now, without an implementation, and pass afterwards
controls: [{name: …, command: …, wait: pass | failure | {code: N}}]   # optional

If needed, write stubs of the interface the author will fill in so that the instrument compiles. The stubs do not go in `paths`: what is in `paths` is frozen and the author could not fill it in.

When you finish, write to `.orquesta/jobs/t/commit/instrument.yaml` a suggested commit message for each repo you touched, with this shape:

<repo>: <message>

Use `.` for the project and the relative path for a nested repo (for example `repos/api`). The message is in the imperative and says what changes and why.

If doing your task well needs something the plan does not have (research, exploring variants, another step), do not do it on your own with subagents: request it in `.orquesta/jobs/t/grow/instrument.yaml` with this shape, which orquesta accepts:

```yaml
why: "Before defining what gets encrypted, we need the legal framework in force."
steps:
  - name: research-legal
    harness: claude
    model: sonnet
    session: new
    task: "Research the legal framework in force and leave the sources."
    writes: [.orquesta-research/legal/]
```

Read-only steps run on their own, with a cap; the ones that write to the project are approved by a person.

`insert_before`, in a new step, names plan steps that have to wait for it: it only works for steps that have not started yet and it only adds waits."####,
            "the instrument class prompt changed from HEAD"
        );
    }
    #[test]
    fn snapshot_proposes_map() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: idea, harness: claude, model: m, session: new, task: THINK, map_divergence: [actors, risks, dependencies], depends_on: []}\n  - {name: map, harness: claude, model: m, session: new, task: JOIN, writes: [.orquesta-map/], proposes_map: true, depends_on: [idea]}\n",
        );
        assert_eq!(
            prompt(d.path(), &c, 1),
            r####"JOIN

Several agents proposed, each from its own approach and without seeing the others, what needs to be researched to understand this job. Their proposals:
- actors: `.orquesta/jobs/t/divergence-idea-actors.md`
- risks: `.orquesta/jobs/t/divergence-idea-risks.md`
- dependencies: `.orquesta/jobs/t/divergence-idea-dependencies.md`

Merge them into a single map. Do not keep only what they all say: what only one of them saw also counts, because it is exactly what nobody else was going to look for. Do not research yet. Write the map to `.orquesta-map/map.yaml`; a person will approve it, and may edit it, before orquesta launches one researcher per area.

The map has the areas this job needs, at least one. Each area may say in `from` which proposals it came from (their names, as a list). Each area has `decision: research` with at least one question, `decision: not_applicable` with its `why`, or `decision: verified` with its `why`.

`verified` is for an area that was already researched in an earlier pass and whose evidence still holds: it is not researched again, it is checked again. It needs `why`, and its folder and its findings must still be there.

There are no fixed areas: add only the ones this job needs. Each one has to come from a proposal, from the repo or from a question in the request. If an area does not apply, use `not_applicable` with a concrete reason; do not fill it with generic market questions. Orquesta checks that there is at least one area, that `not_applicable` and `verified` say why, that `research` has at least one question, and that names are lowercase letters, digits and `-`, without repeats: each name is the folder of its research.

The shape, with an example that orquesta accepts:

```yaml
areas:
  - name: business
    decision: research
    from: [actors]
    why: "We need to know how the client makes money before proposing anything."
    questions:
      - "Who pays, and why?"
  - name: notice-rules
    decision: research
    why: "Suspending a service for late payment is regulated."
    questions:
      - "What prior notice does the regulator require before suspending?"
  - name: deployment
    decision: not_applicable
    why: "The challenge is demonstrated locally; there is no deployment to research."
```

When you finish, write to `.orquesta/jobs/t/commit/map.yaml` a suggested commit message for each repo you touched, with this shape:

<repo>: <message>

Use `.` for the project and the relative path for a nested repo (for example `repos/api`). The message is in the imperative and says what changes and why."####,
            "the propose_map class prompt changed from HEAD"
        );
    }

    #[test]
    fn snapshot_deliverable() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: structure, harness: claude, model: m, session: new, task: PROPOSE_STRUCTURE, writes: [.orquesta-proposal/structure/], proposes_structure: true, depends_on: []}\n  - {name: approve-structure, approves: structure, depends_on: [structure]}\n  - {name: delivery, harness: claude, model: m, session: new, task: WRITE_DELIVERABLE, writes: [docs/], structure: structure, deliverable: docs/, depends_on: [approve-structure]}\n",
        );
        let approved = Project::new(d.path())
            .job(&id("t"))
            .dir()
            .join("approved-structure/.orquesta-proposal/structure/structure.yaml");
        fs::create_dir_all(approved.parent().unwrap()).unwrap();
        fs::write(&approved, orquesta_domain::structure::EXAMPLE).unwrap();
        fs::write(
            Project::new(d.path())
                .job(&id("t"))
                .dir()
                .join("diagrams-structure.yaml"),
            "diagrams: {}\n",
        )
        .unwrap();
        crate::store::test_support::write_to(
            &Project::new(d.path()).job(&id("t")).dir(),
            "combination.approved.yaml",
            "steps:\n  - {name: structure, harness: claude, model: m, session: new, task: PROPOSE_STRUCTURE, writes: [.orquesta-proposal/structure/], proposes_structure: true, depends_on: []}\n  - {name: approve-structure, approves: structure, depends_on: [structure]}\n  - {name: delivery, harness: claude, model: m, session: new, task: WRITE_DELIVERABLE, writes: [docs/], structure: structure, deliverable: docs/, depends_on: [approve-structure]}\n",
        );
        assert_eq!(
            prompt(d.path(), &c, 2),
            r####"WRITE_DELIVERABLE

Your task is to write the deliverable now: it does not exist yet, and you create it, file by file, in `docs/`. Its structure was already approved and is in `.orquesta/jobs/t/approved-structure/.orquesta-proposal/structure/structure.yaml`: create every file and folder it asks for, with its sections, IDs, fields and diagrams. Each section is a `##` heading with its exact title. The `fields` of a type go as YAML frontmatter between `---` at the start of the file, and in a type with `name` they include `id`, which matches the ID in the file name. Each section's guide says what goes in it. Write for people, in full prose. When you finish, orquesta checks that what you wrote follows that structure.

The project is mounted read-only: you can write only to `docs/` and to the questions directory `.orquesta/jobs/t/questions/delivery`.

If something that changes the design or affects later parts or phases is not settled, ask it before deciding on your own. First look for the answer in the project (documents, folders, databases).

Write your questions only to `.orquesta/jobs/t/questions/delivery/questions.yaml`, with this shape:

- id: Q-1
  question: "…"
  level: short            # short | partial | free
  options: ["…", "…"]   # optional
  depends: "which parts or phases depend on the answer"
  is_discovered: "…"      # optional: where an agent of this job finds it out
  answers: "…"            # optional: who or what answers it when the source is out of reach

`is_discovered` is where an agent of this job finds it out, with what it has mounted (the project, its documents, public sources): a standard, a regulation, some documentation, something of the project you did not find. Orquesta researches it before asking the person, and such a question does not halt your step. If the source is out of reach (a system without access, like Jira without credentials or an external database; or a person), do not use `is_discovered`: put in `answers` who or what answers it. Leave both empty only if a person decides it: preferences, their own policies, scope. Never put them together.

A `short` question changes the underlying model and halts the step; a `partial` one affects only one part and lets the rest finish; a `free` one halts nothing and the job can finish with it open. Every doubt you leave open in what you write, register it in `questions.yaml` too; if your deliverable lists questions, each one carries its orquesta `Q-n`. The next free id is `Q-1`; if you bring no `id`, orquesta assigns the next free one. While you wait for the answer, move forward with everything that does not depend on it. When that runs out, finish and say what was left waiting on which question. Do not carry on with an assumption the person did not choose.

Only where you use an assumption the person chose (`mark: assumption`), leave a comment with `ASSUMPTION(t/Q-n): <short phrase>` in the syntax of the language you are touching; if the question is inherited, the mark carries the owner job, as in its id: `ASSUMPTION(<job>/Q-n)`. You can share an inference of your own as information, but do not build on it or mark it. That questions directory is the exception to the step's write limit.

There are no registered decisions yet.

When you finish, write to `.orquesta/jobs/t/commit/delivery.yaml` a suggested commit message for each repo you touched, with this shape:

<repo>: <message>

Use `.` for the project and the relative path for a nested repo (for example `repos/api`). The message is in the imperative and says what changes and why.

When you finish, write your handoff note to `.orquesta/jobs/t/notes/delivery.md`: what you know and did not end up written in what you delivered. Whoever continues this job starts from scratch with this note, without your conversation. Brief, in three parts: what you read and what matters from it, what you ruled out and why, what was left half done. Write the essentials in the note itself: do not point to another file to understand it, because whoever continues will not open it. Orquesta checks that it exists.

If you cannot do what you were asked because the environment lacks something (a package, a tool, a check), do not work around it: write `.orquesta/jobs/t/notes/delivery.needs.yaml` and stop. Its shape: `needs:` and a list of entries `{kind, name, why, check}`. `kind` is `apt`, `pip` or `npm` (`name` is the package), `dockerfile-line` (`name` is one line starting with RUN, ENV or ARG) or `baseline` (`name` is a lowercase slug and `check` the command that measures it). `why` says what you needed it for. `check` is optional for packages: a command that must pass once it is installed. Orquesta turns it into a proposal; a person saves it and then this step runs again.

If doing your task well needs something the plan does not have (research, exploring variants, another step), do not do it on your own with subagents: request it in `.orquesta/jobs/t/grow/delivery.yaml` with this shape, which orquesta accepts:

```yaml
why: "Before defining what gets encrypted, we need the legal framework in force."
steps:
  - name: research-legal
    harness: claude
    model: sonnet
    session: new
    task: "Research the legal framework in force and leave the sources."
    writes: [.orquesta-research/legal/]
```

Read-only steps run on their own, with a cap; the ones that write to the project are approved by a person.

`insert_before`, in a new step, names plan steps that have to wait for it: it only works for steps that have not started yet and it only adds waits."####,
            "the deliverable class prompt changed from HEAD"
        );
    }

    #[test]
    fn snapshot_review_after_deliverable() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: structure, harness: claude, model: m, session: new, task: PROPOSE_STRUCTURE, writes: [.orquesta-proposal/structure/], proposes_structure: true, depends_on: []}\n  - {name: approve-structure, approves: structure, depends_on: [structure]}\n  - {name: delivery, harness: claude, model: m, session: new, task: WRITE_DELIVERABLE, writes: [.orquesta-deliverable/], structure: structure, deliverable: .orquesta-deliverable/, depends_on: [approve-structure]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-rev/], depends_on: [delivery]}\n",
        );
        assert_eq!(
            prompt(d.path(), &c, 3),
            r####"REVIEW

The deliverable in `.orquesta-deliverable/` follows an approved structure, and orquesta already checked the mechanical part: files, sections, IDs, fields and that each required diagram exists and passes its validator. Judge what is not mechanical:
- that it is written for people, in full prose and not in loose phrases;
- that the data model is complete and understandable;
- that each diagram says something and is not there just to comply;
- that the process (rounds, requests and answers from the owner) is not inside the deliverable; the operator keeps it in `.orquesta/`;
- if a file went over `line_cap`, whether it is badly split or truly has that much to say.

Write your review to `.orquesta-rev/review.md` with this shape, which orquesta checks before moving on:

## 1. Title of the finding

**Evidence.** …
**Consequence.** …
**What to change.** …
**Environment.** What in the test environment could produce this result without the claimed mechanism, and how it is ruled out.
**Files.** The project files the finding is about, in backticks and separated by commas, or `none`. Orquesta uses them to tell whether the author can apply the finding.

Number from 1 without gaps. You can put context before the first finding and unnumbered `## ` sections at the end. If you find nothing, write a `## Claims reviewed` section with the author's claims you checked and, for each one, what in the environment could have fabricated it and how you ruled that out; then, a line that says exactly `No findings.`

What the author was asked:
---
WRITE_DELIVERABLE
---

If something that changes the design or affects later parts or phases is not settled, ask it before deciding on your own. First look for the answer in the project (documents, folders, databases).

Write your questions only to `.orquesta/jobs/t/questions/audit/questions.yaml`, with this shape:

- id: Q-1
  question: "…"
  level: short            # short | partial | free
  options: ["…", "…"]   # optional
  depends: "which parts or phases depend on the answer"
  is_discovered: "…"      # optional: where an agent of this job finds it out
  answers: "…"            # optional: who or what answers it when the source is out of reach

`is_discovered` is where an agent of this job finds it out, with what it has mounted (the project, its documents, public sources): a standard, a regulation, some documentation, something of the project you did not find. Orquesta researches it before asking the person, and such a question does not halt your step. If the source is out of reach (a system without access, like Jira without credentials or an external database; or a person), do not use `is_discovered`: put in `answers` who or what answers it. Leave both empty only if a person decides it: preferences, their own policies, scope. Never put them together.

A `short` question changes the underlying model and halts the step; a `partial` one affects only one part and lets the rest finish; a `free` one halts nothing and the job can finish with it open. Every doubt you leave open in what you write, register it in `questions.yaml` too; if your deliverable lists questions, each one carries its orquesta `Q-n`. The next free id is `Q-1`; if you bring no `id`, orquesta assigns the next free one. While you wait for the answer, move forward with everything that does not depend on it. When that runs out, finish and say what was left waiting on which question. Do not carry on with an assumption the person did not choose.

Only where you use an assumption the person chose (`mark: assumption`), leave a comment with `ASSUMPTION(t/Q-n): <short phrase>` in the syntax of the language you are touching; if the question is inherited, the mark carries the owner job, as in its id: `ASSUMPTION(<job>/Q-n)`. You can share an inference of your own as information, but do not build on it or mark it. That questions directory is the exception to the step's write limit.

There are no registered decisions yet.

Assumption marks found in the code:
- none

Marks that do not point to a chosen assumption (open, answered or nonexistent question):
- none

As a reviewer, mark as a finding:
- a decision that crosses a boundary (changes an agreement, another part or a later phase) and is not registered;
- an `ASSUMPTION(<job>/Q-n)` mark of a decision already confirmed or changed;
- an assumption used without its mark;
- a doubt the job leaves open (in the code or in the text) without its `Q-n` in `decisions.yaml`;
- a question whose level does not fit: a `free` one whose answer changes something the step did anyway;
- a question with `is_discovered` whose source is out of reach.

Your questions always count as `partial`: they do not cut the step."####,
            "the reviewer prompt after a deliverable changed from HEAD"
        );
    }

    #[test]
    fn snapshot_review_after_research() {
        let d = root();
        let c = combo(
            "steps:\n  - {name: approaches, harness: claude, model: m, session: new, task: THINK, map_divergence: [actors, risks, dependencies], depends_on: []}\n  - {name: map, harness: claude, model: m, session: new, task: JOIN, writes: [.orquesta-map/], proposes_map: true, depends_on: [approaches]}\n  - {name: approve-map, approves: map, depends_on: [map]}\n  - {name: inv, harness: claude, model: m, session: new, task: RESEARCH, writes: [.orquesta-research/], researches: map, depends_on: [approve-map]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-rev/], depends_on: [inv]}\n",
        );
        assert_eq!(
            prompt(d.path(), &c, 4),
            r####"REVIEW

Also review the research in `.orquesta-research/`. Orquesta already checked the mechanical part: that each area to research in the approved map has its folder, that each finding has its source and that each quote appears in it. Judge what is not mechanical:
- whether each area answers its questions or dodges them;
- whether the sources are the right ones, and whether what a representative said is taken as if the stakeholder had said it;
- whether the deliverable uses what was found.

Write your review to `.orquesta-rev/review.md` with this shape, which orquesta checks before moving on:

## 1. Title of the finding

**Evidence.** …
**Consequence.** …
**What to change.** …
**Environment.** What in the test environment could produce this result without the claimed mechanism, and how it is ruled out.
**Files.** The project files the finding is about, in backticks and separated by commas, or `none`. Orquesta uses them to tell whether the author can apply the finding.

Number from 1 without gaps. You can put context before the first finding and unnumbered `## ` sections at the end. If you find nothing, write a `## Claims reviewed` section with the author's claims you checked and, for each one, what in the environment could have fabricated it and how you ruled that out; then, a line that says exactly `No findings.`

If something that changes the design or affects later parts or phases is not settled, ask it before deciding on your own. First look for the answer in the project (documents, folders, databases).

Write your questions only to `.orquesta/jobs/t/questions/audit/questions.yaml`, with this shape:

- id: Q-1
  question: "…"
  level: short            # short | partial | free
  options: ["…", "…"]   # optional
  depends: "which parts or phases depend on the answer"
  is_discovered: "…"      # optional: where an agent of this job finds it out
  answers: "…"            # optional: who or what answers it when the source is out of reach

`is_discovered` is where an agent of this job finds it out, with what it has mounted (the project, its documents, public sources): a standard, a regulation, some documentation, something of the project you did not find. Orquesta researches it before asking the person, and such a question does not halt your step. If the source is out of reach (a system without access, like Jira without credentials or an external database; or a person), do not use `is_discovered`: put in `answers` who or what answers it. Leave both empty only if a person decides it: preferences, their own policies, scope. Never put them together.

A `short` question changes the underlying model and halts the step; a `partial` one affects only one part and lets the rest finish; a `free` one halts nothing and the job can finish with it open. Every doubt you leave open in what you write, register it in `questions.yaml` too; if your deliverable lists questions, each one carries its orquesta `Q-n`. The next free id is `Q-1`; if you bring no `id`, orquesta assigns the next free one. While you wait for the answer, move forward with everything that does not depend on it. When that runs out, finish and say what was left waiting on which question. Do not carry on with an assumption the person did not choose.

Only where you use an assumption the person chose (`mark: assumption`), leave a comment with `ASSUMPTION(t/Q-n): <short phrase>` in the syntax of the language you are touching; if the question is inherited, the mark carries the owner job, as in its id: `ASSUMPTION(<job>/Q-n)`. You can share an inference of your own as information, but do not build on it or mark it. That questions directory is the exception to the step's write limit.

There are no registered decisions yet.

Assumption marks found in the code:
- none

Marks that do not point to a chosen assumption (open, answered or nonexistent question):
- none

As a reviewer, mark as a finding:
- a decision that crosses a boundary (changes an agreement, another part or a later phase) and is not registered;
- an `ASSUMPTION(<job>/Q-n)` mark of a decision already confirmed or changed;
- an assumption used without its mark;
- a doubt the job leaves open (in the code or in the text) without its `Q-n` in `decisions.yaml`;
- a question whose level does not fit: a `free` one whose answer changes something the step did anyway;
- a question with `is_discovered` whose source is out of reach.

Your questions always count as `partial`: they do not cut the step."####,
            "the reviewer prompt after a research changed from HEAD"
        );
    }
}
