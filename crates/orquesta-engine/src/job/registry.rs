use crate::R;
use crate::job::persistence::Confirmed;
use orquesta_core::paths::Project;

/// Lines that changed between the proposal and what was approved: an edited line counts once.
pub(in crate::job) fn changed_lines(a: &str, b: &str) -> usize {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let only_in = |x: &[&str], y: &[&str]| x.iter().filter(|l| !y.contains(l)).count();
    only_in(&la, &lb).max(only_in(&lb, &la))
}

/// One line per decision about a combination, so that later, with numbers, one can tell whether it
/// is almost always approved as-is and worth delegating.
/// `what`: `combination` or `salida-<paso>` for a step's output.
/// A line of `approvals.jsonl`. Fields in alphabetical order: that is the order `json!` wrote
/// them in, so the new lines and the old ones come out identical.
#[derive(serde::Serialize)]
struct ApprovalLine<'a> {
    changed_lines: usize,
    reason: Option<&'a str>,
    by: &'a str,
    what: &'a str,
    outcome: &'a str,
    job: &'a str,
    unix: u64,
}

pub(crate) struct ApprovalDetail<'a> {
    pub what: &'a str,
    pub outcome: &'a str,
    pub changed: usize,
    pub by: &'a str,
    pub reason: Option<&'a str>,
}

pub(crate) fn register(
    confirmed: &Confirmed<'_>,
    what: &str,
    outcome: &str,
    changed: usize,
    reason: Option<&str>,
) -> R<()> {
    let by = orquesta_env::origin::user().unwrap_or_else(|| "unknown".into());
    record_by(
        confirmed,
        ApprovalDetail {
            what,
            outcome,
            changed,
            by: &by,
            reason,
        },
    )
}

/// Like `register`, but with the author explicit. The automatic ones are not attributed to the person.
/// Adds the line to the project's approvals registry. It asks for proof that the change is already
/// confirmed (`job.yaml` written): the line belongs to that job and never comes before its change.
pub(crate) fn record_by(confirmed: &Confirmed<'_>, d: ApprovalDetail<'_>) -> R<()> {
    let root = confirmed.job().root();
    let id = confirmed.job().id().as_str();
    let unix = orquesta_core::now_unix();
    let line = ApprovalLine {
        changed_lines: d.changed,
        reason: d.reason,
        by: d.by,
        what: d.what,
        outcome: d.outcome,
        job: id,
        unix,
    };
    let line = serde_json::to_string(&line).expect("a line of simple fields always serializes");
    confirmed.note_on_confirm(Project::new(root).approvals(), line);
    Ok(())
}
