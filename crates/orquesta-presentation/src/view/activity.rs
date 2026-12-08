use orquesta_core::Locale;
use orquesta_views::activity::{Activity as EngineActivity, Agent as EngineAgent};
use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Agent {
    pub name: String,
    pub ready: bool,
    pub last: String,
    pub no_activity: u64,
    pub files: Vec<String>,
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Activity {
    pub job: String,
    pub stage: String,
    pub cursor: usize,
    pub total_steps: Option<usize>,
    pub step: String,
    pub no_activity: Option<u64>,
    pub total_agents: Option<usize>,
    pub agents: Vec<Agent>,
    pub growths: Vec<String>,
    /// The workspace adds it; it does not appear in `activity --json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

impl Activity {
    pub fn from_engine(a: &EngineActivity, locale: Locale) -> Self {
        Self {
            job: a.job.clone(),
            stage: a.stage.name().to_string(),
            cursor: a.cursor,
            total_steps: a.total_steps,
            step: a.step.clone(),
            no_activity: a.no_activity,
            total_agents: a.total_agents,
            agents: a.agents.iter().map(agent).collect(),
            growths: a
                .growths
                .iter()
                .map(|t| t.get(locale).to_string())
                .collect(),
            project: None,
        }
    }

    pub(crate) fn with_project(mut self, project: &str) -> Self {
        self.project = Some(project.to_string());
        self
    }
}

fn agent(a: &EngineAgent) -> Agent {
    Agent {
        name: a.name.clone(),
        ready: a.ready,
        last: a.last.clone(),
        no_activity: a.no_activity,
        files: a.files.clone(),
        commands: a.commands.clone(),
    }
}
