//! Use case for creating a job (`new`).
use orquesta_core::JobId;

use std::path::Path;

use orquesta_domain::harness::Harness;
use orquesta_domain::run::Run;
use orquesta_env::config;
use orquesta_env::environment::Environment;

use crate::cases::Error;
use crate::cases::task::Task;
pub use crate::intents::Degraded;
use crate::job::{self, Halt};
use crate::links;

pub struct NewJob {
    pub id: String,
    pub task: Task,
    pub harness: Option<Harness>,
    pub model: Option<String>,
    pub module: Option<String>,
    /// What the job covers; already validated (`Scope::changed`). Empty: no limit.
    pub scope: orquesta_domain::scope::Scope,
    pub shape: Shape,
    pub max_cost: Option<f64>,
    /// The job pauses, with the reason, if the project cannot verify it.
    pub require_verification: bool,
    /// The raw `part_of` values; the case resolves them when creating the job.
    pub origins: Vec<String>,
}

/// The two shapes of creating a job. With a plan, each step declares where it writes and what it
/// reads: that is why the plan does not carry `writes` or `reads`. [`Shape::new`] is the rule that
/// the CLI and the UI share.
pub enum Shape {
    Plan,
    /// The plan comes from an intent template: orquesta writes it, no agent proposes it.
    Intent {
        name: String,
        options: Vec<String>,
    },
    Direct {
        writes: Option<Vec<String>>,
        reads: Option<Vec<String>>,
    },
}

fn with_values(v: &Option<Vec<String>>) -> bool {
    v.as_ref().is_some_and(|x| !x.is_empty())
}

impl Shape {
    /// The requested shape: with `plan`, `writes` and `reads` have to come in empty.
    pub fn new(
        plan: bool,
        intent: Option<(String, Vec<String>)>,
        writes: Option<Vec<String>>,
        reads: Option<Vec<String>>,
    ) -> Result<Self, Error> {
        if let Some((name, options)) = intent {
            if plan || with_values(&writes) || with_values(&reads) {
                return Err(Error::IntentWithPlanOrPaths);
            }
            return Ok(Self::Intent { name, options });
        }
        if !plan {
            return Ok(Self::Direct { writes, reads });
        }
        if with_values(&writes) || with_values(&reads) {
            return Err(Error::PlanWithWritesAndContext);
        }
        Ok(Self::Plan)
    }
}

/// What `NewJob` leaves: the run if one was launched, or `None` with `--plan`, and the notices that
/// the adapter used to print (today, the `.gitignore` entry).
pub struct NewJobOutcome {
    pub run: Option<Run>,
    /// An intent that needed what the project lacks, and the one the job started with instead.
    pub degraded: Option<Degraded>,
    pub notices: Vec<String>,
}

/// The failure of a case that already produced notices: if securing `.gitignore` modified it and a
/// later step fails, the adapter has to be able to say what changed.
pub struct Failure {
    pub halt: Box<Halt>,
    pub notices: Vec<String>,
}

impl NewJob {
    pub fn execute(self, environment: &Environment) -> Result<NewJobOutcome, Failure> {
        self.execute_planning(environment, job::new_plan)
    }
}

/// The `Failure` of a run that halted with an error, carrying the notices already given.
fn failed<E: Into<crate::Error>>(notices: &[String]) -> impl FnOnce(E) -> Failure {
    let notices = notices.to_vec();
    move |e| Failure {
        halt: Box::new(Halt::failure(e)),
        notices,
    }
}

