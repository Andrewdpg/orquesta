//! Model policy of the project and audit of the plan.
//!
//! The policy lives in `.orquesta/policy.yaml`, next to the `subagents` section that already
//! existed. If there is no `models` section, the policy does not restrict: only the known expensive
//! models (`opus`) are marked so that the review does not approve them in one click. The type and the
//! pure rules live here; reading the file is `orquesta-env`'s job.
//!

use crate::combination::Step;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Policy {
    pub file: Option<String>,
    pub by_default: Option<String>,
    pub allowed: Vec<String>,
    pub require_confirmation: Vec<String>,
    pub allow_mixing: bool,
    /// The model of a role (`review`, `fix`) when the command does not say which: the mechanical
    /// work on a cheap model, the judgment on a better one.
    pub by_role: BTreeMap<String, RoleModel>,
    pub error: Option<String>,
}

/// The model a job uses when neither the person nor the project's policy names one.
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// The roles that [`Policy::for_role`] reads (`explore`: steps that research or map and write no code). Another name in `by_role` is an error of the policy.
pub const MODEL_ROLES: [&str; 3] = ["review", "fix", "explore"];

#[derive(Debug, Clone, PartialEq)]
pub struct RoleModel {
    /// Without a harness, the job's own.
    pub harness: Option<crate::harness::Harness>,
    pub model: String,
}

impl std::fmt::Display for RoleModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.harness {
            Some(h) => write!(f, "{} · {}", h.name(), self.model),
            None => f.write_str(&self.model),
        }
    }
}

// The field order is the one the previous JSON object produced with `BTreeMap`: alphabetical.
// So the serialized JSON is identical to the earlier one, not just equivalent.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ModelPolicy"))]
pub struct JsonPolicy {
    pub file: Option<String>,
    pub error: Option<String>,
    pub source: &'static str,
    pub allowed: Vec<String>,
    pub allow_mixing: bool,
    pub by_default: Option<String>,
    pub require_confirmation: Vec<String>,
    /// The model each role takes, as `harness · model` or just `model`.
    pub by_role: BTreeMap<String, String>,
}

impl Policy {
    /// The model the project starts a job with: its policy's default, or [`DEFAULT_MODEL`].
    pub fn default_model(&self) -> &str {
        self.by_default.as_deref().unwrap_or(DEFAULT_MODEL)
    }

    pub fn for_role(&self, role: &str) -> Option<&RoleModel> {
        self.by_role.get(role)
    }

    pub fn to_json(&self) -> JsonPolicy {
        JsonPolicy {
            file: self.file.clone(),
            source: if self.file.is_some() {
                "proyecto"
            } else {
                "sin politica"
            },
            by_default: self.by_default.clone(),
            allowed: self.allowed.clone(),
            require_confirmation: self.require_confirmation.clone(),
            allow_mixing: self.allow_mixing,
            error: self.error.clone(),
            by_role: self
                .by_role
                .iter()
                .map(|(role, r)| (role.clone(), r.to_string()))
                .collect(),
        }
    }
}

fn contains(v: &[String], model: &str) -> bool {
    v.iter().any(|m| m.eq_ignore_ascii_case(model.trim()))
}

/// The expensive models that are marked even without a written policy. It does not try to guess
/// prices: it is a list of names that were used for expensive jobs in this project.
pub fn is_expensive(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    m.contains("opus")
}

// The field order is the one the previous JSON object produced with `BTreeMap`: alphabetical.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StepAudit"))]
pub struct AuditedStep {
    pub expensive: bool,
    pub outside_policy: bool,
    pub model: String,
    pub reasons: Vec<StepReason>,
    pub requires_confirmation: bool,
}

/// Why a step is marked in the review. The view words it in the person's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum StepReason {
    NotAllowed,
    Expensive,
    InConfirmation,
}

