//! Journey templates (files in `.orquesta/chains/`): a way to create several linked jobs at once,
//! each starting from the previous one.
//!
//! A template names the jobs of a path and the *intent* each one starts with (`build`, `fix`…): it does
//! not redefine their steps, so changing an intent changes every journey that uses it. A project has
//! none unless the person writes them: a journey is never a fixed flow of the project.
//!
//! Creating one launches nothing and costs nothing. Each job is born as an ordinary job with the plan
//! of its intent, proposed, and linked to the previous one with `part_of`; the person approves and runs
//! them in order, skips one, edits the plan or adds another job.
//!
//! ```yaml
//! description: Understand, design, implement
//! jobs:
//!   - {name: design, intent: investigate, task: "How should we do this? {task}"}
//!   - {name: implementation, intent: build, options: [tdd]}
//! ```
//!
//! A job starts from the one before it in the list. `after` says otherwise: the names of earlier jobs it
//! starts from (several: it joins branches), or `[]` to start from none. Several jobs may name the same
//! one: they branch, and each is reviewed and approved on its own.
//!
//! ```yaml
//! jobs:
//!   - {name: contracts, intent: build}
//!   - {name: front, intent: build, after: [contracts]}
//!   - {name: back, intent: build, after: [contracts]}
//! ```
//!
//! `{task}` in a job's `task` becomes what the person wrote when creating the journey; without `task`
//! a job's task is exactly that. The ids are `<name>-<job>`, and the name comes from the task unless
//! the person gives one. The module is only a label: it links nothing.

pub mod error;
pub use error::Error;

