use super::super::agent::AgentRequest;
use super::super::lock::{LockGuard, take_in_progress};
use super::super::logs::next;
use super::super::persistence::{modify, with_section};
use super::super::read::load;
use super::super::step::{ShapeRules, run_with_shape};
use super::super::steps::add_automatic_reviews;
use super::super::types::Halt;
use crate::R;
use crate::baselines;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::Combination;
use orquesta_domain::floor;
use orquesta_domain::harness::Harness;
use orquesta_domain::job::Provenance;
use orquesta_domain::job::{Job, Stage};
use orquesta_domain::run::Run;
use orquesta_domain::scope::Scope;
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use orquesta_env::origin::Origin;
use std::fs;
use std::path::{Path, PathBuf};

const PROMPT_PROPOSER: &str = "You are the one who puts together this job's combination of steps. Do not do the job: put together the steps that will do it. A person will read your combination, may edit it, and approves it before it runs.

The request:
---
{request}
---

{situation}

If the job has independent branches, you can express them with `depends_on`: in that case **all** the steps declare it (a root uses `[]`), and the order of the list is still topological so the floor can be read. Do not mix steps with and without `depends_on`; if you do not need to parallelize, leave it out and you get the usual linear chain. Make sure two branches do not write the same path and that two steps resuming the author's session are ordered.

Orquesta rejects a combination that does not meet this floor, and each error names the rule and the step:
1. Every agent step with `session: new` that writes outside the `.orquesta-*` directories, or that does not declare `writes`, has a step with `shape: review` and `session: new` after it.
2. Every agent step declares `writes`, with project paths or in its own `.orquesta-*` directories. Divergence steps do not declare it: orquesta encloses them in their directory.
3. Every step that measures something has its instrument before it. `measures` is the exact name of an earlier step with `instrument: true`.
4. Every step with `deliverable` has an approved structure before it: a step with `proposes_structure` proposes it and another one with `approves` approves it, which freezes it.
5. If there is a `researches` step, before it go, consecutive and in this order, a step with `map_divergence`, one with `proposes_map: true`, its `approves` and the `researches`; all before the step that writes the deliverable.

The shape, with an example that orquesta accepts:

```yaml
{example}```

Each step has `name` (lowercase letters, digits and `-`) and, if it runs an agent, `harness` (claude, opencode or agy), `model`, `session` (new or author) and `task`. Optional: `role`, `writes`, `produces`, `depends_on`, `approves` (a person's step that approves what another produced), `freezes`, `before` and `after` (checks with `name`, `command` and `wait: pass | failure | {code: N}`), `shape` (free, review or answer), `instrument`, `measures`, `experiment`, `mutation`, `divergence`, `map_divergence` (at least three of actors, risks, dependencies, money and time), `proposes_map: true`, `researches` (the name of the step with `proposes_map`, not an area of the map), `proposes_structure`, and `structure` with `deliverable`. A review writes to `.orquesta-review/<step>/`.
If a step has to leave a file another step reads, declare it in `produces` with the exact path and ask for it in its `task`. What the agent answers in the chat does not stay in the project.

A research has these four consecutive steps, without `produces` (orquesta knows what each one leaves), and after them the step that writes with what was researched:

```yaml
{research_example}```

{roles}

Write the combination to `{file}`. The project is mounted read-only: that directory is the only thing you can write.";

const NEW_SITUATION: &str = "There is no recipe: put the combination together from scratch, according to what this job asks for. Think about which steps are needed, in what order, with which model, what each one writes and who reviews what. Every agent costs: for a bounded change, an author on a cheap model and one review are enough; add reviewers of other roles only if the risk calls for it (security, data, migrations) and say why in their `task`.";

pub(super) fn proposer_prompt(
    root: &Path,
    file: &str,
    request: &str,
    situation: &str,
) -> R<String> {
    let catalog: Vec<String> = orquesta_env::roles::catalog(root)?.names();
    Ok(PROMPT_PROPOSER
        .replace("{file}", file)
        .replace(
            "{roles}",
            &if catalog.is_empty() {
                "There are no roles in the catalog: no step has `role`.".to_string()
            } else {
                format!(
                    "Catalog roles: {}. `role` can only be one of those.",
                    catalog.join(", ")
                )
            },
        )
        .replace("{research_example}", floor::RESEARCH_EXAMPLE)
        .replace("{example}", &floor::combination_example())
        .replace("{situation}", situation)
        .replace(
            "{request}",
            if request.trim().is_empty() {
                "(no written request: start from what the project already has)"
            } else {
                request
            },
        ))
}

/// Creates a job and launches the agent that proposes its combination. It does not run the plan:
/// it leaves it in `Proposal` so that a person can read and approve it.
#[derive(Debug, Clone)]
pub struct NewPlanRequest<'a> {
    pub task: &'a str,
    pub harness: Harness,
    pub model: &'a str,
    pub module: Option<&'a str>,
    /// What the person said the job covers. Empty: the proposer may derive one from the request.
    pub scope: &'a Scope,
    pub max_cost: Option<f64>,
    pub require_verification: bool,
    pub part_of: &'a [orquesta_domain::links::Origin],
    /// The intent template the plan came from, when it came from one.
    pub intent: Option<&'a str>,
}

