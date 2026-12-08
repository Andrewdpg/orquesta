//! The intents of a project as the page shows them: the chips and what each one will do.

use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{DeclaredShape, RawStep};
use orquesta_engine::intents::{self, Intent, Requirement};
use orquesta_engine::templates::{self, Kind};
use serde::Serialize;
use std::path::Path;
use ts_rs::TS;

/// An intent template: valid with its steps, or with the reason it cannot be used.
#[derive(Debug, Clone, Serialize, TS)]
pub struct IntentView {
    pub name: String,
    pub label: String,
    pub description: String,
    /// Ships with orquesta (and the project has not replaced it).
    pub built_in: bool,
    pub options: Vec<IntentOptionView>,
    /// The plan as the template writes it (`{task}` still in the task), with the option each step
    /// depends on: «what will happen» is drawn from here.
    pub steps: Vec<IntentStepView>,
    /// What the project has to have for the intent to work as itself (`tests`).
    pub requires: Option<String>,
    /// The intent a job starts with instead when the project lacks what `requires` asks for.
    pub fallback: Option<String>,
    /// What the page suggests after a job of this intent, first one highlighted.
    pub next: Vec<String>,
    /// Set when this project lacks it: the job would start with that intent, and the page says so.
    pub degrades_to: Option<String>,
    /// Why it cannot be used, if it cannot.
    pub error: Option<String>,
    /// The YAML of the template, to show it; empty when it could not be read.
    pub source: String,
    /// What the file says as plain data, to edit it without knowing the format; also for an invalid
    /// one (that is the one a person opens to fix). `null` if there is no readable file.
    #[ts(type = "unknown")]
    pub definition: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IntentOptionView {
    pub name: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IntentStepView {
    pub name: String,
    /// What the step is, for drawing it: `work`, `instrument`, `review`, `approval`, `divergence`,
    /// `map` or `research`.
    pub kind: String,
    pub task: Option<String>,
    /// The step is in the plan only if this option is on.
    pub when: Option<String>,
    /// The step is in the plan only if this option is off.
    pub unless: Option<String>,
    /// The role whose model the step takes from the project's policy (`explore`, `review`, `fix`).
    pub role: Option<String>,
    /// What the policy gives that role, as `harness · model` or just `model`; empty when the policy
    /// has nothing for it and the step runs with the job's own agent.
    pub by_policy: Option<String>,
}

fn kind_of(step: &RawStep) -> &'static str {
    if step.approves.is_some() {
        "approval"
    } else if step.shape == DeclaredShape::Review {
        "review"
    } else if step.instrument {
        "instrument"
    } else if step.divergence.is_some() || step.map_divergence.is_some() {
        "divergence"
    } else if step.proposes_map {
        "map"
    } else if step.researches.is_some() {
        "research"
    } else {
        "work"
    }
}

fn valid(root: &Path, name: String, i: Intent) -> IntentView {
    let policy = intents::policy(root);
    IntentView {
        degrades_to: i.fallback.clone().filter(|_| i.degrades(root)),
        requires: i.requires.map(|Requirement::Tests| "tests".to_string()),
        fallback: i.fallback,
        next: i.next,
        built_in: i.built_in,
        options: i
            .options
            .into_iter()
            .map(|o| IntentOptionView {
                name: o.name,
                label: o.label,
                description: o.description,
            })
            .collect(),
        steps: i
            .steps
            .into_iter()
            .map(|s| IntentStepView {
                kind: kind_of(&s.step).to_string(),
                name: s.step.name,
                task: s.step.task,
                when: s.when,
                unless: s.unless,
                by_policy: s
                    .role
                    .as_deref()
                    .and_then(|r| policy.for_role(r))
                    .map(ToString::to_string),
                role: s.role,
            })
            .collect(),
        label: i.label,
        description: i.description,
        name,
        error: None,
        definition: templates::definition(&i.source),
        source: i.source,
    }
}

fn invalid(root: &Path, name: String, error: String) -> IntentView {
    // The text of an own file that does not pass: the page opens it to fix it.
    let source = templates::own_source(root, Kind::Intent, &name)
        .discard(Discard::View)
        .flatten()
        .unwrap_or_default();
    IntentView {
        definition: templates::definition(&source),
        label: name.clone(),
        name,
        description: String::new(),
        built_in: false,
        options: Vec::new(),
        steps: Vec::new(),
        requires: None,
        fallback: None,
        next: Vec::new(),
        degrades_to: None,
        error: Some(error),
        source,
    }
}

/// Every intent of the project at `root`, built-in and own, the invalid ones with their reason.
pub fn of(root: &Path, locale: orquesta_core::Locale) -> orquesta_engine::R<Vec<IntentView>> {
    Ok(intents::list(root)?
        .into_iter()
        .map(|(name, i)| match i {
            Ok(i) => valid(root, name, i),
            Err(e) => invalid(root, name, e.message(locale)),
        })
        .collect())
}
