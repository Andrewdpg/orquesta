use crate::cli_text::{command, title};
use orquesta_core::Locale;
use orquesta_domain::verb::ActionDetail;
use orquesta_views::pending::{Alternative as EngineAlternative, Pending as EnginePending};
use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Alternative {
    pub action: String,
    pub title: String,
    // ActionDetail does not derive TS because it is a dynamic structure typed freely as unknown in TS
    #[ts(type = "unknown")]
    pub detail: Option<ActionDetail>,
    pub consequence: String,
    pub seen: bool,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Pending {
    pub job: String,
    pub module: Option<String>,
    pub stage: String,
    pub action: String,
    pub title: String,
    // ActionDetail does not derive TS because it is a dynamic structure typed freely as unknown in TS
    #[ts(type = "unknown")]
    pub detail: Option<ActionDetail>,
    pub reason: String,
    pub evidence: Vec<String>,
    pub consequence: String,
    pub command: String,
    pub alternatives: Vec<Alternative>,
    /// The workspace adds it; it does not appear in `pending --json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

impl Pending {
    pub fn from_engine(p: &EnginePending, locale: Locale) -> Self {
        Self {
            job: p.job.clone(),
            module: p.module.clone(),
            stage: p.stage.name().to_string(),
            action: p.action.name().to_string(),
            title: title(&p.action, locale),
            detail: p.action.detail(),
            reason: p.reason.get(locale).to_string(),
            evidence: p.evidence.clone(),
            consequence: p.consequence.get(locale).to_string(),
            command: command(&p.action, &p.job, locale),
            alternatives: p
                .alternatives
                .iter()
                .map(|a| alternative(a, &p.job, locale))
                .collect(),
            project: None,
        }
    }

    pub(crate) fn with_project(mut self, project: &str) -> Self {
        self.project = Some(project.to_string());
        self
    }
}

fn alternative(a: &EngineAlternative, job: &str, locale: Locale) -> Alternative {
    let command = command(&a.action, job, locale);
    Alternative {
        action: a.action.name().to_string(),
        title: title(&a.action, locale),
        detail: a.action.detail(),
        consequence: if a.seen {
            locale.pick(
                format!(
                    "{}; it has to be confirmed with --seen and it is recorded",
                    a.consequence.get(locale)
                ),
                format!(
                    "{}; hay que confirmarlo con --seen y queda registrado",
                    a.consequence.get(locale)
                ),
            )
        } else {
            a.consequence.get(locale).to_string()
        },
        seen: a.seen,
        command: if a.seen {
            format!("{command} --seen")
        } else {
            command
        },
    }
}