/// Creates the new job's folder and takes its lock. A cycle or a job that already exists leave
/// nothing half-done; the provenance is written under the lock.
fn prepare_new_dir(
    root: &Path,
    id: &JobId,
    request: &NewPlanRequest<'_>,
    environment: &Environment,
) -> Result<(PathBuf, LockGuard), Halt> {
    // Before creating anything: a cycle does not leave a half-made folder.
    crate::links::validate_acyclic(root, id, request.part_of)?;
    baselines::read(root)?;
    let d = Project::new(root).job(id).dir();
    if crate::job::persistence::exists(&Project::new(root).job(id)) {
        return Err(crate::job::error::Error::JobAlreadyExists {
            id: id.to_string(),
            path: d.clone(),
        }
        .into());
    }
    orquesta_core::io(fs::create_dir_all(&d), &d)?;
    let lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::Proposer,
        &environment.origin,
    )?;
    let provenance = new_provenance(request);
    with_section(environment.owner(), root, id, |s| {
        s.with_state(|e| e.provenance = Some(provenance));
        Ok(())
    })?;
    Ok((d, lock))
}

fn new_provenance(request: &NewPlanRequest<'_>) -> Provenance {
    Provenance {
        harness: Some(request.harness.name().to_string()),
        model: Some(request.model.to_string()),
        // The request is the job's task, which the view already shows: not stored twice.
        request: None,
    }
}

/// What the proposer produced: the plan and, if it derived one from the request, the job's scope.
struct Proposed {
    plan: Combination,
    derived: Option<Scope>,
}

/// Runs the proposer of a new job and returns the combination that meets the floor. If it does not
/// meet it, the retry asks for the fix of that same file.
fn run_new_proposer(
    root: &Path,
    id: &JobId,
    request: &NewPlanRequest<'_>,
    environment: &Environment,
) -> Result<Proposed, Halt> {
    let own = format!(".orquesta-proposal/{id}");
    let file = format!("{own}/{}", orquesta_core::paths::COMBINATION);
    // What a previous failed attempt left does not count as this one's.
    orquesta_core::file::delete_if_exists(root.join(&file)).ignore(Discard::Cleanup); // ignored: rewritten anyway
    let scope_file = format!("{own}/{}", orquesta_core::paths::SCOPE);
    let situation = format!(
        "{NEW_SITUATION}{}",
        super::super::prompts::proposer_scope(request.scope, &scope_file)
    );
    let prompt = proposer_prompt(root, &file, request.task, &situation)?;
    let validate = |_: &Run| {
        let text = agent::read_text(root, &file, agent::CAP).require_with(|e| {
            orquesta_core::Error::IoContext {
                context: "cannot be read".to_string(),
                source: e,
            }
        })?;
        let comb = crate::combination::read(root, &text)?;
        floor::check(&comb).map_err(|errors| crate::job::error::Error::Floor { errors })?;
        // The scope in force: the person's, or the one the proposer derived. The plan has to keep to it.
        let derived = if request.scope.is_empty() {
            read_derived_scope(root, &scope_file)?
        } else {
            None
        };
        orquesta_domain::scope::check_plan(derived.as_ref().unwrap_or(request.scope), &comb)?;
        Ok(Proposed {
            plan: comb,
            derived,
        })
    };
    let fix = |e: &str| {
        format!(
            "Your combination in `{file}` does not comply: {e}.\n\n\
             Fix only that file. Before saving, review the whole YAML: `measures` is the exact \
             name of an earlier step with `instrument: true`; `map_divergence` does not take \
             `writes`; and a step with `measures` cannot have `map_divergence`."
        )
    };
    let mounts = Mounts {
        ..Mounts::with(Writes::Only(vec![PathBuf::from(&own)]))
    };
    let name = next(environment.owner(), root, id, "proposer")?;
    let agent_request = AgentRequest {
        name: &name,
        harness: request.harness,
        model: request.model,
        prompt: &prompt,
        resume: None,
        mounts: &mounts,
    };
    let (_, proposed) = run_with_shape(
        root,
        id,
        &agent_request,
        environment,
        ShapeRules {
            validate: Box::new(validate),
            ask_fix: Box::new(fix),
            retry_name: None,
        },
    )?;
    Ok(proposed)
}

