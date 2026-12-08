//! The result of running the project's baselines. It is pure data: whoever runs them and saves their
//! output is in `orquesta-engine`.

use serde::{Deserialize, Serialize};

/// The result of running the baselines. Red is everything that did not pass, whether it failed or
/// could not run: these are two different things, which is why they are not collapsed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Outcome {
    Pass,
    NotMet {
        #[cfg_attr(feature = "ts", ts(type = "{ en: string, es: string }"))]
        reason: orquesta_core::Text,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<CheckDetail>,
    },
    CouldNot {
        #[cfg_attr(feature = "ts", ts(type = "{ en: string, es: string }"))]
        reason: orquesta_core::Text,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        check: Option<CheckDetail>,
    },
}

/// The check that left the baselines red, as data: whoever shows it chooses the language and the layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CheckDetail {
    pub name: String,
    pub exit: CheckExit,
    /// The last lines of the command's output.
    pub tail: String,
}

/// How a check's command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CheckExit {
    Code(i32),
    Signal,
}

/// What the project still has to declare. It does not block: it is reported and the job goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    NoChecks,
    NoDockerfile,
}

impl orquesta_core::Message for Notice {
    fn message(&self, locale: orquesta_core::Locale) -> String {
        match self {
            Self::NoChecks => locale.pick(
                "this project does not declare checks: its jobs are not verified",
                "este proyecto no declara comprobaciones: sus tareas no se verifican",
            ),
            Self::NoDockerfile => locale.pick(
                "there is no .orquesta/Dockerfile: the base image is used, without the project's toolchain",
                "no hay .orquesta/Dockerfile: se usa la imagen base, sin el toolchain del proyecto",
            ),
        }
        .into()
    }
}

impl Outcome {
    pub fn failing(&self) -> bool {
        !matches!(self, Outcome::Pass)
    }

    /// Why it is red; `None` if they pass.
    pub fn reason(&self) -> Option<&orquesta_core::Text> {
        match self {
            Outcome::Pass => None,
            Outcome::NotMet { reason, .. } | Outcome::CouldNot { reason, .. } => Some(reason),
        }
    }
}

/// The last thing checked in the job, and when it was checked. It is kept in `job.yaml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "BaselinesLast"))]
pub struct Last {
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(flatten))]
    pub outcome: Outcome,
    pub unix: u64,
    /// The checks that already failed when the job started, before it changed anything: the
    /// project's problem, not the job's. They are not run again to judge the job and no agent is
    /// sent to fix them. `None` while the start has not been measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub already_red: Option<Vec<CheckDetail>>,
}

impl Last {
    /// The names of the checks that were already red at the start.
    pub fn already_red_names(&self) -> Vec<String> {
        self.already_red
            .iter()
            .flatten()
            .map(|c| c.name.clone())
            .collect()
    }
}

/// A red check the person accepted for one job: it is not run to judge the job and no agent is sent
/// to fix it. `check` is the name the check has in `baselines.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Accepted {
    pub check: String,
    pub by: String,
    pub unix: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}
