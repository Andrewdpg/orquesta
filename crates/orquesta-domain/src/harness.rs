use crate::Error;
use crate::error::R;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Claude,
    Opencode,
    Agy,
}

impl Harness {
    /// The name that goes into the texts and matches the one serde serializes.
    pub fn name(&self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Opencode => "opencode",
            Harness::Agy => "agy",
        }
    }
}

impl std::str::FromStr for Harness {
    type Err = Error;

    fn from_str(s: &str) -> R<Self> {
        match s {
            "claude" => Ok(Self::Claude),
            "opencode" => Ok(Self::Opencode),
            "agy" => Ok(Self::Agy),
            _ => Err(Error::UnknownHarness {
                name: s.to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orquesta_core::{Discard, Discardable};

    #[test]
    fn harness_name_matches_serde() {
        for a in [Harness::Claude, Harness::Opencode, Harness::Agy] {
            assert_eq!(
                serde_json::to_string(&a).unwrap(),
                format!("\"{}\"", a.name())
            );
        }
    }

    #[test]
    fn parse_harness_name() {
        assert_eq!("agy".parse::<Harness>().unwrap(), Harness::Agy);
        assert!(
            "x".parse::<Harness>()
                .discard(Discard::NotTheShape)
                .is_none()
        );
    }
}