/// The scope the proposer derived from the request, if it wrote one. Malformed or unsafe paths make
/// the step ask the proposer to fix the file.
fn read_derived_scope(root: &Path, file: &str) -> R<Option<Scope>> {
    let Some(text) = agent::read_text(root, file, agent::CAP).if_exists()? else {
        return Ok(None);
    };
    let raw: Scope = serde_saphyr::from_str(&text).map_err(|source| {
        orquesta_domain::CombinationError::MalformedCombination {
            source: Box::new(source),
        }
        .wrap()
    })?;
    Ok(Some(Scope::default().changed(
        &raw.inside,
        &raw.outside,
        &raw.context,
    )?))
}

pub fn new_plan(
    root: &Path,
    id: &JobId,
    request: NewPlanRequest<'_>,
    environment: &Environment,
) -> Result<(), Halt> {
    let (d, _lock) = prepare_new_dir(root, id, &request, environment)?;
    let proposed = match run_new_proposer(root, id, &request, environment) {
        Ok(p) => p,
        Err(f) => {
            // Without `job.yaml` the folder is not a job: no view shows it and nothing would
            // delete it. The error goes to whoever launched the request.
            drop(_lock);
            fs::remove_dir_all(&d).ignore(Discard::Cleanup); // ignored: attempt failed; best-effort cleanup
            fs::remove_dir_all(root.join(format!(".orquesta-proposal/{id}")))
                .ignore(Discard::Cleanup); // ignored: best-effort cleanup
            return Err(f);
        }
    };
    let text = serde_saphyr::to_string(&proposed.plan).map_err(|source| {
        crate::job::plan::error::Error::CombinationNotSerialized {
            id: id.to_string(),
            source: Box::new(source),
        }
    })?;
    let scope = proposed.derived.as_ref().unwrap_or(request.scope);
    finish_new_plan(root, id, &text, scope, &request, environment)
}

/// Creates a job whose plan orquesta wrote itself (from an intent), leaving it in `Proposal` like
/// [`new_plan`] does, with no agent involved. If it cannot be proposed, no folder is left behind.
pub fn new_plan_from_text(
    root: &Path,
    id: &JobId,
    text: &str,
    request: NewPlanRequest<'_>,
    environment: &Environment,
) -> Result<(), Halt> {
    let (d, _lock) = prepare_new_dir(root, id, &request, environment)?;
    if let Err(halt) = finish_new_plan(root, id, text, request.scope, &request, environment) {
        drop(_lock);
        fs::remove_dir_all(&d).ignore(Discard::Cleanup); // ignored: best-effort cleanup
        return Err(halt);
    }
    Ok(())
}

/// What a new job's proposal leaves, however the plan came about: the plan, its provenance, the cap,
/// the scope and the links to its origins.
fn finish_new_plan(
    root: &Path,
    id: &JobId,
    text: &str,
    scope: &Scope,
    request: &NewPlanRequest<'_>,
    environment: &Environment,
) -> Result<(), Halt> {
    // Provenance is derived data: it is written before `job.yaml`, which confirms the proposal.
    propose_with_module_and_cost(
        environment.owner(),
        root,
        id,
        text,
        request.module,
        ProposalExtras {
            max_cost: request.max_cost,
            require_verification: request.require_verification,
            provenance: Some(&new_provenance(request)),
            new_direct: false,
            scope: Some(scope),
            intent: request.intent,
        },
    )?;
    with_section(environment.owner(), root, id, |s| {
        let mut t = s.load_job()?;
        super::super::cycle::link(root, id, &mut t, request.part_of)?;
        s.save_job(&t)?;
        Ok(())
    })?;
    Ok(())
}

