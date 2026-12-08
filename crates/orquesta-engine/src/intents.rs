//! Intent templates: how one job starts. *Build*, *Design*, *Fix* and *Investigate* ship in the binary; a project
//! adds its own in `.orquesta/intents/<name>.yaml`, and one with the same name replaces the built-in.
//!
//! The plan of an intent is written by orquesta from the template, not proposed by an agent: a rule in
//! a prompt is not a guarantee. It goes through the same rules floor as any plan, and it does so when
//! the template is loaded: one whose plan breaks a rule never becomes available, it is listed with
//! its reason, like an invalid chain.
//!
//! ```yaml
//! label: Fix
//! description: Fix a defect from its symptom
//! requires: tests          # without baselines that verify, the intent degrades…
//! fallback: build          # …to this one, and says so
//! next: [design, build]    # what the page suggests after it, the first one highlighted
//! options:                 # switches; steps use them with `when` / `unless`
//!   tdd: {label: Tests first, description: A failing test is written before the fix}
//! steps:                   # the plan; `{task}` is what the person wrote
//!   - {name: tests, session: new, task: "Reproduce: {task}", writes: [".", ".orquesta-instrument/"], instrument: true}
//!   - {name: author, session: new, task: "Fix: {task}", writes: ["."], measures: tests}
//!   - {name: review, session: new, task: "Review: {task}", shape: review, writes: [".orquesta-review/review/"]}
//! ```
//!
//! A step with `when: <option>` is in the plan only if the person turns that option on; one with
//! `unless: <option>` only if they do not. Harness and model are filled in when the plan is written:
//! a step with `role: explore` (or `review`, `fix`) takes the model the project's policy gives that
//! role (`models.by_role`), so the templates never name a model; any other step takes the job's.

pub mod error;
pub use error::Error;

use crate::R;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{RawCombination, RawStep};
use orquesta_domain::harness::Harness;
use orquesta_domain::models::{MODEL_ROLES, Policy};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The built-in templates, by name.
const BUILT_IN: [(&str, &str); 4] = [
    ("build", include_str!("intents/build.yaml")),
    ("design", include_str!("intents/design.yaml")),
    ("fix", include_str!("intents/fix.yaml")),
    ("investigate", include_str!("intents/investigate.yaml")),
];

/// Every subset of options is validated, so the count is bounded.
// ponytail: 2^6 plans per template at most; a project that needs more options is a project that
// needs its own intents.
const MAX_OPTIONS: usize = 6;

/// What an intent needs from the project to work as itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Requirement {
    /// Baselines that verify (`environment` or `checks` in `.orquesta/baselines.yaml`).
    Tests,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIntent {
    label: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    options: BTreeMap<String, RawOption>,
    /// Read as loose maps so `when` / `unless` can be taken out and the rest checked strictly:
    /// `#[serde(flatten)]` would let a misspelled field of a step through.
    steps: Vec<serde_json::Map<String, serde_json::Value>>,
    requires: Option<Requirement>,
    fallback: Option<String>,
    #[serde(default)]
    next: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOption {
    label: String,
    #[serde(default)]
    description: String,
}

/// A switch the person can turn on when starting a job with the intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntentOption {
    pub name: String,
    pub label: String,
    pub description: String,
}

/// One step of the template, as the plan will have it (the task still carries `{task}`).
#[derive(Debug, Clone, PartialEq)]
pub struct IntentStep {
    pub when: Option<String>,
    pub unless: Option<String>,
    /// The role whose model in the project's policy the step uses, if the policy sets one.
    pub role: Option<String>,
    pub step: RawStep,
}

impl IntentStep {
    fn included(&self, chosen: &[String]) -> bool {
        self.when.as_ref().is_none_or(|w| chosen.contains(w))
            && self.unless.as_ref().is_none_or(|u| !chosen.contains(u))
    }
}

