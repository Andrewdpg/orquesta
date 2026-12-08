//! The operator's global preferences, in `~/.config/orquesta/config.yaml`. The CLI flags take
//! precedence; whatever is missing comes from here. An unknown key is an error so that a typo is not ignored.

use crate::credentials;
use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::harness::Harness;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub harness: Option<Harness>,
    #[serde(default)]
    pub model: Option<String>,
    /// How many agents of a fan-out run at the same time. Without this, the engine's default value.
    #[serde(default)]
    pub parallel: Option<usize>,
    /// How many tools a step can use before it halts; 0 is no cap.
    #[serde(default)]
    pub max_tools: Option<usize>,
    /// The language agents respond in. Without it, they respond in the one the person writes in.
    #[serde(default)]
    pub language: Option<orquesta_core::Locale>,
}

/// The default tool cap per step if nobody says otherwise. A subscription has no USD cost to stop an
/// agent that wanders off track: this cap is the equivalent brake.
pub const MAX_TOOLS: usize = 600;

/// The tool cap per step: `ORQUESTA_MAX_TOOLS`, the global config or
/// [`MAX_TOOLS`]. `None` is no cap (the value 0).
pub fn max_tools() -> Option<usize> {
    let config = match path().and_then(|r| read_in(&r)) {
        Ok(c) => c.max_tools,
        Err(e) => {
            eprintln!("notice: cannot read max_tools from the global config: {e}");
            None
        }
    };
    max_tools_of(
        std::env::var("ORQUESTA_MAX_TOOLS").discard(Discard::Accessory),
        config,
    )
}

fn max_tools_of(environment: Option<String>, config: Option<usize>) -> Option<usize> {
    let n = environment
        .and_then(|v| v.trim().parse().discard(Discard::NotTheShape))
        .or(config)
        .unwrap_or(MAX_TOOLS);
    (n > 0).then_some(n)
}

pub fn path() -> R<PathBuf> {
    Ok(credentials::dir()?.join("config.yaml"))
}