/// Changes the free label the job is grouped by. Without a label, it goes back to the group of
/// those that have no module.
pub fn module(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    label: Option<&str>,
    origin: &Origin,
) -> R<()> {
    // It is read before the lock only to keep the error of a job that does not exist; the state
    // that is saved is read again under the lock.
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Module, origin)?;
    modify(owner, root, id, |t| {
        t.module = label
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(String::from);
        Ok(())
    })?;
    Ok(())
}

/// Changes the job's scope. The revision grows only if something changed; the plan already approved
/// is not re-checked here: the steps done under an older revision are listed as affected instead.
pub fn set_scope(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    (inside, outside, context): (&[String], &[String], &[String]),
    origin: &Origin,
) -> R<()> {
    let _ = load(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Scope, origin)?;
    modify(owner, root, id, |t| {
        t.scope = t.scope.changed(inside, outside, context)?;
        Ok(())
    })?;
    Ok(())
}

/// Saves the combination as it was proposed and a copy that the person can edit before approving
/// it. It does not run any agent.
pub fn propose(owner: &orquesta_core::Owner, root: &Path, id: &JobId, text: &str) -> R<()> {
    propose_with_module(owner, root, id, text, None)
}

pub fn propose_with_module(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    text: &str,
    module: Option<&str>,
) -> R<()> {
    propose_with_module_and_cost(owner, root, id, text, module, ProposalExtras::default())
}

/// As [`propose_with_module`] for a plan written from an intent template: the job keeps the intent's name.
pub fn propose_from_intent(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    text: &str,
    (module, intent): (Option<&str>, &str),
) -> R<()> {
    let extras = ProposalExtras {
        intent: Some(intent),
        ..ProposalExtras::default()
    };
    propose_with_module_and_cost(owner, root, id, text, module, extras)
}

/// As [`propose_with_module`], also leaving the `nuevo-directo` mark within the same section: the
/// direct creation uses it, where the author does not have to propose their plan again.
pub(in crate::job) fn propose_with_module_and_mark(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    text: &str,
    module: Option<&str>,
    scope: Option<&Scope>,
) -> R<()> {
    propose_with_module_and_cost(
        owner,
        root,
        id,
        text,
        module,
        ProposalExtras {
            new_direct: true,
            scope,
            ..ProposalExtras::default()
        },
    )
}

/// The automatic review also applies to what the person builds in the editor.
fn with_person_review(c: Combination, id: &str) -> R<Combination> {
    let agent = c
        .steps()
        .iter()
        .find(|p| p.is_author())
        .or_else(|| c.steps().first())
        .and_then(|p| p.agent())
        .map(|a| (a.harness, a.model.clone()));
    match agent {
        Some((harness, model)) => add_automatic_reviews(c, id, harness, &model),
        None => Ok(c),
    }
}

/// Creates the proposal's folder, removes the marks of an earlier proposer, and writes the
/// combination as draft and proposal.
fn write_proposal(s: &crate::job::persistence::Section, d: &Path, text: &str) -> R<()> {
    orquesta_core::io(fs::create_dir_all(d), d)?;
    // A manual proposal does not inherit the provenance of an earlier agent with the same id, nor
    // the `new` direct mark: its first author does not have to ask for a plan that is already written.

    s.with_state(|e| {
        e.provenance = None;
        e.new_direct = false;
    });
    s.propose_plan(text);
    Ok(())
}

/// The job that the proposal finds or creates. A new job starts with the minimum fields; the
/// proposal later sets its agent, its stage and the rest of what it owns.
fn initial_job(previous: Option<Job>, harness: Harness, model: &str, task: &str) -> Job {
    match previous {
        Some(t) => t,
        None => {
            let mut t = orquesta_domain::job::Job::new(
                harness,
                model.to_string(),
                task.to_string(),
                String::new(),
                orquesta_domain::job::RunStage::Proposal,
            );
            t.module = None;
            t.self_grown = 0;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        }
    }
}

