//! The names the UI, the evidence and the tests use for parts of the document (the files they were
//! before the store). Visibility keeps other crates from naming them.

#[cfg(any(test, feature = "test-support"))]
pub(crate) const JOB_YAML: &str = "job.yaml";
pub(crate) const PROPOSED_COMBINATION: &str = "combination.proposed.yaml";
#[cfg(any(test, feature = "test-support"))]
pub(crate) const DECISIONS: &str = "decisions.yaml";
#[cfg(any(test, feature = "test-support"))]
pub(crate) const INHERITED: &str = "inherited.yaml";