impl NewJob {
    /// Creation with an injectable plan for the tests: the cap has to enter that same write and not
    /// a second one that could leave it half done.
    fn execute_planning<F>(
        self,
        environment: &Environment,
        create_plan: F,
    ) -> Result<NewJobOutcome, Failure>
    where
        F: FnOnce(&Path, &JobId, job::NewPlanRequest<'_>, &Environment) -> Result<(), Halt>,
    {
        let failure = |halt: Halt, notices: Vec<String>| Failure {
            halt: Box::new(halt),
            notices,
        };
        job::validate_max_cost(self.max_cost).map_err(failed(&[]))?;
        let origins =
            links::resolve_part_of(&environment.root, &self.origins).map_err(failed(&[]))?;
        let (harness, model) =
            config::resolve(self.harness, self.model.as_deref()).map_err(failed(&[]))?;
        let mut notices = Vec::new();
        if let Some(notice) =
            orquesta_env::git::ensure_excluded(&environment.root).map_err(failed(&[]))?
        {
            notices.push(notice);
        }
        let task = self
            .task
            .resolve_task(&environment.root)
            .map_err(failed(&notices))?;
        let plan_request = job::NewPlanRequest {
            task: &task,
            harness,
            model: &model,
            module: self.module.as_deref(),
            scope: &self.scope,
            max_cost: self.max_cost,
            require_verification: self.require_verification,
            part_of: &origins,
            intent: None,
        };
        let (writes, reads_of) = match self.shape {
            Shape::Direct { writes, reads } => (writes, reads),
            planned => {
                let degraded = plan_only(
                    &self.id,
                    planned,
                    (&task, harness, &model),
                    plan_request,
                    (environment, create_plan),
                )
                .map_err(|halt| failure(halt, notices.clone()))?;
                return Ok(NewJobOutcome {
                    run: None,
                    degraded,
                    notices,
                });
            }
        };
        let new_request = job::NewRequest {
            harness,
            model: &model,
            task: &task,
            module: self.module.as_deref(),
            scope: &self.scope,
            writes: writes.as_deref(),
            reads: reads_of.as_deref(),
            max_cost: self.max_cost,
            require_verification: self.require_verification,
            part_of: &origins,
        };
        let id = crate::job::verify_id(&self.id).map_err(|e| failure(e.into(), notices.clone()))?;
        let run = job::new(&environment.root, &id, new_request, environment)
            .map_err(|halt| failure(halt, notices.clone()))?;
        Ok(NewJobOutcome {
            run: Some(run),
            degraded: None,
            notices,
        })
    }
}

/// Creates a job that is left proposed and launches nothing: its plan is proposed by an agent
/// (`Shape::Plan`) or written from an intent. Every failure is a plan proposal's, the invalid id included.
fn plan_only<F>(
    id: &str,
    shape: Shape,
    (task, harness, model): (&str, Harness, &str),
    request: job::NewPlanRequest<'_>,
    (environment, create_plan): (&Environment, F),
) -> Result<Option<Degraded>, Halt>
where
    F: FnOnce(&Path, &JobId, job::NewPlanRequest<'_>, &Environment) -> Result<(), Halt>,
{
    let proposal = |halt: Halt| {
        Halt::failure(crate::cases::error::Error::PlanProposal {
            halt: Box::new(halt),
        })
    };
    let id = crate::job::verify_id(id).map_err(|e| proposal(e.into()))?;
    let root = &environment.root;
    match shape {
        Shape::Intent { name, options } => {
            let (text, degraded) =
                crate::intents::plan_for(root, &name, &options, task, (harness, model))
                    .map_err(Halt::failure)?;
            let used = degraded.as_ref().map_or(name.as_str(), |d| d.used.as_str());
            let request = job::NewPlanRequest {
                intent: Some(used),
                ..request
            };
            job::new_plan_from_text(root, &id, &text, request, environment).map_err(proposal)?;
            Ok(degraded)
        }
        _ => create_plan(root, &id, request, environment)
            .map(|()| None)
            .map_err(proposal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    /// C5: with a plan, the `max_cost` enters the same creation of the job and not a second write
    /// afterwards that could leave the id taken.
    #[test]
    fn new_with_plan_passes_max_cost_to_creation() {
        let d = tempfile::tempdir().unwrap();
        let mut seen = None;
        let outcome = (NewJob {
            id: "cap".into(),
            task: Task::Text("x".into()),
            harness: Some(Harness::Claude),
            model: Some("m".into()),
            module: None,
            scope: Default::default(),
            shape: Shape::Plan,
            max_cost: Some(2.5),
            require_verification: false,
            origins: Vec::new(),
        })
        .execute_planning(
            &Environment::cli(
                d.path(),
                std::sync::Arc::new(orquesta_core::Owner::for_test()),
            ),
            |_, id, request, _| {
                assert_eq!(id.as_str(), "cap");
                seen = Some(request.max_cost);
                Ok(())
            },
        )
        .ok()
        .unwrap();
        assert_eq!(seen, Some(Some(2.5)));
        assert!(outcome.run.is_none());
        assert!(
            !orquesta_core::paths::Project::new(d.path())
                .jobs()
                .join("cap/job.yaml")
                .exists()
        );
    }

    /// M7: the case secures the `.gitignore`, and if a later step fails the notice still reaches the
    /// adapter. It fails on reading `@file`, before launching an agent.
    #[test]
    fn new_warns_about_gitignore_even_if_it_fails_later() {
        let d = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(d.path())
                .status()
                .unwrap()
                .success()
        );
        let error = match (NewJob {
            id: "t".into(),
            task: Task::Request("@does-not-exist".into()),
            harness: Some(Harness::Claude),
            model: Some("m".into()),
            module: None,
            scope: Default::default(),
            shape: Shape::Plan,
            max_cost: None,
            require_verification: false,
            origins: Vec::new(),
        })
        .execute(&Environment::cli(
            d.path(),
            std::sync::Arc::new(orquesta_core::Owner::for_test()),
        )) {
            Ok(_) => panic!("the task `@does-not-exist` had to fail"),
            Err(e) => e,
        };
        assert!(
            !error.notices.is_empty(),
            "the .gitignore notice has to travel with the error"
        );
        let exclude = fs::read_to_string(d.path().join(".git/info/exclude")).unwrap();
        assert!(exclude.contains(".orquesta/jobs/"), "{exclude}");
        assert!(exclude.contains(".orquesta-*/"), "{exclude}");
        assert!(!d.path().join(".gitignore").exists());
    }

    fn intent_job(id: &str, intent: &str, options: &[&str]) -> NewJob {
        NewJob {
            id: id.into(),
            task: Task::Text("the login drops sessions".into()),
            harness: Some(Harness::Claude),
            model: Some("m".into()),
            module: Some("auth".into()),
            scope: Default::default(),
            shape: Shape::Intent {
                name: intent.into(),
                options: options.iter().map(ToString::to_string).collect(),
            },
            max_cost: None,
            require_verification: false,
            origins: Vec::new(),
        }
    }

    fn steps_of(root: &Path, id: &str) -> Vec<String> {
        let id = crate::job::verify_id(id).unwrap();
        let text = crate::job::queries::plan_text(root, &id, "combination.yaml")
            .unwrap()
            .unwrap();
        crate::combination::read(root, &text)
            .unwrap()
            .steps()
            .iter()
            .map(|p| p.name.clone())
            .collect()
    }

    /// An intent leaves a proposed plan written by orquesta and launches nothing; `fix` without
    /// baselines that verify starts as `build` and says so; the options reach the plan.
    #[test]
    fn an_intent_leaves_a_proposed_plan_and_fix_degrades_to_build_without_tests() {
        let d = tempfile::tempdir().unwrap();
        let env = Environment::cli(
            d.path(),
            std::sync::Arc::new(orquesta_core::Owner::for_test()),
        );
        let built = intent_job("a", "build", &[]).execute(&env).ok().unwrap();
        assert!(built.run.is_none() && built.degraded.is_none());
        assert_eq!(steps_of(d.path(), "a"), ["author", "review"]);
        let job = crate::job::load(d.path(), &crate::job::verify_id("a").unwrap()).unwrap();
        assert_eq!(job.stage(), orquesta_domain::job::Stage::Proposal);
        assert_eq!(job.module.as_deref(), Some("auth"));
        assert_eq!(job.task, "the login drops sessions");
        assert_eq!(job.intent.as_deref(), Some("build"));

        intent_job("b", "build", &["tdd"])
            .execute(&env)
            .ok()
            .unwrap();
        assert_eq!(steps_of(d.path(), "b"), ["tests", "author", "review"]);

        let fixed = intent_job("c", "fix", &[]).execute(&env).ok().unwrap();
        let said = fixed.degraded.unwrap();
        assert_eq!((said.asked.as_str(), said.used.as_str()), ("fix", "build"));
        assert_eq!(steps_of(d.path(), "c"), ["author", "review"]);
        // It started as `build`: that is what the job says it is, not what was asked.
        let c = crate::job::load(d.path(), &crate::job::verify_id("c").unwrap()).unwrap();
        assert_eq!(c.intent.as_deref(), Some("build"));

        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "checks:\n  - {name: tests, command: cargo test}\n",
        )
        .unwrap();
        let fixed = intent_job("d", "fix", &[]).execute(&env).ok().unwrap();
        assert!(fixed.degraded.is_none());
        assert_eq!(steps_of(d.path(), "d"), ["tests", "author", "review"]);
    }

    /// An intent that does not exist, an option it does not have or a taken id leave no job behind.
    #[test]
    fn an_intent_that_cannot_be_used_creates_nothing() {
        let d = tempfile::tempdir().unwrap();
        let env = Environment::cli(
            d.path(),
            std::sync::Arc::new(orquesta_core::Owner::for_test()),
        );
        for (id, intent, options) in [("x", "ghost", vec![]), ("y", "build", vec!["nope"])] {
            let e = intent_job(id, intent, &options)
                .execute(&env)
                .err()
                .unwrap();
            assert!(e.halt.to_string().contains(intent) || e.halt.to_string().contains("nope"));
            assert!(
                !orquesta_core::paths::Project::new(d.path())
                    .jobs()
                    .join(id)
                    .exists()
            );
        }
        intent_job("z", "build", &[]).execute(&env).ok().unwrap();
        assert!(intent_job("z", "build", &[]).execute(&env).is_err());
    }

    #[test]
    fn an_intent_does_not_go_with_a_plan_or_paths_and_options_need_one() {
        let some = || Some(vec!["src/".to_string()]);
        let i = || Some(("build".to_string(), Vec::new()));
        assert!(Shape::new(false, i(), None, None).is_ok());
        assert!(Shape::new(true, i(), None, None).is_err());
        assert!(Shape::new(false, i(), some(), None).is_err());
        assert!(Shape::new(false, i(), None, some()).is_err());
    }
}
