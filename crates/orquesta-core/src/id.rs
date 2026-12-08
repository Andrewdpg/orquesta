//! The id of a job. It is the only way to name a job to build its paths: there is no constructor
//! without validation, so a path under `.orquesta/jobs/` never comes from raw text.

use std::fmt;
use std::ops::Deref;

/// A valid job id: letters, numbers, `-`, `_` and `.`; it cannot be empty, `.` or `..`.
///
/// It reads as `&str` (`Deref`) wherever the text is needed, but a `&str` does not pass through
/// `JobId` without [`JobId::new`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(String);

/// A text that is not a job id. Each boundary translates it into its own error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidId {
    pub id: String,
}

// No path builds an `JobId` without going through `new`.
crate::not_implements!(JobId: Default, From<&'static str>, From<String>, std::str::FromStr);

impl JobId {
    pub fn new(id: &str) -> Result<Self, InvalidId> {
        let valid = !id.is_empty()
            && id != "."
            && id != ".."
            && id.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c));
        if valid {
            Ok(Self(id.to_string()))
        } else {
            Err(InvalidId { id: id.to_string() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Deref for JobId {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_builds_valid_ids() {
        for good in ["t1", "plan-2", "a_b.c", "ñandú"] {
            assert_eq!(JobId::new(good).unwrap().as_str(), good);
        }
        for bad in ["", ".", "..", "a/b", "../x", "a b", "a\\b"] {
            assert_eq!(
                JobId::new(bad),
                Err(InvalidId { id: bad.into() }),
                "{bad:?}"
            );
        }
    }
}
