use crate::job::Operation;
mod editing;
pub(super) mod error;
mod proposer;

pub(crate) use editing::{edit_dependencies, edit_models, edit_plan};
pub(super) use proposer::propose_with_module_and_mark;
pub(crate) use proposer::{
    NewPlanRequest, module, new_plan, new_plan_from_text, propose, propose_from_intent,
    propose_with_module, set_scope,
};

use super::agent::AgentRequest;
use super::lock::take_in_progress;
use super::logs::next;
use super::persistence::with_section;
use super::read::load;
use super::step::{ShapeRules, run_with_shape};
use super::types::Halt;
use crate::R;
use editing::require_done_intact;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{Combination, DeclaredShape};
use orquesta_domain::harness::Harness;
use orquesta_domain::job::Provenance;
use orquesta_domain::job::Stage;
use orquesta_domain::run::Run;
use orquesta_domain::{combination, floor};
use orquesta_env::container::{Mounts, Writes};
use orquesta_env::environment::Environment;
use proposer::proposer_prompt;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

/// What the «Sumar paso» menu can offer at this stage. It is the same rule the engine validates:
/// review, fix and continue only where `Verb::allowed_in` allows it; asking an agent for steps
/// reopens from `Approved`, but not from `Closed`.
pub fn add_actions(stage: Stage, steps: &[combination::Step]) -> Vec<&'static str> {
    if steps.is_empty() {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if orquesta_domain::verb::Verb::Review.allowed_in(stage) {
        actions.push("review");
        if steps.iter().any(|p| p.shape == DeclaredShape::Review) {
            actions.push("fix");
        }
        actions.push("followup");
    }
    actions.push("edit");
    if stage != Stage::Closed {
        actions.push("agent");
    }
    actions
}

/// Launches the proposer with the current plan as context so that it proposes the missing steps. It
/// leaves it in `Proposal`; it runs nothing. Steps already done cannot be changed or deleted.
pub fn add_step(
    root: &Path,
    id: &JobId,
    request: &str,
    harness: Harness,
    model: &str,
    environment: &Environment,
) -> Result<(), Halt> {
    // The lock comes before reading the plan: if another edit changes it in the middle, nothing is
    // proposed over an old version that would later overwrite the edit.
    let _lock = take_in_progress(
        environment.owner(),
        root,
        id,
        Operation::AddStep,
        &environment.origin,
    )?;
    let t = load(root, id)?;
    if t.kind.is_preparation() {
        return Err(crate::job::plan::error::Error::AddIsPreparation { id: id.to_string() }.into());
    }
    let d = Project::new(root).job(id).dir();
    let (current, old) = current_plan(root, id)?;
    let own = format!(".orquesta-proposal/{id}");
    let file = format!("{own}/{}", orquesta_core::paths::COMBINATION);
    orquesta_core::file::delete_if_exists(root.join(&file)).ignore(Discard::Cleanup); // ignored: rewritten anyway
    let situation = format!(
        "This job already has an approved plan. Add the steps that are needed according to the request, without changing or deleting the steps that already ran; you can adjust the pending ones. Return the complete plan, with what already exists and what is new.\n\nCurrent plan:\n```yaml\n{}\n```",
        current.trim_end()
    );
    let prompt = proposer_prompt(root, &file, request, &situation)?;
    let validate = addition_validator(root, &file, &d, &old);
    let fix = |e: &str| {
        format!(
            "Your combination in `{file}` does not comply: {e}.\n\n\
             Fix only that file and return the complete plan. The steps that already ran cannot \
             be changed or deleted. Before saving, review the whole YAML: `measures` is the exact \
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
        harness,
        model,
        prompt: &prompt,
        resume: None,
        mounts: &mounts,
    };
    let (_, comb) = run_with_shape(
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
    let provenance = Provenance {
        harness: Some(harness.name().to_string()),
        model: Some(model.to_string()),
        request: Some(request.to_string()),
    };
    save_addition(environment.owner(), root, id, &comb, &provenance)?;
    Ok(())
}

/// The plan the job already has: the approved one or, if it is missing, the proposal. It returns its
/// text and what was read, which is the point of comparison for what the addition cannot touch.
fn current_plan(root: &Path, id: &JobId) -> Result<(String, Combination), Halt> {
    let t = Project::new(root).job(id);
    let plans = crate::store::read(&t).map_err(Halt::failure)?.plans;
    let (p, text) = plans
        .current()
        .ok_or_else(|| crate::job::plan::error::Error::NoPlan { id: id.to_string() })?;
    let (path, text) = (crate::store::path(&t).join(p.name()), text.clone());
    let old = crate::combination::read(root, &text).map_err(|source| {
        crate::job::error::Error::PlanUnreadable {
            path,
            source: Box::new(source),
        }
    })?;
    Ok((text, old))
}

/// Validates what the proposer returns for an addition: that it meets the floor and that it does not
/// change the steps that already ran.
fn addition_validator<'a>(
    root: &'a Path,
    file: &'a str,
    d: &'a Path,
    old: &'a Combination,
) -> impl Fn(&Run) -> R<Combination> + 'a {
    move |_: &Run| {
        let text = agent::read_text(root, file, agent::CAP).require_with(|e| {
            orquesta_core::Error::IoContext {
                context: "no se puede leer".to_string(),
                source: e,
            }
        })?;
        let comb = crate::combination::read(root, &text)?;
        floor::check(&comb).map_err(|errors| crate::job::error::Error::Floor { errors })?;
        require_done_intact(d, old, &comb)?;
        Ok(comb)
    }
}

