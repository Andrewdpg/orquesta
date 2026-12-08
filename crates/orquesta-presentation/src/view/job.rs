use orquesta_domain::harness::Harness;
use orquesta_domain::job::{Approval, Rejection};
use orquesta_engine::job::{InProgress, Lock, Row as EngineRow};
use serde::Serialize;
use ts_rs::TS;

/// The shape shared by `orquesta status --json`, `pending` and the UI. The name `job` is the
/// id; the rest of `job.yaml` is flat so the UI does not have to know the file.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(rename = "Row")]
pub struct Row {
    pub job: String,
    pub stage: String,
    pub module: Option<String>,
    pub archived: bool,
    pub rejection: Option<Rejection>,
    pub harness: Harness,
    pub model: String,
    pub task: String,
    pub cursor: usize,
    /// How many steps the approved plan has; 0 without one. With `cursor` it says «step 2 of 4».
    pub steps_total: usize,
    pub approval: Option<Approval>,
    pub runs: usize,
    pub cost_usd: f64,
    /// The job's cost cap, which counts everything it has spent (not per launch); `None` if it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_cost_usd: Option<f64>,
    pub runs_without_cost_data: usize,
    pub seconds: u64,
    pub rejections: usize,
    pub last_run: Option<String>,
    pub in_progress: Option<InProgress>,
    pub lock: Option<Lock>,
    pub interrupted: Option<String>,
    /// The origins approved again since the job took them: its base is out of date.
    pub out_of_date: Vec<String>,
    /// Unix seconds of the job's last change (newest file in its folder); 0 if unknown.
    pub changed_unix: u64,
    /// The jobs this one continues (its origins), by project and id: with them the page draws the
    /// neighbors of a job, and the jobs that continue it are the ones that list it here. Written only
    /// when there are any, so the JSON of a job with none is what it always was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(type = "Array<OriginRef> | undefined")]
    pub part_of: Vec<OriginRef>,
    /// The intent template the job started from; absent for a job made by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub intent: Option<String>,
    /// The workspace adds it; it does not appear in `status --json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// A job named by its project's stable id and its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct OriginRef {
    pub project: String,
    pub job: String,
}

impl Row {
    pub fn from_engine(f: &EngineRow) -> Self {
        Self {
            job: f.id.to_string(),
            stage: f.job.stage().name().to_string(),
            module: f.job.module.clone(),
            archived: f.job.archived,
            rejection: f.job.rejection().cloned(),
            harness: f.job.harness,
            model: f.job.model.clone(),
            task: f.job.task.clone(),
            cursor: f.cursor,
            steps_total: f.steps_total,
            approval: f.job.approval().cloned(),
            runs: f.runs,
            cost_usd: f.cost_usd,
            max_cost_usd: f.job.max_cost(),
            runs_without_cost_data: f.no_cost_data,
            seconds: f.seconds,
            rejections: f.rejections,
            last_run: f.last_run.clone(),
            in_progress: f.in_progress.clone(),
            lock: f.lock.clone(),
            interrupted: f.interrupted.clone(),
            out_of_date: f.out_of_date.clone(),
            changed_unix: f.changed_unix,
            part_of: f
                .job
                .part_of
                .iter()
                .map(|o| OriginRef {
                    project: o.project.clone(),
                    job: o.job.clone(),
                })
                .collect(),
            intent: f.job.intent.clone(),
            project: None,
        }
    }

    pub(crate) fn with_project(mut self, project: &str) -> Self {
        self.project = Some(project.to_string());
        self
    }
}