/// What a proposal leaves besides the plan, within the same section.
#[derive(Default)]
pub(super) struct ProposalExtras<'a> {
    pub(super) max_cost: Option<f64>,
    pub(super) require_verification: bool,
    pub(super) provenance: Option<&'a Provenance>,
    pub(super) new_direct: bool,
    /// The scope the job starts with (the person's or the proposer's); `None` keeps the current one.
    pub(super) scope: Option<&'a Scope>,
    /// The intent template the plan came from: the job keeps its name.
    pub(super) intent: Option<&'a str>,
}

/// The plan as it is written: with the person's review added when it lacked it, and over the floor.
fn checked_plan(root: &Path, id: &JobId, text: &str) -> R<(Combination, String)> {
    let c = crate::combination::read(root, text)?;
    let steps_before = c.steps().len();
    let c = with_person_review(c, id)?;
    floor::check(&c).map_err(|errors| crate::job::error::Error::Floor { errors })?;
    let text = if c.steps().len() == steps_before {
        text.to_string()
    } else {
        serde_saphyr::to_string(&c).map_err(|source| {
            crate::job::plan::error::Error::CombinationNotSerialized {
                id: id.to_string(),
                source: Box::new(source),
            }
        })?
    };
    Ok((c, text))
}

pub(super) fn propose_with_module_and_cost(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    text: &str,
    module: Option<&str>,
    extras: ProposalExtras<'_>,
) -> R<()> {
    let ProposalExtras {
        max_cost,
        require_verification,
        provenance,
        new_direct,
        scope,
        intent,
    } = extras;
    let (c, text) = checked_plan(root, id, text)?;
    let d = Project::new(root).job(id).dir();
    with_section(owner, root, id, |s| {
        // What already exists is read within the section: validating outside and writing a copy built
        // from scratch would lose a concurrent file or approval.
        let previous = s.job_if_exists()?;
        // A proposal (rejected or not) can be replaced; a job that has already started cannot.
        if previous
            .as_ref()
            .is_some_and(|t| t.stage() != Stage::Proposal)
        {
            return Err(crate::job::error::Error::JobAlreadyExists {
                id: id.to_string(),
                path: d.clone(),
            }
            .into());
        }
        // The plan has to keep to the scope in force, however it got here; nothing is written before.
        let in_force = scope
            .cloned()
            .or_else(|| previous.as_ref().map(|t| t.scope.clone()))
            .unwrap_or_default();
        orquesta_domain::scope::check_plan(&in_force, &c)?;
        write_proposal(s, &d, &text)?;
        // What `state` shows of the job: the author's step, or the first one if there is none.
        // The first step always runs an agent: an approval one needs a previous step.
        let author = c
            .steps()
            .iter()
            .find(|p| p.is_author())
            .unwrap_or(&c.steps()[0]);
        let agent = author.agent().ok_or_else(|| {
            crate::job::plan::error::Error::StepRunsNoAgentSimple {
                step: author.name.clone(),
            }
        })?;
        let (harness, model, task) = (agent.harness, agent.model.clone(), agent.task.clone());
        let mut t = initial_job(previous, harness, &model, &task);
        // Only what the proposal owns. `archived`, the approval, the origins, the baselines and the
        // class come from the re-read state and are not overwritten.
        t.harness = harness;
        t.model = model;
        t.task = task;
        t.propose();
        t.author_session = String::new();
        let new_module = module.map(String::from).or_else(|| t.module.clone());
        t.module = new_module;
        if let Some(sc) = scope {
            t.scope = t.scope.changed(&sc.inside, &sc.outside, &sc.context)?;
        }
        t.require_verification |= require_verification;
        if let Some(i) = intent {
            t.intent = Some(i.to_string());
        }
        if max_cost.is_some() {
            t.set_cap(max_cost)
                .map_err(|e| crate::job::error::Error::InvalidMaxCost { value: e.value })?;
        }
        t.self_grown = 0;
        t.remove_rejection();
        s.with_state(|e| {
            if let Some(provenance) = provenance {
                e.provenance = Some(provenance.clone());
            }
            e.new_direct |= new_direct;
        });
        s.save_job(&t)?;
        Ok(())
    })?;
    Ok(())
}