/// Saves the proposal returned by the proposer of an addition. What the person already approved stays
/// in `combination.approved.yaml`; the new proposal awaits its approval in `combination.yaml` and
/// `combination.proposed.yaml`.
fn save_addition(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    comb: &Combination,
    provenance: &Provenance,
) -> Result<(), Halt> {
    let text = serde_saphyr::to_string(comb).map_err(|source| {
        crate::job::plan::error::Error::CombinationNotSerialized {
            id: id.to_string(),
            source: Box::new(source),
        }
    })?;
    with_section(owner, root, id, |s| {
        let mut t = s.load_job()?;
        if t.stage().finished() {
            t.archive_approval();
        }
        s.propose_plan(&text);
        if let Some(author) = comb
            .steps()
            .iter()
            .find(|p| p.is_author())
            .or_else(|| comb.steps().first())
            && let Some(a) = author.agent()
        {
            t.harness = a.harness;
            t.model = a.model.clone();
            t.task = a.task.clone();
        }
        t.propose();
        t.remove_rejection();
        s.with_state(|e| e.provenance = Some(provenance.clone()));
        s.save_job(&t)?;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::super::persistence::save;
    use super::editing::{edit_dependencies, edit_models, edit_plan, require_done_intact};
    use super::proposer::{NewPlanRequest, new_plan, propose, propose_with_module_and_cost};
    use super::*;
    use orquesta_env::origin::Origin;
    use std::collections::BTreeMap;

    const BASE_MIN: &str = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: T, writes: [docs/], depends_on: []}\n  - {name: audit, harness: claude, model: m, session: new, task: R, shape: review, writes: [.orquesta-review/review/], depends_on: [author]}\n";

    fn origin_of(root: &Path, job: &str) -> orquesta_domain::links::Origin {
        orquesta_domain::links::Origin {
            root: fs::canonicalize(root)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            project: "p".into(),
            job: job.into(),
            seen: None,
        }
    }

    #[test]
    fn propose_with_cost_leaves_it_in_first_write() {
        let root = tempfile::tempdir().unwrap();
        propose_with_module_and_cost(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("cap"),
            BASE_MIN,
            None,
            super::proposer::ProposalExtras {
                max_cost: Some(2.5),
                ..Default::default()
            },
        )
        .unwrap();
        let t = load(root.path(), &id("cap")).unwrap();
        assert_eq!(t.max_cost(), Some(2.5));
    }

    fn scope_of(inside: &[&str]) -> orquesta_domain::scope::Scope {
        let v: Vec<String> = inside.iter().map(|s| (*s).to_string()).collect();
        orquesta_domain::scope::Scope::default()
            .changed(&v, &[], &[])
            .unwrap()
    }

    #[test]
    fn a_proposal_that_writes_outside_the_scope_is_rejected_and_leaves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let scope = scope_of(&["becas"]);
        let e = propose_with_module_and_cost(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("sc"),
            BASE_MIN, // the author writes `docs/`, outside `becas`
            None,
            super::proposer::ProposalExtras {
                scope: Some(&scope),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(e.to_string().contains("scope"), "{e}");
        assert!(load(root.path(), &id("sc")).is_err());
    }

    #[test]
    fn a_proposal_inside_the_scope_saves_it_with_its_revision() {
        let root = tempfile::tempdir().unwrap();
        let scope = scope_of(&["docs"]);
        propose_with_module_and_cost(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("sc"),
            BASE_MIN,
            None,
            super::proposer::ProposalExtras {
                scope: Some(&scope),
                ..Default::default()
            },
        )
        .unwrap();
        let t = load(root.path(), &id("sc")).unwrap();
        assert_eq!(t.scope.inside, ["docs"]);
        assert_eq!(t.scope.revision, 1);
    }

    #[test]
    fn set_scope_bumps_the_revision_only_when_it_changes() {
        let root = tempfile::tempdir().unwrap();
        let owner = orquesta_core::Owner::for_test();
        propose(&owner, root.path(), &id("sc"), BASE_MIN).unwrap();
        let origin = Origin::cli();
        let docs = ["docs".to_string()];
        for _ in 0..2 {
            super::proposer::set_scope(&owner, root.path(), &id("sc"), (&docs, &[], &[]), &origin)
                .unwrap();
        }
        assert_eq!(load(root.path(), &id("sc")).unwrap().scope.revision, 1);
    }

    #[test]
    fn new_plan_rejects_a_cycle_before_creating_anything() {
        let root = tempfile::tempdir().unwrap();
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("a"),
            BASE_MIN,
        )
        .unwrap();
        let mut t = load(root.path(), &id("a")).unwrap();
        t.part_of = vec![];
        save(&orquesta_core::Owner::for_test(), root.path(), &id("a"), &t).unwrap();
        // `a` as the origin of a job also named `a` in the same root: the cycle closes.
        let e = new_plan(
            root.path(),
            &id("a"),
            NewPlanRequest {
                task: "task",
                harness: Harness::Claude,
                model: "m",
                module: None,
                scope: &Default::default(),
                max_cost: None,
                require_verification: false,
                part_of: &[origin_of(root.path(), "a")],
                intent: None,
            },
            &orquesta_env::environment::Environment::cli(
                root.path(),
                std::sync::Arc::new(orquesta_core::Owner::for_test()),
            ),
        )
        .unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("cycle"),
            "{e}"
        );
    }

    #[test]
    fn edit_plan_replaces_combination_only_in_proposal() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".orquesta")).unwrap();
        let base = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: FIRST, writes: [docs/], depends_on: []}\n  - {name: second, harness: claude, model: m, session: author, task: FOLLOW, writes: [docs/], depends_on: [author]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/], depends_on: [author, second]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("editable"),
            base,
        )
        .unwrap();
        let new = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: OTHER, writes: [docs/], depends_on: []}\n  - {name: second, harness: claude, model: m, session: author, task: FOLLOW, writes: [docs/], depends_on: [author]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/], depends_on: [author, second]}\n";
        edit_plan(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("editable"),
            new,
            &Origin::cli(),
        )
        .unwrap();
        let t = load(root.path(), &id("editable")).unwrap();
        assert_eq!(t.stage(), Stage::Proposal);
        assert_eq!(t.task, "OTHER");
        assert!(
            crate::store::test_support::read_in(
                &Project::new(root.path()).job(&id("editable")).dir(),
                orquesta_core::paths::COMBINATION
            )
            .contains("depends_on: [author]")
        );
        // Outside a proposal, the person's edit is already approved and ready to run.
        let mut t = t;
        t.approve(orquesta_domain::job::Approval {
            by: "person".into(),
            unix: 1,
            failing_baselines: None,
            unconfirmed: vec![],
        });
        save(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("editable"),
            &t,
        )
        .unwrap();
        edit_plan(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("editable"),
            base,
            &Origin::cli(),
        )
        .unwrap();
        assert_eq!(
            load(root.path(), &id("editable")).unwrap().stage(),
            Stage::Ready
        );
    }

    #[test]
    fn add_actions_depend_on_stage_and_plan() {
        let root = tempfile::tempdir().unwrap();
        let c = crate::combination::read(
            root.path(),
            "steps:\n  - {name: author, harness: claude, model: m, session: new, task: do, writes: [docs/]}\n  - {name: review, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/r/]}\n",
        )
        .unwrap();
        assert_eq!(
            add_actions(Stage::Run, c.steps()),
            ["review", "fix", "followup", "edit", "agent"]
        );
        assert_eq!(add_actions(Stage::Approved, c.steps()), ["edit", "agent"]);
        assert_eq!(add_actions(Stage::Closed, c.steps()), ["edit"]);
        assert!(add_actions(Stage::Run, &[]).is_empty());
    }

    #[test]
    fn a_done_step_can_move_from_skipped_to_empty_dependencies() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("done")).dir();
        fs::create_dir_all(&d).unwrap();
        let old = crate::combination::read(
            root.path(),
            "steps:\n  - {name: author, harness: claude, model: m, session: new, task: do, writes: [docs/]}\n",
        )
        .unwrap();
        let new = crate::combination::read(
            root.path(),
            "steps:\n  - {name: author, harness: claude, model: m, session: new, task: do, writes: [docs/], depends_on: []}\n",
        )
        .unwrap();
        crate::store::test_support::edit_progress_in(&d, |p| {
            p.dag.meet(&old, "author");
        });
        require_done_intact(&d, &old, &new).unwrap();
    }

    #[test]
    fn propose_by_hand_adds_automatic_review_of_a_writing_step() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".orquesta")).unwrap();
        let text = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: FIRST, writes: [docs/]}\n  - {name: follow, harness: claude, model: m, session: author, task: FOLLOW, writes: [docs/]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("manual"),
            text,
        )
        .unwrap();
        let c = crate::combination::read(
            root.path(),
            &crate::store::test_support::read_in(
                &Project::new(root.path()).job(&id("manual")).dir(),
                orquesta_core::paths::COMBINATION,
            ),
        )
        .unwrap();
        let names: Vec<&str> = c.steps().iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["author", "follow", "review"]);
        assert_eq!(floor::check(&c), Ok(()));
    }

    /// Review 11, step 10: two writers in parallel, each with its own review and none that reaches
    /// both of them, get `integration-review`. With a common review, it is not needed.
    #[test]
    fn two_parallel_writers_without_common_review_get_integration_review() {
        let names = |text: &str| {
            let c = crate::combination::read(Path::new("."), text).unwrap();
            crate::job::steps::add_automatic_reviews(c, "t", Harness::Claude, "m")
                .unwrap()
                .steps()
                .iter()
                .map(|p| p.name.clone())
                .collect::<Vec<_>>()
        };
        let writer = |n: &str| {
            format!(
                "  - {{name: {n}, harness: claude, model: m, session: new, task: {n}, writes: [{n}/], depends_on: []}}\n"
            )
        };
        let review = |n: &str, deps: &str| {
            format!(
                "  - {{name: {n}, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/t/{n}/], depends_on: [{deps}]}}\n"
            )
        };
        let separated = format!(
            "steps:\n{}{}{}{}",
            writer("api"),
            review("rev-api", "api"),
            writer("client"),
            review("rev-client", "client")
        );
        assert!(names(&separated).contains(&"integration-review".to_string()));
        let common = format!(
            "steps:\n{}{}{}",
            writer("api"),
            writer("client"),
            review("rev", "api, client")
        );
        assert!(!names(&common).contains(&"integration-review".to_string()));
    }

    #[test]
    fn edit_plan_adds_automatic_review_of_new_step() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".orquesta")).unwrap();
        let base = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: FIRST, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("auto"),
            base,
        )
        .unwrap();
        let with_new = format!(
            "{base}  - {{name: follow, harness: claude, model: m, session: author, task: FOLLOW, writes: [docs/]}}\n"
        );
        edit_plan(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("auto"),
            &with_new,
            &Origin::cli(),
        )
        .unwrap();
        let c = crate::combination::read(
            root.path(),
            &crate::store::test_support::read_in(
                &Project::new(root.path()).job(&id("auto")).dir(),
                orquesta_core::paths::COMBINATION,
            ),
        )
        .unwrap();
        let names: Vec<&str> = c.steps().iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["author", "audit", "follow", "review"]);
        assert_eq!(floor::check(&c), Ok(()));
        assert_eq!(
            load(root.path(), &id("auto")).unwrap().stage(),
            Stage::Proposal
        );
    }

    #[test]
    fn propose_again_keeps_what_is_not_from_proposal() {
        let root = tempfile::tempdir().unwrap();
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("archived"),
            BASE_MIN,
        )
        .unwrap();
        crate::job::archive(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("archived"),
            &Origin::cli(),
        )
        .unwrap();
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("archived"),
            BASE_MIN,
        )
        .unwrap();
        let t = load(root.path(), &id("archived")).unwrap();
        assert!(t.archived, "archiving is not lost when proposing again");
        assert_eq!(t.stage(), Stage::Proposal);
    }

    #[test]
    fn propose_by_hand_clears_previous_agent_provenance() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".orquesta")).unwrap();
        let base = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: FIRST, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("manual"),
            base,
        )
        .unwrap();
        crate::job::persistence::with_section(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("manual"),
            |s| {
                s.with_state(|e| e.provenance = Some(Provenance::default()));
                Ok(())
            },
        )
        .unwrap();
        let other = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: OTHER, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: REVIEW, shape: review, writes: [.orquesta-review/review/]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("manual"),
            other,
        )
        .unwrap();
        assert!(crate::job::queries::provenance(root.path(), &id("manual")).is_none());
    }

    #[test]
    fn edit_models_touches_agent_steps_and_approves_outside_proposal() {
        let root = tempfile::tempdir().unwrap();
        let combo = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: something, writes: [docs/a/], produces: [docs/a/output.md]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/]}\n  - {name: aprobar, approves: author}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            combo,
        )
        .unwrap();
        let mut changes = BTreeMap::new();
        changes.insert("author".to_string(), "sonnet".to_string());
        edit_models(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            &changes,
            &Origin::cli(),
        )
        .unwrap();
        let text = crate::store::test_support::read_in(
            &Project::new(root.path()).job(&id("t")).dir(),
            orquesta_core::paths::COMBINATION,
        );
        assert!(text.contains("model: sonnet"), "{text}");
        assert_eq!(load(root.path(), &id("t")).unwrap().model, "sonnet");
        let mut bad = BTreeMap::new();
        bad.insert("aprobar".to_string(), "sonnet".to_string());
        assert!(
            edit_models(
                &orquesta_core::Owner::for_test(),
                root.path(),
                &id("t"),
                &bad,
                &Origin::cli()
            )
            .unwrap_err()
            .message(orquesta_core::Locale::En)
            .contains("is not an agent step")
        );
        let mut t = load(root.path(), &id("t")).unwrap();
        t.ready();
        save(&orquesta_core::Owner::for_test(), root.path(), &id("t"), &t).unwrap();
        changes.insert("author".to_string(), "haiku".to_string());
        edit_models(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            &changes,
            &Origin::cli(),
        )
        .unwrap();
        let t = load(root.path(), &id("t")).unwrap();
        assert_eq!(t.stage(), Stage::Ready);
        assert_eq!(t.model, "haiku");
    }

    #[test]
    fn edit_model_changes_step_harness() {
        let root = tempfile::tempdir().unwrap();
        let combo = "steps:\n  - {name: author, harness: claude, model: sonnet, session: new, task: something, writes: [docs/a/], produces: [docs/a/output.md]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/]}\n  - {name: aprobar, approves: author}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            combo,
        )
        .unwrap();
        let mut changes = BTreeMap::new();
        changes.insert(
            "author".to_string(),
            "opencode-go/deepseek-v4.1-flash".to_string(),
        );
        edit_models(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            &changes,
            &Origin::cli(),
        )
        .unwrap();
        let c = crate::combination::read(
            root.path(),
            &crate::store::test_support::read_in(
                &Project::new(root.path()).job(&id("t")).dir(),
                orquesta_core::paths::COMBINATION,
            ),
        )
        .unwrap();
        assert_eq!(c.steps()[0].agent().unwrap().harness, Harness::Opencode);
        changes.insert("author".to_string(), "sonnet".to_string());
        edit_models(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            &changes,
            &Origin::cli(),
        )
        .unwrap();
        let c = crate::combination::read(
            root.path(),
            &crate::store::test_support::read_in(
                &Project::new(root.path()).job(&id("t")).dir(),
                orquesta_core::paths::COMBINATION,
            ),
        )
        .unwrap();
        assert_eq!(c.steps()[0].agent().unwrap().harness, Harness::Claude);
    }

    #[test]
    fn edit_dependencies_validates_graph_and_does_not_leave_broken_plan() {
        let root = tempfile::tempdir().unwrap();
        let combo = "steps:\n  - {name: a, harness: claude, model: m, session: new, task: a, writes: [docs/a/], depends_on: []}\n  - {name: b, harness: claude, model: m, session: new, task: b, writes: [docs/b/], depends_on: []}\n  - {name: c, harness: claude, model: m, session: new, task: c, writes: [docs/c/], depends_on: [a, b]}\n  - {name: audit, harness: claude, model: m, session: new, task: review, shape: review, writes: [.orquesta-review/review/], depends_on: [a, b, c]}\n";
        propose(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("d"),
            combo,
        )
        .unwrap();
        let mut changes = BTreeMap::new();
        changes.insert("c".to_string(), vec!["a".to_string()]);
        edit_dependencies(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("d"),
            &changes,
            &Origin::cli(),
        )
        .unwrap();
        let t = Project::new(root.path()).job(&id("d")).dir();
        let c = crate::combination::read(
            root.path(),
            &crate::store::test_support::read_in(&t, orquesta_core::paths::COMBINATION),
        )
        .unwrap();
        assert_eq!(
            c.steps()[2].depends_on.as_deref(),
            Some(&["a".to_string()][..])
        );

        let before = crate::store::test_support::read_in(&t, orquesta_core::paths::COMBINATION);
        let mut cycle = BTreeMap::new();
        cycle.insert("a".to_string(), vec!["c".to_string()]);
        let e = edit_dependencies(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("d"),
            &cycle,
            &Origin::cli(),
        )
        .unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("cycle"),
            "{e}"
        );
        assert_eq!(
            crate::store::test_support::read_in(&t, orquesta_core::paths::COMBINATION),
            before
        );
    }
}