use crate::R;
use crate::intents::{self, Degraded};
use orquesta_core::paths::Project;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use orquesta_env::origin::Origin;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChain {
    #[serde(default)]
    description: String,
    jobs: Vec<RawJob>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJob {
    name: String,
    intent: String,
    task: Option<String>,
    #[serde(default)]
    options: Vec<String>,
    after: Option<Vec<String>>,
}

/// A journey template, validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain {
    pub name: String,
    pub description: String,
    pub jobs: Vec<ChainJob>,
    /// The YAML the template was read from, for showing it.
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainJob {
    pub name: String,
    pub intent: String,
    /// What the job is asked, with `{task}` for what the person wrote; `{task}` alone if the template
    /// says nothing.
    pub task: String,
    pub options: Vec<String>,
    /// The earlier jobs it starts from (by name), always explicit: empty if it starts from none, which
    /// is where the journey's own origin, if it has one, goes.
    pub after: Vec<String>,
}

/// The intents a template can use: each with the names of its options, or why it cannot be used.
type Known = BTreeMap<String, Result<Vec<String>, String>>;

fn known(root: &Path) -> R<Known> {
    Ok(intents::list(root)?
        .into_iter()
        .map(|(name, i)| match i {
            Ok(i) => (name, Ok(i.options.into_iter().map(|o| o.name).collect())),
            Err(e) => (name, Err(e.to_string())),
        })
        .collect())
}

fn dir(root: &Path) -> PathBuf {
    Project::new(root).orquesta().join("chains")
}

/// What each job starts from: its `after`, or the job before it if it says nothing. Each name must be
/// a job earlier in the list, so a journey cannot loop and the order is a valid order to create in.
fn resolve_after(path: &Path, jobs: &[RawJob]) -> Result<Vec<Vec<String>>, Error> {
    let mut out = Vec::with_capacity(jobs.len());
    for (i, j) in jobs.iter().enumerate() {
        let from: Vec<String> = match &j.after {
            None => jobs[..i]
                .last()
                .map(|p| p.name.clone())
                .into_iter()
                .collect(),
            Some(names) => names.clone(),
        };
        for (k, a) in from.iter().enumerate() {
            let at = || (path.to_path_buf(), j.name.clone(), a.clone());
            if !jobs[..i].iter().any(|p| &p.name == a) {
                let (path, name, after) = at();
                return Err(Error::AfterNotBefore { path, name, after });
            }
            if from[..k].contains(a) {
                let (path, name, after) = at();
                return Err(Error::AfterRepeated { path, name, after });
            }
        }
        out.push(from);
    }
    Ok(out)
}

fn parse(path: &Path, name: &str, text: &str, known: &Known) -> Result<Chain, Error> {
    let raw: RawChain = serde_saphyr::from_str(text).map_err(|source| Error::Malformed {
        path: path.to_path_buf(),
        source: Box::new(source),
    })?;
    if raw.jobs.is_empty() {
        return Err(Error::NoJobs {
            path: path.to_path_buf(),
        });
    }
    let mut seen: Vec<&str> = Vec::new();
    for j in &raw.jobs {
        let here = || (path.to_path_buf(), j.name.clone());
        if !orquesta_domain::ids::valid_slug(&j.name) {
            return Err(Error::JobName {
                path: path.to_path_buf(),
                name: j.name.clone(),
            });
        }
        if seen.contains(&j.name.as_str()) {
            return Err(Error::JobRepeated {
                path: path.to_path_buf(),
                name: j.name.clone(),
            });
        }
        if j.task.as_ref().is_some_and(|t| t.trim().is_empty()) {
            return Err(Error::JobWithoutTask {
                path: path.to_path_buf(),
                name: j.name.clone(),
            });
        }
        match known.get(&j.intent) {
            None => {
                let (path, name) = here();
                return Err(Error::UnknownIntent {
                    path,
                    name,
                    intent: j.intent.clone(),
                });
            }
            Some(Err(reason)) => {
                let (path, name) = here();
                return Err(Error::UnusableIntent {
                    path,
                    name,
                    intent: j.intent.clone(),
                    reason: reason.clone(),
                });
            }
            Some(Ok(options)) => {
                if let Some(option) = j.options.iter().find(|o| !options.contains(o)) {
                    let (path, name) = here();
                    return Err(Error::UnknownOption {
                        path,
                        name,
                        intent: j.intent.clone(),
                        option: option.clone(),
                    });
                }
            }
        }
        seen.push(&j.name);
    }
    let after = resolve_after(path, &raw.jobs)?;
    Ok(Chain {
        name: name.to_string(),
        description: raw.description.trim().to_string(),
        source: text.to_string(),
        jobs: raw
            .jobs
            .into_iter()
            .zip(after)
            .map(|(j, after)| ChainJob {
                name: j.name,
                intent: j.intent,
                task: j.task.unwrap_or_else(|| "{task}".to_string()),
                options: j.options,
                after,
            })
            .collect(),
    })
}

/// The project's templates by name, each valid or with the reason it is not. One that cannot be read
/// does not hide the others (a file that cannot be read at all is an error). Empty if the project has no `.orquesta/chains/`.
pub fn list(root: &Path) -> R<Vec<(String, Result<Chain, Error>)>> {
    let found = crate::templates::files::own_files(&dir(root))?;
    let known = known(root)?;
    found
        .into_iter()
        .map(|(name, path)| {
            let chain = if orquesta_domain::ids::valid_slug(&name) {
                // Read without following links (`own_source`): one such file is invalid; it does not
                // hide the others.
                match crate::templates::files::own_source(
                    root,
                    crate::templates::files::Kind::Journey,
                    &name,
                )? {
                    Some(text) => parse(&path, &name, &text, &known),
                    None => Err(Error::NotPlain { path: path.clone() }),
                }
            } else {
                Err(Error::Name { name: name.clone() })
            };
            Ok((name, chain))
        })
        .collect()
}

/// What `text` would be as the journey template `name`: the template, or the reason it cannot be
/// used. The same loader as [`list`], so a text that passes here is one the list will accept.
pub fn check(root: &Path, name: &str, text: &str) -> R<Result<Chain, Error>> {
    let path = dir(root).join(format!("{name}.yaml"));
    Ok(parse(&path, name, text, &known(root)?))
}

/// One template, or the reason it cannot be used.
///
/// Why it returns `R` and not `Result<_, Error>`: a folder that cannot be read is a real error and must
/// not look like "there is no such template".
pub fn read(root: &Path, name: &str) -> R<Chain> {
    match list(root)?.into_iter().find(|(n, _)| n == name) {
        Some((_, chain)) => Ok(chain?),
        None => Err(Error::Unknown {
            name: name.to_string(),
            dir: dir(root),
        }
        .into()),
    }
}

/// A name for a journey from its task: lowercase words joined with hyphens, at most 30 characters.
/// `None` if the task has nothing to make a name of (no letters or numbers).
pub fn name_from(task: &str) -> Option<String> {
    let words: Vec<String> = task
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && w.is_ascii())
        .map(str::to_ascii_lowercase)
        .collect();
    let joined = words.join("-");
    let cut = joined.get(..30).unwrap_or(&joined).trim_end_matches('-');
    (!cut.is_empty()).then(|| cut.to_string())
}

