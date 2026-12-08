use crate::server::Server;
use crate::ui;

use super::projects::project;
use super::{Answer, Request};

/// The detail of a job: the proposed combination, the pending items and the runs. The UI uses it
/// to show the plan before approving it, not to edit YAML.
pub(super) fn job_detail(server: &Server, pid: &str, job: &str, p: &Request) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let all = ui::param(p.query(), "all").as_deref() == Some("1");
    match ui::job_json_with_cache(
        &root,
        job,
        orquesta_engine::workspace::project_signature(&root),
        all,
        p.locale(),
        &server.job_cache,
    ) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}

/// The walk-through of a specific intervention. It is requested when it is opened, not in the job
/// detail: the chat shows the close and the tree the outputs; the step-by-step is a separate read.
pub(super) fn project_subagent(pid: &str, job: &str, name: &str) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    match ui::trace_json(&root, job, name) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(e),
    }
}