/// A warning about the plan's models. It carries the data; the view words it in the person's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ModelNotice"))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    OutsidePolicy { models: Vec<String> },
    RequiresConfirmation { models: Vec<String> },
    Mixes { count: usize, parts: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ModelAudit"))]
pub struct Audit {
    pub notices: Vec<Notice>,
    pub distinct: usize,
    pub outside_policy: bool,
    pub mixes: bool,
    pub steps: BTreeMap<String, AuditedStep>,
    pub by_model: BTreeMap<String, usize>,
    pub requires_confirmation: bool,
}

/// The audit that the review view consumes. It does not decide: it marks and explains.
pub fn audit(policy: &Policy, steps: &[Step]) -> Audit {
    let mut by_model: BTreeMap<String, usize> = BTreeMap::new();
    let mut detail = BTreeMap::new();
    let (mut requires, mut outside) = (false, false);
    for p in steps {
        let Some(model) = p
            .agent()
            .map(|a| a.model.as_str())
            .map(str::trim)
            .filter(|m| !m.is_empty())
        else {
            continue;
        };
        *by_model.entry(model.to_string()).or_default() += 1;
        let not_allowed = !policy.allowed.is_empty() && !contains(&policy.allowed, model);
        let expensive = is_expensive(model);
        let in_confirmation = contains(&policy.require_confirmation, model);
        let confirm = not_allowed || expensive || in_confirmation;
        requires |= confirm;
        outside |= not_allowed;
        let reasons = step_reasons(not_allowed, expensive, in_confirmation);
        detail.insert(
            p.name.clone(),
            AuditedStep {
                model: model.to_string(),
                expensive,
                outside_policy: not_allowed,
                requires_confirmation: confirm,
                reasons,
            },
        );
    }

    let distinct = by_model.len();
    let mixes = distinct > 1 && !policy.allow_mixing;
    let mut notices = Vec::new();
    if outside {
        let names: Vec<&str> = by_model
            .keys()
            .filter(|m| !contains(&policy.allowed, m))
            .map(String::as_str)
            .collect();
        notices.push(Notice::OutsidePolicy {
            models: names.iter().map(ToString::to_string).collect(),
        });
    }
    if requires && !outside {
        let names: Vec<&str> = by_model
            .keys()
            .filter(|m| is_expensive(m) || contains(&policy.require_confirmation, m))
            .map(String::as_str)
            .collect();
        notices.push(Notice::RequiresConfirmation {
            models: names.iter().map(ToString::to_string).collect(),
        });
    }
    if mixes {
        let parts: Vec<String> = by_model.iter().map(|(m, n)| format!("{n}×{m}")).collect();
        notices.push(Notice::Mixes {
            count: distinct,
            parts,
        });
    }

    Audit {
        by_model,
        distinct,
        requires_confirmation: requires,
        outside_policy: outside,
        mixes,
        notices,
        steps: detail,
    }
}

/// The reasons why a step is marked: each one is shown separately in the review.
fn step_reasons(not_allowed: bool, expensive: bool, in_confirmation: bool) -> Vec<StepReason> {
    let mut reasons = Vec::new();
    if not_allowed {
        reasons.push(StepReason::NotAllowed);
    }
    if expensive {
        reasons.push(StepReason::Expensive);
    }
    if in_confirmation {
        reasons.push(StepReason::InConfirmation);
    }
    reasons
}

/// Whether one model asks for the person's confirmation under the policy: it is outside what is
/// allowed, it is expensive, or the policy lists it. Same rule as a plan step's, for a model that is
/// not in a plan (the agent of an area of the research map).
pub fn model_requires_confirmation(policy: &Policy, model: &str) -> bool {
    let m = model.trim();
    (!policy.allowed.is_empty() && !contains(&policy.allowed, m))
        || is_expensive(m)
        || contains(&policy.require_confirmation, m)
}

/// Shortcut for the server's validation: it only matters whether confirmation is needed.
pub fn requires_confirmation(policy: &Policy, steps: &[Step]) -> bool {
    audit(policy, steps).requires_confirmation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combination::read_for_test;
    use std::path::Path;

    #[test]
    fn the_default_model_is_the_policys_or_the_built_in_one() {
        assert_eq!(Policy::default().default_model(), DEFAULT_MODEL);
        let p = Policy {
            by_default: Some("haiku".into()),
            ..Default::default()
        };
        assert_eq!(p.default_model(), "haiku");
    }

    fn combination(model: &str) -> Vec<Step> {
        read_for_test(
            Path::new("/proyecto"),
            &format!("steps:\n  - {{name: author, harness: claude, model: {model}, session: new, task: something}}\n"),
        )
        .unwrap()
        .steps()
        .to_vec()
    }

    #[test]
    fn without_policy_opus_is_expensive_and_asks_confirmation() {
        let p = Policy::default();
        let a = audit(&p, &combination("opus"));
        assert!(a.requires_confirmation);
        assert!(!a.outside_policy);
        assert!(
            a.notices
                .iter()
                .any(|x| matches!(x, Notice::RequiresConfirmation { .. }))
        );
    }

    #[test]
    fn policy_with_allowed_marks_what_is_outside() {
        let p = Policy {
            allowed: vec!["sonnet".into()],
            ..Default::default()
        };
        let a = audit(&p, &combination("opus"));
        assert!(a.outside_policy);
        assert!(a.steps["author"].outside_policy);
        assert!(a.requires_confirmation);
    }

    #[test]
    fn policy_json_carries_the_model_of_each_role() {
        let p = Policy {
            file: Some(".orquesta/policy.yaml".into()),
            by_default: Some("sonnet".into()),
            allowed: vec!["sonnet".into()],
            require_confirmation: vec!["opus".into()],
            allow_mixing: true,
            by_role: BTreeMap::from([
                (
                    "review".to_string(),
                    RoleModel {
                        harness: Some(crate::harness::Harness::Agy),
                        model: "judge".into(),
                    },
                ),
                (
                    "explore".to_string(),
                    RoleModel {
                        harness: None,
                        model: "cheap".into(),
                    },
                ),
            ]),
            error: None,
        };
        assert_eq!(
            serde_json::to_string(&p.to_json()).unwrap(),
            r#"{"file":".orquesta/policy.yaml","error":null,"source":"proyecto","allowed":["sonnet"],"allow_mixing":true,"by_default":"sonnet","require_confirmation":["opus"],"by_role":{"explore":"cheap","review":"agy · judge"}}"#
        );
    }

    #[test]
    fn audit_json_is_as_always() {
        let a = audit(&Policy::default(), &combination("opus"));
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            r#"{"notices":[{"kind":"requires_confirmation","models":["opus"]}],"distinct":1,"outside_policy":false,"mixes":false,"steps":{"author":{"expensive":true,"outside_policy":false,"model":"opus","reasons":["expensive"],"requires_confirmation":true}},"by_model":{"opus":1},"requires_confirmation":true}"#
        );
    }
}