/// An intent template, validated.
#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    pub name: String,
    pub label: String,
    pub description: String,
    pub options: Vec<IntentOption>,
    pub steps: Vec<IntentStep>,
    pub requires: Option<Requirement>,
    pub fallback: Option<String>,
    /// The intents the page suggests once a job of this one is done, in order of preference. Names that
    /// are not an available intent are skipped when showing them.
    pub next: Vec<String>,
    pub built_in: bool,
    /// The YAML the template was read from, for showing it.
    pub source: String,
}

impl Intent {
    /// Whether the project at `root` cannot satisfy what the intent requires, so a job started with it
    /// has to start with `fallback` instead. A baselines file that cannot be read counts as not
    /// satisfying it: no verification is guessed.
    pub fn degrades(&self, root: &Path) -> bool {
        match self.requires {
            None => false,
            Some(Requirement::Tests) => !matches!(
                crate::baselines::read(root),
                Ok(Some(b)) if b.verifies()
            ),
        }
    }

    /// The plan for `task` with those options on, as the text of a combination. Harness and model are
    /// the ones the job will use, except for a step with a `role` the policy has a model for; an
    /// approval step has none.
    pub fn plan(
        &self,
        task: &str,
        chosen: &[String],
        (harness, model): (Harness, &str),
        policy: &Policy,
    ) -> Result<String, Error> {
        if let Some(unknown) = chosen
            .iter()
            .find(|c| !self.options.iter().any(|o| &o.name == *c))
        {
            return Err(Error::UnknownOption {
                intent: self.name.clone(),
                option: unknown.clone(),
            });
        }
        let steps = self
            .steps
            .iter()
            .filter(|s| s.included(chosen))
            .map(|s| {
                let mut step = s.step.clone();
                if step.session.is_some() {
                    let by_role = s.role.as_deref().and_then(|r| policy.for_role(r));
                    step.harness
                        .get_or_insert(by_role.and_then(|r| r.harness).unwrap_or(harness));
                    step.model.get_or_insert_with(|| {
                        by_role.map_or(model, |r| r.model.as_str()).to_string()
                    });
                }
                if let Some(t) = step.task.as_mut() {
                    *t = t.replace("{task}", task.trim());
                }
                step
            })
            .collect();
        serde_saphyr::to_string(&RawCombination { steps }).map_err(|e| Error::Write {
            reason: e.to_string(),
        })
    }
}

fn dir(root: &Path) -> PathBuf {
    Project::new(root).orquesta().join("intents")
}

fn option_sets(options: &[IntentOption]) -> impl Iterator<Item = Vec<String>> + '_ {
    (0..1usize << options.len()).map(|mask| {
        options
            .iter()
            .enumerate()
            .filter(|(i, _)| mask >> i & 1 == 1)
            .map(|(_, o)| o.name.clone())
            .collect()
    })
}

fn intent_step(
    path: &Path,
    mut map: serde_json::Map<String, serde_json::Value>,
) -> Result<IntentStep, Error> {
    let name = map
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("?")
        .to_string();
    let bad = |reason: String| Error::Step {
        path: path.to_path_buf(),
        step: name.clone(),
        reason,
    };
    let mut option = |key: &str| match map.remove(key) {
        None => Ok(None),
        Some(serde_json::Value::String(o)) => Ok(Some(o)),
        Some(_) => Err(bad(format!("`{key}` is the name of an option"))),
    };
    let (when, unless, role) = (option("when")?, option("unless")?, option("role")?);
    if let Some(r) = role.as_deref().filter(|r| !MODEL_ROLES.contains(r)) {
        return Err(bad(format!(
            "`role: {r}` is not a role: use {}",
            MODEL_ROLES.join(", ")
        )));
    }
    let step: RawStep =
        serde_json::from_value(serde_json::Value::Object(map)).map_err(|e| bad(e.to_string()))?;
    if role.is_some() && step.session.is_none() {
        return Err(bad("`role` needs a step that runs an agent".to_string()));
    }
    Ok(IntentStep {
        when,
        unless,
        role,
        step,
    })
}

