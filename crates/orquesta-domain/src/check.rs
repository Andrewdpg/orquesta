//! The result expected from a command, run by orquesta and not by an agent. The data and the pure
//! rules live here; whoever runs it and stores its output is in `environment::check`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "CheckExpectation"))]
#[serde(rename_all = "lowercase")]
pub enum Wait {
    Pass,
    Failure,
    Code(i32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub name: String,
    pub command: String,
    pub wait: Wait,
}

/// 125–127: docker did not start or the command does not exist. That is not the failure that a test
/// measures, whatever the wait: if the command could not run, there is no result to compare.
pub fn not_ran(code: Option<i32>) -> bool {
    matches!(code, Some(125..=127))
}

/// `code` is `None` when the process died from a signal: that is never "pasa".
pub fn meets(wait: &Wait, code: Option<i32>) -> bool {
    match wait {
        Wait::Pass => code == Some(0),
        Wait::Failure => !matches!(code, Some(0)),
        Wait::Code(n) => code == Some(*n),
    }
}

impl orquesta_core::Message for Wait {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        match self {
            Wait::Pass => locale.pick("pass", "pasa").into(),
            Wait::Failure => locale.pick("fail", "falla").into(),
            Wait::Code(n) => locale.pick(format!("code {n}"), format!("código {n}")),
        }
    }
}

impl std::fmt::Display for Wait {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&orquesta_core::Message::message(
            self,
            orquesta_core::Locale::En,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Wait::*;

    #[test]
    fn complies_compares_code_with_expected() {
        assert!(meets(&Pass, Some(0)) && !meets(&Pass, Some(1)));
        assert!(meets(&Failure, Some(101)) && !meets(&Failure, Some(0)));
        assert!(meets(&Code(2), Some(2)) && !meets(&Code(2), Some(1)));
        assert!(meets(&Failure, None) && !meets(&Pass, None) && !meets(&Code(0), None));
    }

    #[test]
    fn did_not_run_recognizes_docker_and_missing_command_codes() {
        assert!(not_ran(Some(125)) && not_ran(Some(126)) && not_ran(Some(127)));
        assert!(!not_ran(Some(0)) && !not_ran(Some(1)) && !not_ran(None));
    }
}