fn read_in(path: &Path) -> R<Config> {
    let Some(text) = orquesta_core::file::read_text(path).if_exists()? else {
        return Ok(Config::default());
    };
    serde_saphyr::from_str(&text).map_err(|source| Error::MalformedConfig {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

/// The global config's concurrency cap, if there is one. The flags and the environment take precedence
/// over this. If the config cannot be read, it is reported and the engine's default value is used.
pub fn parallel() -> Option<usize> {
    match path().and_then(|r| parallel_in(&r)) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("notice: cannot read the parallel setting from the global config: {e}");
            None
        }
    }
}

/// The language of the global config, if there is one. If it cannot be read, it is reported and
/// the agent responds in the person's language.
pub fn language() -> Option<orquesta_core::Locale> {
    match path().and_then(|r| read_in(&r)) {
        Ok(c) => c.language,
        Err(e) => {
            eprintln!("notice: cannot read the language from the global config: {e}");
            None
        }
    }
}

pub fn parallel_in(path: &Path) -> R<Option<usize>> {
    Ok(read_in(path)?.parallel)
}

/// The raw value of `ORQUESTA_PARALLEL`, if set. Whoever calls it interprets it.
pub fn parallel_env() -> Option<String> {
    std::env::var("ORQUESTA_PARALLEL").discard(Discard::Accessory)
}

/// Effective harness and model. If both flags are given, the config is not touched; whatever is missing
/// comes from there.
pub fn resolve(harness: Option<Harness>, model: Option<&str>) -> R<(Harness, String)> {
    if let (Some(a), Some(m)) = (harness, model.filter(|m| !m.trim().is_empty())) {
        return Ok((a, m.to_string()));
    }
    resolve_in(&path()?, harness, model)
}

fn resolve_in(path: &Path, harness: Option<Harness>, model: Option<&str>) -> R<(Harness, String)> {
    if let (Some(a), Some(m)) = (harness, model.filter(|m| !m.trim().is_empty())) {
        return Ok((a, m.to_string()));
    }
    let c = read_in(path)?;
    let harness = harness.or(c.harness);
    let model = model
        .map(str::to_string)
        .or(c.model)
        .filter(|m| !m.trim().is_empty());
    match (harness, model) {
        (Some(a), Some(m)) => Ok((a, m)),
        (None, Some(_)) => Err(Error::MissingHarness {
            path: path.to_path_buf(),
        }),
        (Some(_), None) => Err(Error::MissingModel {
            path: path.to_path_buf(),
        }),
        (None, None) => Err(Error::MissingHarnessAndModel {
            path: path.to_path_buf(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(d: &tempfile::TempDir, text: &str) -> PathBuf {
        let path = d.path().join("config.yaml");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn config_supplies_missing_and_flags_win() {
        let d = tempfile::tempdir().unwrap();
        let path = write(
            &d,
            "harness: opencode\nmodel: openrouter/anthropic/claude-sonnet-5.5\n",
        );
        assert_eq!(
            resolve_in(&path, None, None).unwrap(),
            (
                Harness::Opencode,
                "openrouter/anthropic/claude-sonnet-5.5".into()
            )
        );
        assert_eq!(
            resolve_in(&path, Some(Harness::Claude), Some("sonnet")).unwrap(),
            (Harness::Claude, "sonnet".into())
        );
        assert_eq!(
            resolve_in(&path, Some(Harness::Claude), None).unwrap(),
            (
                Harness::Claude,
                "openrouter/anthropic/claude-sonnet-5.5".into()
            )
        );
    }

    #[test]
    fn max_tools_env_config_and_default() {
        assert_eq!(max_tools_of(None, None), Some(MAX_TOOLS));
        assert_eq!(max_tools_of(None, Some(50)), Some(50));
        assert_eq!(max_tools_of(Some("7".into()), Some(50)), Some(7));
        assert_eq!(max_tools_of(Some("0".into()), Some(50)), None);
        assert_eq!(max_tools_of(Some("x".into()), Some(0)), None);
    }

    #[test]
    fn global_config_supplies_parallel() {
        let d = tempfile::tempdir().unwrap();
        let path = write(&d, "parallel: 1\n");
        assert_eq!(parallel_in(&path).unwrap(), Some(1));
        assert_eq!(
            parallel_in(&d.path().join("does-not-exist.yaml")).unwrap(),
            None
        );
    }

    #[test]
    fn malformed_parallel_is_error_and_does_not_fall_to_default() {
        let d = tempfile::tempdir().unwrap();
        let path = write(&d, "parallel: two\n");
        let e = parallel_in(&path).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("malformed"),
            "{e}"
        );
    }

    #[test]
    fn unknown_key_is_error() {
        let d = tempfile::tempdir().unwrap();
        let path = write(&d, "harness: claude\nmodel: m\nunknown_key: typo\n");
        let e = resolve_in(&path, None, None).unwrap_err();
        assert!(
            e.message(orquesta_core::Locale::En).contains("malformed"),
            "{e}"
        );
    }

    #[test]
    fn with_both_flags_config_is_not_read() {
        let d = tempfile::tempdir().unwrap();
        let path = write(&d, "unknown_key: typo\n");
        assert_eq!(
            resolve_in(&path, Some(Harness::Opencode), Some("m")).unwrap(),
            (Harness::Opencode, "m".into())
        );
    }

    #[test]
    fn without_config_and_flags_error_names_flags_and_path() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("config.yaml");
        let e = resolve_in(&path, None, None).unwrap_err();
        assert!(
            e.to_string().contains("--harness") && e.to_string().contains("--model"),
            "{e}"
        );
        assert!(e.to_string().contains(path.to_str().unwrap()), "{e}");
    }

    #[test]
    fn language_is_read_as_a_locale_and_an_unknown_one_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let path = write(&d, "language: es\n");
        assert_eq!(
            read_in(&path).unwrap().language,
            Some(orquesta_core::Locale::Es)
        );
        assert!(read_in(&write(&d, "language: klingon\n")).is_err());
        assert_eq!(read_in(&write(&d, "model: m\n")).unwrap().language, None);
    }
}