fn parse(
    path: &Path,
    name: &str,
    text: &str,
    built_in: bool,
    root: &Path,
) -> Result<Intent, Error> {
    let raw: RawIntent = serde_saphyr::from_str(text).map_err(|source| Error::Malformed {
        path: path.to_path_buf(),
        source: Box::new(source),
    })?;
    let here = || path.to_path_buf();
    if raw.steps.is_empty() {
        return Err(Error::NoSteps { path: here() });
    }
    if raw.options.len() > MAX_OPTIONS {
        return Err(Error::TooManyOptions {
            path: here(),
            max: MAX_OPTIONS,
        });
    }
    if let Some(bad) = raw
        .options
        .keys()
        .find(|k| !orquesta_domain::ids::valid_slug(k))
    {
        return Err(Error::OptionName {
            path: here(),
            name: bad.clone(),
        });
    }
    let steps = raw
        .steps
        .into_iter()
        .map(|m| intent_step(path, m))
        .collect::<Result<Vec<_>, _>>()?;
    for s in &steps {
        let mentioned = s.when.iter().chain(&s.unless);
        if let Some(option) = mentioned
            .into_iter()
            .find(|o| !raw.options.contains_key(*o))
        {
            return Err(Error::UndeclaredOption {
                path: here(),
                step: s.step.name.clone(),
                option: option.clone(),
            });
        }
    }
    if raw.requires.is_some() != raw.fallback.is_some() {
        return Err(Error::RequiresWithoutFallback { path: here() });
    }
    let intent = Intent {
        name: name.to_string(),
        label: raw.label.trim().to_string(),
        description: raw.description.trim().to_string(),
        options: raw
            .options
            .into_iter()
            .map(|(name, o)| IntentOption {
                name,
                label: o.label,
                description: o.description.trim().to_string(),
            })
            .collect(),
        steps,
        requires: raw.requires,
        fallback: raw.fallback,
        next: raw.next,
        built_in,
        source: text.to_string(),
    };
    check_plans(path, &intent, root)?;
    Ok(intent)
}

/// The rules floor, at load time: the plan of every combination of options has to be readable and
/// meet it, with placeholder values for what the person and the project fill in later.
fn check_plans(path: &Path, intent: &Intent, root: &Path) -> Result<(), Error> {
    for chosen in option_sets(&intent.options) {
        let with = if chosen.is_empty() {
            "with no options".to_string()
        } else {
            format!("with `{}`", chosen.join("`, `"))
        };
        let text = intent.plan(
            "task",
            &chosen,
            (Harness::Claude, "model"),
            &Policy::default(),
        )?;
        let c = crate::combination::read(root, &text).map_err(|source| Error::Plan {
            path: path.to_path_buf(),
            with: with.clone(),
            source: Box::new(source),
        })?;
        orquesta_domain::floor::check(&c).map_err(|errors| Error::Floor {
            path: path.to_path_buf(),
            with,
            errors,
        })?;
    }
    Ok(())
}

/// Valid and invalid intents apart, by name: a name is in one of them, and an own file replaces what
/// the built-ins or an earlier file put under its name.
#[derive(Default)]
struct Found {
    valid: BTreeMap<String, Intent>,
    invalid: BTreeMap<String, Error>,
}

impl Found {
    fn put(&mut self, name: &str, parsed: Result<Intent, Error>) {
        self.valid.remove(name);
        self.invalid.remove(name);
        match parsed {
            Ok(i) => {
                self.valid.insert(name.to_string(), i);
            }
            Err(e) => {
                self.invalid.insert(name.to_string(), e);
            }
        }
    }

