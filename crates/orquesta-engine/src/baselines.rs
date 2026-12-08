//! The project's baselines: what has to be in the environment and what has to pass for an author
//! step to be accepted. The result is decided by the exit code, not by the agent.

pub mod error;
pub use error::{Error, R};
use orquesta_core::paths;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::{CheckDetail, CheckExit, Last, Notice, Outcome};
use orquesta_domain::check::{Check, Wait};
use orquesta_env::check::{self, Failure};
use orquesta_env::origin::Origin;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// A command that has to pass, with the name it is reported under and whose log is looked up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct BaselineCheck {
    pub name: String,
    pub command: String,
    /// Project-relative files whose content decides whether an `environment` command has to run
    /// again (a lockfile, a `pom.xml`): while they and the command are the same, the job skips it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// Project-relative prefixes this check belongs to: with a job scope, it runs only if the scope's
    /// `inside` overlaps one of them. Empty means it always runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

/// `.orquesta/baselines.yaml`, from the operator. All keys are optional: a project without baselines
/// keeps working as it does today.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Baselines {
    #[serde(default)]
    pub environment: Vec<BaselineCheck>,
    #[serde(default)]
    pub checks: Vec<BaselineCheck>,
    #[serde(default)]
    pub guidelines: Vec<String>,
    #[serde(default = "default_attempts")]
    pub attempts: u32,
}

fn default_attempts() -> u32 {
    3
}

impl Baselines {
    /// The baselines that apply to a job with this scope: an entry with `paths` stays only if the
    /// scope's `inside` overlaps one of them (a scope without `inside` limits nothing).
    pub fn for_scope(&self, scope: &orquesta_domain::scope::Scope) -> Baselines {
        let applies = |c: &BaselineCheck| {
            c.paths.is_empty()
                || scope.inside.is_empty()
                || c.paths.iter().any(|p| {
                    scope.inside.iter().any(|i| {
                        Path::new(p.trim_end_matches('/')).starts_with(i.trim_end_matches('/'))
                            || Path::new(i.trim_end_matches('/'))
                                .starts_with(p.trim_end_matches('/'))
                    })
                })
        };
        Baselines {
            environment: self
                .environment
                .iter()
                .filter(|c| applies(c))
                .cloned()
                .collect(),
            checks: self.checks.iter().filter(|c| applies(c)).cloned().collect(),
            ..self.clone()
        }
    }

    /// Whether there is anything to run. Without environment or checks there is no possible verification.
    pub fn verifies(&self) -> bool {
        !self.environment.is_empty() || !self.checks.is_empty()
    }
}

/// `None` if the project has no `.orquesta/baselines.yaml`. A malformed file, an `attempts` of zero or a
/// guideline that does not exist are read errors: no replacement is guessed.
pub fn read(root: &Path) -> R<Option<Baselines>> {
    let p = orquesta_core::paths::Project::new(root).baselines();
    let Some(text) = orquesta_core::file::read_text(&p).if_exists()? else {
        return Ok(None);
    };
    from_text(root, &text).map(Some)
}

/// Validates a text as if it were `.orquesta/baselines.yaml`, with the same rule as the CLI.
pub fn from_text(root: &Path, text: &str) -> R<Baselines> {
    from_text_in(
        root,
        &orquesta_core::paths::Project::new(root).baselines(),
        text,
    )
}

/// The same validation, but with the path the text has: a proposal does not live in `.orquesta/`.
pub(crate) fn from_text_in(root: &Path, path: &Path, text: &str) -> R<Baselines> {
    let b: Baselines = serde_saphyr::from_str(text).map_err(|source| {
        crate::baselines::error::Error::MalformedBaselines {
            path: path.to_path_buf(),
            source: Box::new(source),
        }
    })?;
    if b.attempts == 0 {
        return Err(crate::baselines::error::Error::BaselineAttempts {
            path: path.to_path_buf(),
        });
    }
    for l in &b.guidelines {
        validate_guideline(root, l)?;
    }
    for c in b.environment.iter().chain(&b.checks) {
        for (field, values) in [("inputs", &c.inputs), ("paths", &c.paths)] {
            for v in values {
                relative_inside(v).ok_or_else(|| {
                    crate::baselines::error::Error::CheckPathRelative {
                        field,
                        check: c.name.clone(),
                        value: v.clone(),
                    }
                })?;
            }
        }
    }
    Ok(b)
}

/// `v` as a normalized relative path, or `None` if it is empty, absolute or climbs with `..`.
fn relative_inside(v: &str) -> Option<PathBuf> {
    let p = Path::new(v);
    if v.is_empty() || p.is_absolute() {
        return None;
    }
    let mut norm = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::Normal(x) => norm.push(x),
            _ => return None,
        }
    }
    Some(norm)
}