/// The ids the journey's jobs would have: `<name>-<job>`.
pub fn ids(chain: &Chain, name: &str) -> R<Vec<orquesta_core::JobId>> {
    if !orquesta_domain::ids::valid_slug(name) {
        return Err(Error::Name {
            name: name.to_string(),
        }
        .into());
    }
    chain
        .jobs
        .iter()
        .map(|j| crate::job::verify_id(&format!("{name}-{}", j.name)))
        .collect()
}

/// What a journey is made for: its name (the prefix of the ids), what the person wants done, and the
/// module label the jobs carry, if any.
pub struct Journey<'a> {
    pub name: &'a str,
    pub task: &'a str,
    pub module: Option<&'a str>,
    /// A job of this project the journey continues: its first job starts from it.
    pub after: Option<&'a str>,
    /// Where the templates (intents, baselines) are read from when the jobs go to a worktree of the
    /// project: a worktree only has what git tracks, and the journey was checked against the project.
    pub templates_from: Option<&'a Path>,
}

/// A job a journey made, and whether its intent had to start as another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub id: String,
    pub degraded: Option<Degraded>,
}

/// The plan of each job of the journey for `task`, read from the project at `root`. It is what a caller
/// runs first to know that creating will not fail on the task or the templates, before it makes
/// anything (a worktree, say) that creating would leave behind.
pub fn plans(
    root: &Path,
    chain: &Chain,
    task: &str,
    (harness, model): (Harness, &str),
) -> R<Plans> {
    if task.trim().is_empty() {
        return Err(Error::EmptyTask.into());
    }
    chain
        .jobs
        .iter()
        .map(|j| {
            let task = j.task.replace("{task}", task.trim());
            intents::plan_for(root, &j.intent, &j.options, &task, (harness, model))
        })
        .collect()
}

/// Creates the journey's jobs in the project at `root`, each linked to the one before it, running
/// nothing. Nothing is left if one of the ids is taken, a plan cannot be written, or a job cannot be made.
pub fn create(
    owner: &orquesta_core::Owner,
    root: &Path,
    chain: &Chain,
    journey: &Journey<'_>,
    (harness, model): (Harness, &str),
    origin: &Origin,
) -> R<Vec<Created>> {
    let ids = ids(chain, journey.name)?;
    for id in &ids {
        if Project::new(root).job(id).dir().exists() {
            return Err(Error::JobExists { id: id.to_string() }.into());
        }
    }
    if let Some(after) = journey.after {
        crate::links::resolve_part_of(root, &[after.to_string()])?;
    }
    // Every plan is written before any job exists: one that cannot be leaves nothing behind.
    let plans = plans(
        journey.templates_from.unwrap_or(root),
        chain,
        journey.task,
        (harness, model),
    )?;
    let jobs = ids;
    // The jobs are new proposals (nothing ran): if one cannot be made, the ones made before go too, so
    // a journey is all or nothing even for what only shows when a job is written.
    make_jobs(owner, root, (chain, journey), (plans, &jobs), origin).inspect_err(|_| {
        for job in &jobs {
            fs::remove_dir_all(Project::new(root).job(job).dir()).ignore(Discard::Cleanup); // ignored: best-effort cleanup
        }
    })
}

pub type Plans = Vec<(String, Option<Degraded>)>;