    /// A `fallback` has to name an intent that is valid and does not require anything itself, so a job
    /// degrades at most once.
    fn check_fallbacks(&mut self) {
        let bad: Vec<(String, Error)> = self
            .valid
            .iter()
            .filter_map(|(n, i)| {
                let f = i.fallback.clone()?;
                let path = PathBuf::from(format!("intent `{n}`"));
                let Some(target) = self.valid.get(&f).filter(|t| t.requires.is_none()) else {
                    return Some((n.clone(), Error::BadFallback { path, name: f }));
                };
                let missing = i
                    .options
                    .iter()
                    .find(|o| !target.options.iter().any(|t| t.name == o.name))?;
                let option = missing.name.clone();
                Some((
                    n.clone(),
                    Error::FallbackLacksOption {
                        path,
                        name: f,
                        option,
                    },
                ))
            })
            .collect();
        for (name, error) in bad {
            self.valid.remove(&name);
            self.invalid.insert(name, error);
        }
    }

    fn into_list(self) -> Vec<(String, Result<Intent, Error>)> {
        let mut all: Vec<_> = (self.valid.into_iter().map(|(n, i)| (n, Ok(i))))
            .chain(self.invalid.into_iter().map(|(n, e)| (n, Err(e))))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }
}

/// The intents available in the project at `root` by name, each valid or with the reason it is not:
/// the built-ins, with the project's own over them. One that cannot be read does not hide the others
/// (a folder that cannot be read at all is an error).
// Why: every caller (`read`, `plan_for`, the chain checks) re-lists on purpose: the files are the only
// state, so a list kept between calls could go stale under an edit made from the page. The cost is four
// small built-ins plus the project's own files per call, one request at a time; cache by folder mtime
// only if a profile ever shows it.
pub fn list(root: &Path) -> R<Vec<(String, Result<Intent, Error>)>> {
    list_with(root, None)
}

/// Like [`list`], with `replace` (a name and a text) standing for the project's own file of that name,
/// whether or not it exists: what the list would say if that file were saved. It is how a template is
/// checked, with the loader and the rules floor, before it is written.
pub(crate) fn list_with(
    root: &Path,
    replace: Option<(&str, &str)>,
) -> R<Vec<(String, Result<Intent, Error>)>> {
    let mut found = Found::default();
    for (name, text) in BUILT_IN {
        let path = PathBuf::from(format!("built-in intent `{name}`"));
        found.put(name, parse(&path, name, text, true, root));
    }
    let mut own = crate::templates::files::own_files(&dir(root))?;
    if let Some((name, _)) = replace
        && !own.iter().any(|(n, _)| n == name)
    {
        own.push((name.to_string(), dir(root).join(format!("{name}.yaml"))));
    }
    for (name, path) in own {
        let intent = if orquesta_domain::ids::valid_slug(&name) {
            match own_text(root, &path, &name, replace)? {
                Ok(text) => parse(&path, &name, &text, false, root),
                Err(e) => Err(e),
            }
        } else {
            Err(Error::Name { name: name.clone() })
        };
        found.put(&name, intent);
    }
    found.check_fallbacks();
    Ok(found.into_list())
}

/// The text of the own file `path` (or what stands for it), or `NotPlain` if it is a link or not a
/// regular file (read without following links, see `templates::own_source`).
fn own_text(
    root: &Path,
    path: &Path,
    name: &str,
    replace: Option<(&str, &str)>,
) -> R<Result<String, Error>> {
    if let Some((n, text)) = replace
        && n == name
    {
        return Ok(Ok(text.to_string()));
    }
    Ok(
        crate::templates::files::own_source(root, crate::templates::files::Kind::Intent, name)?
            .ok_or_else(|| Error::NotPlain {
                path: path.to_path_buf(),
            }),
    )
}

/// `asked` needs tests and the project cannot verify anything, so the job started as `used`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Degraded {
    pub asked: String,
    pub used: String,
}