/// The key of an environment command: the command and the content of its `inputs`. `None` when it
/// declares none, or when one cannot be read as a plain file (a symlink the agent could have planted
/// is not followed): then the command always runs.
fn environment_key(root: &Path, c: &BaselineCheck) -> Option<u64> {
    if c.inputs.is_empty() {
        return None;
    }
    let mut text = c.command.clone();
    for i in &c.inputs {
        let path = root.join(relative_inside(i)?);
        let meta = std::fs::symlink_metadata(&path);
        if matches!(&meta, Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            text.push_str(&format!("\n{i}=absent"));
            continue;
        }
        // Unreadable or a link: nothing is known, so the command is not skipped.
        if meta.discard(Discard::SafeSide)?.file_type().is_symlink() {
            return None;
        }
        let bytes = orquesta_core::file::read_bytes(&path).for_view()?;
        text.push_str(&format!("\n{i}={}", orquesta_core::fnv_bytes(&bytes)));
    }
    Some(orquesta_core::fnv_bytes(text.as_bytes()))
}

/// Runs one environment command, unless it already succeeded in this job with the same key (the
/// command and its `inputs`): then nothing it depends on changed and it is not repeated.
fn run_environment(
    root: &Path,
    job_dir: &Path,
    label: &str,
    c: &BaselineCheck,
    origin: &Origin,
) -> Result<(), Failure> {
    let key = environment_key(root, c);
    let stamp = job_dir.join(format!(
        "env-{}.key",
        orquesta_core::fnv_bytes(c.name.as_bytes())
    ));
    if let Some(k) = key
        && orquesta_core::file::read_text(&stamp)
            .for_view()
            .is_some_and(|t| t.trim() == k.to_string())
    {
        return Ok(());
    }
    let comp = Check {
        name: c.name.clone(),
        command: c.command.clone(),
        wait: Wait::Pass,
    };
    check::run(
        root,
        job_dir,
        &paths::environment_log_name(label, &c.name),
        &comp,
        origin,
    )?;
    if let Some(k) = key {
        // Not being able to remember only costs running it again.
        let _ =
            orquesta_core::file::write_atomic(&stamp, &k.to_string()).discard(Discard::Accessory);
    }
    Ok(())
}

/// The `guidelines` paths belong to the project: relative, without `..` and existing. They can be a
/// file or a directory, unlike `--writes`.
fn validate_guideline(root: &Path, v: &str) -> R<()> {
    let p = Path::new(v);
    if v.is_empty() || p.is_absolute() {
        return Err(crate::baselines::error::Error::GuidelineRelative {
            value: v.to_string(),
        });
    }
    let mut norm = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::Normal(x) => norm.push(x),
            _ => {
                return Err(crate::baselines::error::Error::GuidelineOutside {
                    value: v.to_string(),
                });
            }
        }
    }
    if !root.join(&norm).exists() {
        return Err(crate::baselines::error::Error::GuidelineNotFound {
            value: v.to_string(),
        });
    }
    Ok(())
}

/// Runs the environment first, in order, and then the checks. It stops at the first failure: an
/// environment that is missing makes whatever a check measures meaningless, and a red check is
/// already enough to return the step to the author.
pub fn check(root: &Path, job_dir: &Path, label: &str, b: &Baselines, origin: &Origin) -> Outcome {
    check_with_failure(root, job_dir, label, b, origin).0
}

/// As [`check`], also returning the typed failure that left the baselines red.
pub fn check_with_failure(
    root: &Path,
    job_dir: &Path,
    label: &str,
    b: &Baselines,
    origin: &Origin,
) -> (Outcome, Option<Failure>) {
    check_except(root, job_dir, label, b, origin, &[])
}

/// As [`check_with_failure`], without the checks in `already_red`: they failed before the job
/// changed anything, so their red is the project's and does not judge the job.
pub fn check_except(
    root: &Path,
    job_dir: &Path,
    label: &str,
    b: &Baselines,
    origin: &Origin,
    already_red: &[String],
) -> (Outcome, Option<Failure>) {
    for c in &b.environment {
        if let Err(f) = run_environment(root, job_dir, label, c, origin) {
            return (
                Outcome::CouldNot {
                    reason: orquesta_core::Text::of(&f),
                    check: detail(&f),
                },
                Some(f),
            );
        }
    }
    for c in b.checks.iter().filter(|c| !already_red.contains(&c.name)) {
        let comp = Check {
            name: c.name.clone(),
            command: c.command.clone(),
            wait: Wait::Pass,
        };
        let log = paths::base_log_name(label, &c.name);
        match check::run(root, job_dir, &log, &comp, origin) {
            Ok(()) => {}
            Err(f) => {
                let (reason, check) = (orquesta_core::Text::of(&f), detail(&f));
                let outcome = if matches!(&f, Failure::NotMet { .. }) {
                    Outcome::NotMet { reason, check }
                } else {
                    Outcome::CouldNot { reason, check }
                };
                return (outcome, Some(f));
            }
        }
    }
    (Outcome::Pass, None)
}