fn make_jobs(
    owner: &orquesta_core::Owner,
    root: &Path,
    (chain, journey): (&Chain, &Journey<'_>),
    (plans, jobs): (Plans, &[orquesta_core::JobId]),
    origin: &Origin,
) -> R<Vec<Created>> {
    let mut made = Vec::new();
    for (i, ((text, degraded), jid)) in plans.into_iter().zip(jobs).enumerate() {
        // The job keeps the intent it really started as: the fallback's when it degraded.
        let intent = degraded
            .as_ref()
            .map_or(chain.jobs[i].intent.as_str(), |d| d.used.as_str());
        crate::job::propose_from_intent(owner, root, jid, &text, (journey.module, intent))?;
        // A job that starts from none starts from the job the journey continues, if there is one.
        let mut before: Vec<String> = chain.jobs[i]
            .after
            .iter()
            .filter_map(|a| chain.jobs.iter().position(|j| &j.name == a))
            .map(|k| jobs[k].to_string())
            .collect();
        if before.is_empty() {
            before.extend(journey.after.map(str::to_string));
        }
        if !before.is_empty() {
            let before = crate::links::resolve_part_of(root, &before)?;
            crate::job::link_existing(owner, root, jid, &before, false, origin)?;
        }
        made.push(Created {
            id: jid.to_string(),
            degraded,
        });
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TWO: &str = "description: Understand and implement\njobs:\n  - {name: understanding, intent: investigate, task: \"Look into {task}\"}\n  - {name: implementation, intent: build, options: [tdd]}\n";

    fn project(chains: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta/chains")).unwrap();
        for (n, t) in chains {
            fs::write(d.path().join(format!(".orquesta/chains/{n}.yaml")), t).unwrap();
        }
        d
    }

    #[test]
    fn the_templates_are_listed_valid_or_with_the_reason_they_are_not() {
        let d = project(&[
            ("two", TWO),
            ("broken", "jobs: []\n"),
            ("typo", "jobs:\n  - {name: a, intent: build, wrties: []}\n"),
            (
                "twice",
                "jobs:\n  - {name: a, intent: build}\n  - {name: a, intent: fix}\n",
            ),
            (
                "empty-task",
                "jobs:\n  - {name: a, intent: build, task: \" \"}\n",
            ),
            ("ghost", "jobs:\n  - {name: a, intent: ghost}\n"),
            (
                "option",
                "jobs:\n  - {name: a, intent: build, options: [nope]}\n",
            ),
            ("no-intent", "jobs:\n  - {name: a, task: x}\n"),
        ]);
        // An own intent that is invalid cannot be used by a journey either.
        fs::create_dir_all(d.path().join(".orquesta/intents")).unwrap();
        fs::write(
            d.path().join(".orquesta/intents/bad.yaml"),
            "label: B\nsteps: []\n",
        )
        .unwrap();
        fs::write(
            d.path().join(".orquesta/chains/uses-bad.yaml"),
            "jobs:\n  - {name: a, intent: bad}\n",
        )
        .unwrap();
        let found = list(d.path()).unwrap();
        let by = |n: &str| found.iter().find(|(x, _)| x == n).unwrap().1.as_ref();
        let two = by("two").unwrap();
        assert_eq!(two.description, "Understand and implement");
        assert_eq!(two.jobs[0].task, "Look into {task}");
        assert_eq!(two.jobs[1].task, "{task}");
        assert_eq!(two.jobs[1].options, ["tdd"]);
        for (name, said) in [
            ("broken", "needs at least one job"),
            ("typo", "wrties"),
            ("twice", "is repeated"),
            ("empty-task", "empty `task`"),
            ("ghost", "intent `ghost`, which does not exist"),
            ("option", "option `nope`"),
            ("no-intent", "intent"),
            ("uses-bad", "cannot be used"),
        ] {
            let e = by(name).unwrap_err().to_string();
            assert!(
                e.contains(&format!("{name}.yaml")) && e.contains(said),
                "{name}: {e}"
            );
        }
        assert!(list(project(&[]).path()).unwrap().is_empty());
        assert!(matches!(
            read(d.path(), "nope"),
            Err(crate::Error::Chains(Error::Unknown { .. }))
        ));
    }

    #[test]
    fn a_name_comes_from_the_task() {
        assert_eq!(name_from("Add a login!").unwrap(), "add-a-login");
        assert_eq!(
            name_from("Understand how the payments center settles accounts at night").unwrap(),
            "understand-how-the-payments-ce"
        );
        assert_eq!(name_from("¿Y esto?").unwrap(), "y-esto");
        assert!(name_from("¿¿??").is_none());
        let c = parse(
            Path::new("x.yaml"),
            "two",
            TWO,
            &known(project(&[]).path()).unwrap(),
        )
        .unwrap();
        let made: Vec<String> = ids(&c, "centers")
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(made, ["centers-understanding", "centers-implementation"]);
        assert!(ids(&c, "Bad Name").is_err());
    }

    #[test]
    fn creating_a_journey_makes_linked_proposed_jobs_with_the_plan_of_their_intent() {
        let d = project(&[("two", TWO)]);
        let root = d.path();
        let chain = read(root, "two").unwrap();
        let owner = orquesta_core::Owner::for_test();
        let origin = Origin::cli();
        let journey = Journey {
            name: "centers",
            task: "the payments center",
            module: Some("payments"),
            after: None,
            templates_from: None,
        };
        let made = create(
            &owner,
            root,
            &chain,
            &journey,
            (Harness::Claude, "m"),
            &origin,
        )
        .unwrap();
        let ids: Vec<&str> = made.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["centers-understanding", "centers-implementation"]);
        assert!(made.iter().all(|c| c.degraded.is_none()));

        let load = |i: &str| crate::job::load(root, &crate::job::verify_id(i).unwrap()).unwrap();
        let (first, second) = (load(ids[0]), load(ids[1]));
        // Proposed, not approved, not run: nothing was launched.
        assert_eq!(first.stage(), orquesta_domain::job::Stage::Proposal);
        assert_eq!(second.stage(), orquesta_domain::job::Stage::Proposal);
        assert_eq!(first.module.as_deref(), Some("payments"));
        assert!(first.part_of.is_empty());
        assert_eq!(second.part_of.len(), 1);
        assert_eq!(second.part_of[0].job, "centers-understanding");
        // Each job has the steps of its intent (`tdd` of the second one included).
        let steps = |i: &str| -> Vec<String> {
            let text = crate::job::queries::plan_text(
                root,
                &crate::job::verify_id(i).unwrap(),
                "combination.yaml",
            )
            .unwrap()
            .unwrap();
            let c = crate::combination::read(root, &text).unwrap();
            c.steps().iter().map(|p| p.name.clone()).collect()
        };
        assert_eq!(steps(ids[0]), ["ideas", "map", "approve-map", "research"]);
        assert_eq!(steps(ids[1]), ["tests", "author", "review"]);
        assert!(
            first.task.contains("Look into the payments center")
                || first.task.contains("the payments center")
        );

        // The same name again would replace nothing: refused whole.
        let e = create(
            &owner,
            root,
            &chain,
            &journey,
            (Harness::Claude, "m"),
            &origin,
        );
        assert!(e.unwrap_err().to_string().contains("already exists"));
        // A journey without a task is refused before anything is made.
        let none = Journey {
            name: "other",
            task: " ",
            module: None,
            after: None,
            templates_from: None,
        };
        assert!(create(&owner, root, &chain, &none, (Harness::Claude, "m"), &origin).is_err());
        assert!(
            !Project::new(root)
                .job(&crate::job::verify_id("other-understanding").unwrap())
                .dir()
                .exists()
        );
    }

    const BRANCHING: &str = "jobs:
  - {name: design, intent: investigate}
  - {name: contracts, intent: build}
  - {name: front, intent: build, after: [contracts]}
  - {name: back, intent: build, after: [contracts]}
  - {name: other, intent: build, after: []}
  - {name: release, intent: build, after: [front, back]}
";

    #[test]
    fn a_job_starts_from_the_one_before_it_unless_after_says_otherwise() {
        let d = project(&[("two", TWO), ("tree", BRANCHING)]);
        let after =
            |c: &Chain| -> Vec<Vec<String>> { c.jobs.iter().map(|j| j.after.clone()).collect() };
        let none: Vec<String> = Vec::new();
        assert_eq!(
            after(&read(d.path(), "two").unwrap()),
            [none.clone(), vec!["understanding".to_string()]]
        );
        let names = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            after(&read(d.path(), "tree").unwrap()),
            [
                none.clone(),
                names(&["design"]),
                names(&["contracts"]),
                names(&["contracts"]),
                none,
                names(&["front", "back"]),
            ]
        );
    }

    #[test]
    fn after_names_only_jobs_that_come_before_and_once() {
        let d = project(&[
            (
                "ghost",
                "jobs:\n  - {name: a, intent: build, after: [nope]}\n",
            ),
            (
                "itself",
                "jobs:\n  - {name: a, intent: build}\n  - {name: b, intent: build, after: [b]}\n",
            ),
            (
                "later",
                "jobs:\n  - {name: a, intent: build, after: [b]}\n  - {name: b, intent: build}\n",
            ),
            (
                "twice",
                "jobs:\n  - {name: a, intent: build}\n  - {name: b, intent: build, after: [a, a]}\n",
            ),
        ]);
        let found = list(d.path()).unwrap();
        let said = |n: &str| {
            found
                .iter()
                .find(|(x, _)| x == n)
                .unwrap()
                .1
                .as_ref()
                .unwrap_err()
                .to_string()
        };
        for n in ["ghost", "itself", "later"] {
            assert!(said(n).contains("not a job before it"), "{n}: {}", said(n));
        }
        assert!(said("ghost").contains("`nope`") && said("later").contains("`b`"));
        assert!(said("twice").contains("`a` twice"), "{}", said("twice"));
    }

    #[test]
    fn creating_a_branching_journey_links_each_job_to_the_ones_it_starts_from() {
        let d = project(&[("tree", BRANCHING)]);
        let root = d.path();
        let chain = read(root, "tree").unwrap();
        let (owner, origin, agent) = (
            orquesta_core::Owner::for_test(),
            Origin::cli(),
            (Harness::Claude, "m"),
        );
        let base = Journey {
            name: "base",
            task: "x",
            module: None,
            after: None,
            templates_from: None,
        };
        create(&owner, root, &chain, &base, agent, &origin).unwrap();
        // A second journey continues the first one: the jobs that start from none start from it.
        let next = Journey {
            name: "n",
            task: "y",
            module: None,
            after: Some("base-release"),
            templates_from: None,
        };
        create(&owner, root, &chain, &next, agent, &origin).unwrap();
        let origins = |prefix: &str, j: &str| -> Vec<String> {
            let t = crate::job::load(
                root,
                &crate::job::verify_id(&format!("{prefix}-{j}")).unwrap(),
            )
            .unwrap();
            let mut v: Vec<String> = t.part_of.iter().map(|o| o.job.clone()).collect();
            v.sort();
            v
        };
        let strs = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(origins("base", "design").is_empty());
        assert_eq!(origins("base", "front"), strs(&["base-contracts"]));
        assert_eq!(origins("base", "back"), strs(&["base-contracts"]));
        assert!(origins("base", "other").is_empty());
        assert_eq!(
            origins("base", "release"),
            strs(&["base-back", "base-front"])
        );
        assert_eq!(origins("n", "design"), strs(&["base-release"]));
        assert_eq!(origins("n", "other"), strs(&["base-release"]));
        assert_eq!(origins("n", "release"), strs(&["n-back", "n-front"]));
        // Each job keeps the intent it started from, so the journey view can name it.
        let intent_of = |id: &str| {
            crate::job::load(root, &crate::job::verify_id(id).unwrap())
                .unwrap()
                .intent
        };
        assert_eq!(intent_of("base-design").as_deref(), Some("investigate"));
        assert_eq!(intent_of("base-front").as_deref(), Some("build"));
    }

    #[test]
    fn a_journey_can_continue_a_job_that_exists() {
        let d = project(&[("two", TWO)]);
        let root = d.path();
        let chain = read(root, "two").unwrap();
        let owner = orquesta_core::Owner::for_test();
        let (origin, agent) = (Origin::cli(), (Harness::Claude, "m"));
        let first = Journey {
            name: "base",
            task: "x",
            module: None,
            after: None,
            templates_from: None,
        };
        create(&owner, root, &chain, &first, agent, &origin).unwrap();
        let next = Journey {
            name: "more",
            task: "y",
            module: None,
            after: Some("base-implementation"),
            templates_from: None,
        };
        create(&owner, root, &chain, &next, agent, &origin).unwrap();
        let load = |i: &str| crate::job::load(root, &crate::job::verify_id(i).unwrap()).unwrap();
        let started = load("more-understanding");
        assert_eq!(started.part_of.len(), 1);
        assert_eq!(started.part_of[0].job, "base-implementation");
        // An origin that does not exist is refused before anything is made.
        let ghost = Journey {
            name: "lost",
            task: "z",
            module: None,
            after: Some("nope"),
            templates_from: None,
        };
        assert!(create(&owner, root, &chain, &ghost, agent, &origin).is_err());
        assert!(
            !Project::new(root)
                .job(&crate::job::verify_id("lost-understanding").unwrap())
                .dir()
                .exists()
        );
    }

    #[test]
    fn a_job_whose_intent_needs_tests_says_it_started_as_its_fallback() {
        let d = project(&[("bug", "jobs:\n  - {name: fix, intent: fix}\n")]);
        let chain = read(d.path(), "bug").unwrap();
        let owner = orquesta_core::Owner::for_test();
        let journey = Journey {
            name: "b",
            task: "it drops",
            module: None,
            after: None,
            templates_from: None,
        };
        let made = create(
            &owner,
            d.path(),
            &chain,
            &journey,
            (Harness::Claude, "m"),
            &Origin::cli(),
        )
        .unwrap();
        let said = made[0].degraded.as_ref().unwrap();
        assert_eq!((said.asked.as_str(), said.used.as_str()), ("fix", "build"));
    }

    #[test]
    fn a_journey_whose_second_job_cannot_be_made_leaves_no_job_behind() {
        let d = project(&[("two", TWO)]);
        let root = d.path();
        let chain = read(root, "two").unwrap();
        let dir = |id: &str| {
            Project::new(root)
                .job(&crate::job::verify_id(id).unwrap())
                .dir()
        };
        let second = dir("c-implementation");
        // A dangling link where the second job goes: it does not "exist", but nothing can be made there.
        fs::create_dir_all(second.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(root.join("nowhere"), &second).unwrap();
        let journey = Journey {
            name: "c",
            task: "t",
            module: None,
            after: None,
            templates_from: None,
        };
        let made = create(
            &orquesta_core::Owner::for_test(),
            root,
            &chain,
            &journey,
            (Harness::Claude, "m"),
            &Origin::cli(),
        );
        assert!(
            made.discard(Discard::NotTheShape).is_none(),
            "the journey must fail"
        );
        assert!(
            !dir("c-understanding").exists(),
            "the first job is not left behind"
        );
    }

    #[test]
    fn plans_refuse_an_empty_task_and_can_be_read_from_the_project_the_jobs_do_not_live_in() {
        let (source, target) = (project(&[("two", TWO)]), project(&[]));
        let chain = read(source.path(), "two").unwrap();
        let agent = (Harness::Claude, "m");
        assert!(matches!(
            plans(source.path(), &chain, "  ", agent),
            Err(crate::Error::Chains(Error::EmptyTask))
        ));
        assert_eq!(plans(source.path(), &chain, "t", agent).unwrap().len(), 2);
        // An own intent exists in the project but not in the worktree (git does not track it).
        let quick = "label: Q\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n  - {name: review, session: new, task: r, shape: review, writes: [.orquesta-review/review/]}\n";
        fs::create_dir_all(source.path().join(".orquesta/intents")).unwrap();
        fs::write(source.path().join(".orquesta/intents/quick.yaml"), quick).unwrap();
        let own = read_own(&source);
        let journey = Journey {
            name: "c",
            task: "t",
            module: None,
            after: None,
            templates_from: Some(source.path()),
        };
        let made = create(
            &orquesta_core::Owner::for_test(),
            target.path(),
            &own,
            &journey,
            agent,
            &Origin::cli(),
        )
        .unwrap();
        assert_eq!(made.len(), 1);
        // Read from the target alone, the same journey cannot be made.
        let alone = Journey {
            name: "d",
            templates_from: None,
            ..journey
        };
        let e = create(
            &orquesta_core::Owner::for_test(),
            target.path(),
            &own,
            &alone,
            agent,
            &Origin::cli(),
        );
        assert!(e.discard(Discard::NotTheShape).is_none());
    }

    fn read_own(source: &tempfile::TempDir) -> Chain {
        fs::write(
            source.path().join(".orquesta/chains/own.yaml"),
            "jobs:\n  - {name: one, intent: quick}\n",
        )
        .unwrap();
        read(source.path(), "own").unwrap()
    }
}
