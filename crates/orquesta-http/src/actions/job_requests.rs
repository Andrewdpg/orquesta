//! Requests that act on one job's baselines or review rounds.

use serde::Deserialize;
use ts_rs::TS;

/// Accepts (or takes back) the red of one baseline check for a job.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AcceptBaseRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    /// The check's name in `baselines.yaml`; the engine refuses one the project does not declare.
    #[serde(default)]
    pub check: String,
    #[serde(default)]
    pub note: String,
    /// Takes the acceptance back: the check is judged again.
    #[serde(default)]
    pub revoke: bool,
}

/// Grants a job more reviews after it ran out of the ones it is allowed.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct RoundsRequest {
    pub project: String,
    #[serde(default)]
    #[ts(optional)]
    pub job: Option<String>,
    /// How many more reviews; it must be at least 1.
    #[serde(default)]
    pub extra: u32,
    #[serde(default)]
    pub note: String,
}