/// The checks that fail on the tree as it is, all of them: unlike [`check`] it does not stop at the
/// first red, because it measures where the job starts. `None` if the environment cannot be set up
/// or a check cannot even be launched: then nothing is known, and nothing is excused.
pub fn red_checks(
    root: &Path,
    job_dir: &Path,
    label: &str,
    b: &Baselines,
    origin: &Origin,
) -> Option<Vec<CheckDetail>> {
    for c in &b.environment {
        // An environment that does not come up measures nothing: the safe side excuses no red.
        run_environment(root, job_dir, label, c, origin).discard(Discard::SafeSide)?;
    }
    let mut red = Vec::new();
    for c in &b.checks {
        let comp = Check {
            name: c.name.clone(),
            command: c.command.clone(),
            wait: Wait::Pass,
        };
        let log = paths::base_log_name(label, &c.name);
        if let Err(f) = check::run(root, job_dir, &log, &comp, origin) {
            red.push(detail(&f)?);
        }
    }
    Some(red)
}

/// What the reviewer has to know about the baselines: against which guidelines to review and how the
/// last check came out. It is added to its prompt; `--focus` is still for specific requests.
pub fn for_reviewer(b: &Baselines, last_run: Option<&Last>) -> String {
    let mut out = String::new();
    if !b.guidelines.is_empty() {
        let paths = b
            .guidelines
            .iter()
            .map(|r| format!("`{r}`"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "\n\nProject guidelines: {paths}. Review against them and, if a finding is about one, cite which."
        ));
    }
    if let Some(u) = last_run {
        let state = match &u.outcome {
            Outcome::Pass => "they pass".to_string(),
            Outcome::NotMet { reason, .. } => format!(
                "they do not comply: {}",
                reason.get(orquesta_core::Locale::En)
            ),
            Outcome::CouldNot { reason, .. } => format!(
                "they could not run: {}",
                reason.get(orquesta_core::Locale::En)
            ),
        };
        out.push_str(&format!(
            "\n\nThe last result of the project's baselines: {state}."
        ));
        let old = u.already_red_names();
        if !old.is_empty() {
            out.push_str(&format!(
                " These checks already failed before this job changed anything, so they are the project's problem and were not run to judge it: {}.",
                old.join(", ")
            ));
        }
    }
    out
}

/// The failed check as data, if the failure carries one (a check that could not even be launched has no exit).
fn detail(f: &Failure) -> Option<CheckDetail> {
    let (name, exited, tail) = match f {
        Failure::NotMet {
            name, exited, tail, ..
        } => (name, exited, tail.to_string()),
        Failure::CouldNotRun {
            name, exited, tail, ..
        } => (name, exited, tail.clone()),
        _ => return None,
    };
    Some(CheckDetail {
        name: name.clone(),
        exit: match exited {
            orquesta_env::error::Exit::Code(n) => CheckExit::Code(*n),
            orquesta_env::error::Exit::Signal => CheckExit::Signal,
        },
        tail,
    })
}

/// What the project still has to declare. A notice does not block: it is reported and the job goes on.
pub fn notices(root: &Path) -> Vec<Notice> {
    let mut out = Vec::new();
    // An unreadable file is not the same as a missing one: the real error will be given by whoever reads it.
    if let Some(b) = read(root).discard(Discard::View)
        && !b.is_some_and(|b| b.verifies())
    {
        out.push(Notice::NoChecks);
    }
    if !orquesta_core::paths::Project::new(root)
        .dockerfile()
        .exists()
    {
        out.push(Notice::NoDockerfile);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project(text: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".orquesta")).unwrap();
        fs::write(d.path().join(".orquesta/baselines.yaml"), text).unwrap();
        d
    }

    #[test]
    fn without_file_there_are_no_baselines() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read(d.path()).unwrap(), None);
    }

    #[test]
    fn attempts_by_default_is_three() {
        let d = project("checks:\n  - { name: x, command: 'true' }\n");
        assert_eq!(read(d.path()).unwrap().unwrap().attempts, 3);
    }

    #[test]
    fn attempts_zero_is_rejected() {
        let d = project("attempts: 0\n");
        let e = read(d.path()).unwrap_err();
        assert!(e.to_string().contains("intentos"), "{e}");
    }

    #[test]
    fn a_baseline_that_does_not_exist_is_named() {
        let d = project("guidelines: [NO.md]\n");
        let e = read(d.path()).unwrap_err();
        assert!(e.to_string().contains("NO.md"), "{e}");
    }

    #[test]
    fn an_unknown_key_is_rejected() {
        let d = project("comprobacion: []\n");
        assert!(read(d.path()).is_err());
    }

    #[test]
    fn baselines_from_text_validates_guidelines() {
        let d = tempfile::tempdir().unwrap();
        let e = from_text(d.path(), "guidelines: [NO.md]\n").unwrap_err();
        assert!(e.to_string().contains("NO.md"), "{e}");
    }
}
