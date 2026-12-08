//! The review rounds a job is allowed before a person has to look at it (phase F of the plan).
//!
//! A round is a finished review. The job may run [`DEFAULT_LIMIT`] of them plus what the person has
//! released; past that, `fix`, `follow-up` and `review` stop until someone releases more rounds or
//! approves the job with the findings that stay open.

use serde::{Deserialize, Serialize};

/// Reviews a job may finish before orquesta asks a person what to do.
pub const DEFAULT_LIMIT: u32 = 3;

/// Rounds a person (or an event, like news from an origin) granted: who, when, how many and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RoundRelease {
    pub by: String,
    pub unix: u64,
    pub extra: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// A finding that stayed open when the job was approved: the person accepted it as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Observation {
    pub number: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

/// The reviews the job may finish: the default plus everything released.
pub fn allowed(releases: &[RoundRelease]) -> u32 {
    DEFAULT_LIMIT + releases.iter().map(|r| r.extra).sum::<u32>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_add_to_the_default() {
        assert_eq!(allowed(&[]), DEFAULT_LIMIT);
        let r = |extra| RoundRelease {
            by: "p".into(),
            unix: 1,
            extra,
            note: String::new(),
        };
        assert_eq!(allowed(&[r(2), r(1)]), DEFAULT_LIMIT + 3);
    }
}
