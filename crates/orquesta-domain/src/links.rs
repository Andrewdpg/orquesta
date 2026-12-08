//! The shape of a job's origins. Reading and validating them belongs to `orquesta-engine`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    /// Canonical absolute path of the origin's project when it was linked. If the project moved,
    /// `project` takes precedence.
    pub root: String,
    /// The stable ID of the origin's project (`.orquesta/project.yaml`): it follows the folder if it
    /// moves (review 11, F1).
    pub project: String,
    pub job: String,
    /// The origin's `Aprobacion.unix` that the dependent job has already taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<u64>,
}