/// The plan of the intent `name` for `task` and, if the project lacks what the intent requires,
/// that of its fallback instead (said in the second part). One that cannot be used is an error.
pub fn plan_for(
    root: &Path,
    name: &str,
    options: &[String],
    task: &str,
    job: (Harness, &str),
) -> R<(String, Option<Degraded>)> {
    let asked = read(root, name)?;
    let (used, degraded) = match asked.fallback.as_deref().filter(|_| asked.degrades(root)) {
        Some(fallback) => (
            read(root, fallback)?,
            Some(Degraded {
                asked: name.to_string(),
                used: fallback.to_string(),
            }),
        ),
        None => (asked, None),
    };
    let policy = policy(root);
    Ok((used.plan(task, options, job, &policy)?, degraded))
}

/// The model policy of the project at `root`, whose `by_role` the steps with a `role` read.
pub fn policy(root: &Path) -> Policy {
    orquesta_env::models::read(root)
}

/// One intent, or the reason it cannot be used.
///
/// Why it returns `R` and not `Result<_, Error>`: a folder that cannot be read is a real error and must
/// not look like "there is no such intent".
pub fn read(root: &Path, name: &str) -> R<Intent> {
    match list(root)?.into_iter().find(|(n, _)| n == name) {
        Some((_, intent)) => Ok(intent?),
        None => Err(Error::Unknown {
            name: name.to_string(),
        }
        .into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project(intents: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta/intents")).unwrap();
        for (n, t) in intents {
            fs::write(d.path().join(format!(".orquesta/intents/{n}.yaml")), t).unwrap();
        }
        d
    }

    fn by<'a>(
        found: &'a [(String, Result<Intent, Error>)],
        name: &str,
    ) -> &'a Result<Intent, Error> {
        &found.iter().find(|(n, _)| n == name).unwrap().1
    }

    const QUICK: &str = "label: Quick\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n  - {name: review, session: new, task: r, shape: review, writes: [.orquesta-review/review/]}\n";
    const AUTHOR_ONLY: &str = "label: Quick\nsteps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n";

    #[test]
    fn the_built_ins_are_valid_and_a_project_without_own_intents_has_exactly_them() {
        let found = list(project(&[]).path()).unwrap();
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["build", "design", "fix", "investigate"]);
        for (n, i) in &found {
            assert!(
                i.is_ok(),
                "{n}: {:?}",
                i.as_ref().err().map(ToString::to_string)
            );
        }
        // No `.orquesta/intents/` at all is the same.
        let bare = tempfile::tempdir().unwrap();
        assert_eq!(list(bare.path()).unwrap().len(), 4);
    }

    #[test]
    fn build_has_the_tdd_option_and_it_adds_the_instrument_before_the_author() {
        let d = project(&[]);
        let build = read(d.path(), "build").unwrap();
        assert_eq!(build.options.len(), 1);
        assert_eq!(build.options[0].name, "tdd");
        let names = |chosen: &[String]| -> Vec<String> {
            let text = build
                .plan(
                    "add a login",
                    chosen,
                    (Harness::Claude, "m"),
                    &Policy::default(),
                )
                .unwrap();
            let c = crate::combination::read(d.path(), &text).unwrap();
            c.steps().iter().map(|p| p.name.clone()).collect()
        };
        assert_eq!(names(&[]), ["author", "review"]);
        assert_eq!(names(&["tdd".to_string()]), ["tests", "author", "review"]);
        let text = build
            .plan(
                "add a login",
                &[],
                (Harness::Claude, "m"),
                &Policy::default(),
            )
            .unwrap();
        assert!(text.contains("add a login"), "{text}");
        assert!(!text.contains("{task}"), "{text}");
        assert!(matches!(
            build.plan(
                "x",
                &["nope".to_string()],
                (Harness::Claude, "m"),
                &Policy::default()
            ),
            Err(Error::UnknownOption { .. })
        ));
    }

    #[test]
    fn a_template_says_what_to_suggest_after_it() {
        let d = project(&[]);
        assert_eq!(read(d.path(), "design").unwrap().next, ["build"]);
        assert!(read(d.path(), "build").unwrap().next.is_empty());
    }

    #[test]
    fn fix_requires_tests_and_degrades_to_build_without_baselines_that_verify() {
        let d = project(&[]);
        let fix = read(d.path(), "fix").unwrap();
        assert_eq!(fix.requires, Some(Requirement::Tests));
        assert_eq!(fix.fallback.as_deref(), Some("build"));
        assert!(fix.degrades(d.path()), "no baselines file");
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "checks:\n  - {name: tests, command: cargo test}\n",
        )
        .unwrap();
        assert!(!fix.degrades(d.path()), "a check that verifies");
        fs::write(
            d.path().join(".orquesta/baselines.yaml"),
            "guidelines: []\n",
        )
        .unwrap();
        assert!(fix.degrades(d.path()), "declared but nothing to verify");
        assert!(!read(d.path(), "build").unwrap().degrades(d.path()));
    }

    #[test]
    fn design_writes_only_its_answer_and_the_rules_floor_accepts_it() {
        let d = project(&[]);
        let i = read(d.path(), "design").unwrap();
        let text = i
            .plan(
                "add a login",
                &[],
                (Harness::Claude, "m"),
                &Policy::default(),
            )
            .unwrap();
        let c = crate::combination::read(d.path(), &text).unwrap();
        assert!(orquesta_domain::floor::check(&c).is_ok());
        assert!(c.steps().iter().all(|p| {
            orquesta_domain::combination::StepView::writes(p)
                .is_none_or(|w| w.iter().all(|x| x.starts_with(".orquesta-")))
        }));
    }

    #[test]
    fn investigate_writes_nothing_to_the_project() {
        let d = project(&[]);
        let i = read(d.path(), "investigate").unwrap();
        let text = i
            .plan(
                "is X safe?",
                &[],
                (Harness::Claude, "m"),
                &Policy::default(),
            )
            .unwrap();
        let c = crate::combination::read(d.path(), &text).unwrap();
        assert!(c.steps().iter().all(|p| {
            orquesta_domain::combination::StepView::writes(p)
                .is_none_or(|w| w.iter().all(|x| x.starts_with(".orquesta-")))
        }));
    }

    #[test]
    fn an_own_intent_replaces_the_built_in_of_the_same_name_and_adds_chips() {
        let d = project(&[("build", QUICK), ("quick", QUICK)]);
        let found = list(d.path()).unwrap();
        let build = by(&found, "build").as_ref().unwrap();
        assert!(!build.built_in);
        assert_eq!(build.label, "Quick");
        assert!(by(&found, "quick").is_ok());
        assert_eq!(found.len(), 5);
    }

    #[test]
    fn an_invalid_template_is_listed_with_its_reason_and_does_not_hide_the_others() {
        let d = project(&[
            (
                "typo",
                "label: T\nsteps:\n  - {name: a, session: new, task: x, wrties: []}\n",
            ),
            ("empty", "label: E\nsteps: []\n"),
            // The floor: an author that writes to the project with no review behind it.
            ("no-review", AUTHOR_ONLY),
            (
                "option",
                "label: O\nsteps:\n  - {name: a, when: nope, session: new, task: x, writes: [.orquesta-answer/]}\n",
            ),
            (
                "lonely",
                "label: L\nrequires: tests\nsteps:\n  - {name: a, session: new, task: x, writes: [.orquesta-answer/]}\n",
            ),
            (
                "fallback",
                "label: F\nrequires: tests\nfallback: ghost\nsteps:\n  - {name: a, session: new, task: x, writes: [.orquesta-answer/]}\n",
            ),
            ("Bad Name", AUTHOR_ONLY),
        ]);
        let found = list(d.path()).unwrap();
        for (name, said) in [
            ("typo", "wrties"),
            ("empty", "needs at least one step"),
            ("no-review", "rule 1"),
            ("option", "not declared in `options`"),
            ("lonely", "go together"),
            ("fallback", "fallback: ghost"),
        ] {
            let e = by(&found, name).as_ref().unwrap_err().to_string();
            assert!(e.contains(said), "{name}: {e}");
        }
        assert!(by(&found, "build").is_ok(), "the built-ins stay available");
        assert!(by(&found, "Bad Name").is_err());
    }

    #[test]
    fn a_broken_plan_of_one_option_is_found_at_load() {
        // Without `tdd` the author has no review; the floor is checked for every combination.
        let d = project(&[(
            "half",
            "label: H\noptions:\n  tdd: {label: T}\nsteps:\n  - {name: a, session: new, task: x, writes: [\".\"]}\n  - {name: r, when: tdd, session: new, task: r, shape: review, writes: [.orquesta-review/r/]}\n",
        )]);
        let e = by(&list(d.path()).unwrap(), "half")
            .as_ref()
            .unwrap_err()
            .to_string();
        assert!(e.contains("with no options") && e.contains("rule 1"), "{e}");
    }

    #[test]
    fn a_step_with_a_role_takes_the_model_of_the_policy_and_the_rest_the_jobs() {
        let d = project(&[]);
        fs::write(
            d.path().join(".orquesta/policy.yaml"),
            "models:\n  by_role:\n    review: {harness: agy, model: judge}\n    explore: cheap\n",
        )
        .unwrap();
        let (text, _) = plan_for(
            d.path(),
            "build",
            &[],
            "add a login",
            (Harness::Claude, "mine"),
        )
        .unwrap();
        let c = crate::combination::read(d.path(), &text).unwrap();
        let agent = |name: &str| {
            let step = c.steps().iter().find(|p| p.name == name).unwrap();
            let a = step.agent().unwrap();
            (a.harness, a.model.clone())
        };
        assert_eq!(agent("author"), (Harness::Claude, "mine".to_string()));
        assert_eq!(agent("review"), (Harness::Agy, "judge".to_string()));
        let (text, _) =
            plan_for(d.path(), "investigate", &[], "q", (Harness::Claude, "mine")).unwrap();
        assert!(text.matches("model: cheap").count() >= 2, "{text}");
    }

    #[test]
    fn a_role_has_to_be_known_and_belong_to_a_step_that_runs_an_agent() {
        let d = project(&[
            (
                "unknown",
                "label: U\nsteps:\n  - {name: a, role: author, session: new, task: x, writes: [\".\"]}\n",
            ),
            (
                "mute",
                "label: M\nsteps:\n  - {name: a, session: new, task: x, writes: [\".\"]}\n  - {name: ok, role: review, approves: a}\n",
            ),
        ]);
        let found = list(d.path()).unwrap();
        let e = by(&found, "unknown").as_ref().unwrap_err().to_string();
        assert!(e.contains("not a role"), "{e}");
        let e = by(&found, "mute").as_ref().unwrap_err().to_string();
        assert!(e.contains("runs an agent"), "{e}");
    }

    #[test]
    fn an_intent_that_degrades_to_one_without_its_options_is_invalid() {
        let steps = "steps:\n  - {name: author, session: new, task: \"{task}\", writes: [\".\"]}\n  - {name: review, session: new, task: r, shape: review, writes: [.orquesta-review/review/]}\n";
        let with = |fallback: &str| {
            format!(
                "label: A\nrequires: tests\nfallback: {fallback}\noptions:\n  tdd: {{label: Tests first}}\n{steps}"
            )
        };
        let d = project(&[
            ("plain", QUICK),
            ("to-plain", &with("plain")),
            ("to-build", &with("build")),
        ]);
        let found = list(d.path()).unwrap();
        // `plain` has no `tdd`: the job would lose what the person chose (or fail), so it is not offered.
        assert!(matches!(
            by(&found, "to-plain"),
            Err(Error::FallbackLacksOption { option, .. }) if option == "tdd"
        ));
        // `build` declares `tdd`: the choice survives the degrade.
        assert!(by(&found, "to-build").is_ok());
    }
}
