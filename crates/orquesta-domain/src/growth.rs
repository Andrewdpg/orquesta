//! The growth requests of a job: those waiting for the person, and the history of all of them.

use crate::combination::RawStep;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub asked: String,
    #[serde(default)]
    pub unchanged: bool,
    pub why: String,
    #[serde(default)]
    pub keep_going: bool,
    pub steps: Vec<RawStep>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub insert_before: BTreeMap<String, Vec<String>>,
    /// The names the request added when applied, including the follow-up and the automatic review.
    /// Empty for old pending items: there the requested names suffice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
}

impl Pending {
    pub fn requests(&self) -> Vec<String> {
        self.steps.iter().map(|p| p.name.clone()).collect()
    }

    pub fn aggregates(&self) -> Vec<String> {
        if self.added.is_empty() {
            self.requests()
        } else {
            self.added.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum HistoryOutcome {
    Pending,
    Applied,
    Discarded,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub asked: String,
    pub why: String,
    pub steps: Vec<String>,
    pub outcome: HistoryOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<orquesta_core::Text>,
    #[serde(default)]
    pub unix: u64,
}
