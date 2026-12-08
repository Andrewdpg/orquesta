//! The detail of a job for the UI. It builds the views from what `orquesta_engine` and
//! `orquesta_engine::job::queries` read; it does not touch the disk.

use orquesta_core::Locale;
use orquesta_engine::JobId;
use std::collections::HashMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use orquesta_domain::{dag, decisions, models};
use orquesta_engine::decisions as engine_decisions;
use orquesta_engine::job::queries;
use orquesta_engine::job::queries::{progress, touches};
use orquesta_engine::{changes, job};
use orquesta_views::{activity, pending};

use super::artifact;
use super::{
    CombinationWithRequests, DagStateView, DecisionWithFrom, Graph, JobDetail, PendingGrowth,
    Proposer, RunDetail, RunProposer, StepWithRequest,
};
use orquesta_engine::{Discard, Discardable};

/// The runs table does not need the 96 of an old job: the latest ones are enough, and the rest
/// stays in the log detail.
pub const MAX_RUNS: usize = 40;
/// Files and commands are extracted only from the latest runs: in a historical table they are
/// noise, and they force re-reading logs of several MB.
const WITH_TOUCHES: usize = 5;
/// The exact prompt is shown in the session, but a 200k file is not sent for every run.
const MAX_PROMPT: usize = 100_000;

/// Whether the job exists. Existing but unreadable is an error, not "no existe" (review 9, A3).
fn exists(root: &Path, id: &JobId) -> Result<bool, Box<orquesta_engine::Error>> {
    match job::queries::load(root, id) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == orquesta_engine::Kind::NotFound => Ok(false),
        Err(e) => Err(Box::new(e)),
    }
}

/// The row of `id`. The rows of other jobs that are not read do not count for this one, which
/// was already read.
fn row_of<'a>(rows: &'a [orquesta_engine::R<job::Row>], id: &JobId) -> Option<&'a job::Row> {
    rows.iter()
        .filter_map(|r| r.as_ref().discard(Discard::View))
        .find(|x| &x.id == id)
}

/// What the job's agents are doing now, if anything.
fn current_activity(
    root: &Path,
    rows: &[orquesta_engine::R<job::Row>],
    id: &JobId,
    locale: Locale,
) -> Result<Option<super::Activity>, Box<orquesta_engine::Error>> {
    Ok(activity::activity_of(root, rows)?
        .into_iter()
        .find(|a| a.job == id.as_str())
        .map(|a| super::Activity::from_engine(&a, locale)))
}

/// The research map as the page shows it: what it says, whether the person can change it now, and
/// which areas have an agent the policy asks to confirm before approving.
struct MapState {
    map: Option<orquesta_domain::research::Map>,
    path: Option<String>,
    error: Option<String>,
    edit: job::MapEditing,
    confirm: Vec<String>,
}

impl MapState {
    fn of(root: &Path, id: &JobId) -> Self {
        let (map, path, error) = queries::map(root, id);
        let edit = if map.is_some() {
            job::editing(root, id)
        } else {
            job::MapEditing::No
        };
        let confirm = match (&map, edit) {
            (Some(m), job::MapEditing::BeforeApproval) => job::marked_areas(root, m),
            _ => Vec::new(),
        };
        Self {
            map,
            path,
            error,
            edit,
            confirm,
        }
    }
}

/// `Option::map_or_default` without needing Rust 1.98.
fn or_default<C, T: Default>(c: Option<&C>, f: impl FnOnce(&C) -> T) -> T {
    c.map_or_else(T::default, f)
}

/// The detail of a job, without the git state: that is completed on every read with
/// [`complete_changes`], because it changes outside `.orquesta` and is not cached. `all` includes
/// the full history of runs; the side panel keeps the latest [`MAX_RUNS`]. `None` if the job does
/// not exist.
pub fn build(
    root: &Path,
    id: &JobId,
    all: bool,
    locale: Locale,
) -> Result<Option<JobDetail>, Box<orquesta_engine::Error>> {
    let max = if all { usize::MAX } else { MAX_RUNS };
    if !exists(root, id)? {
        return Ok(None);
    }
    let rows = orquesta_views::rows::state(root);
    let Some(row) = row_of(&rows, id) else {
        return Ok(None);
    };
    let (comb, file, error) = queries::current_combination(
        root,
        id,
        row.job.stage() == orquesta_domain::job::Stage::Proposal,
    );
    let growths = job::queries::history(root, id);
    let pending_requests = requests_of(root, id);
    let combination_with_requests = with_requests(comb.clone(), &growths, &pending_requests);
    let policy = queries::model_policy(root);
    let combination_read = file.and_then(|n| queries::combination_from_file(root, id, n));
    let audit = combination_read
        .as_ref()
        .map(|c| models::audit(&policy, c.steps()));
    let graph = combination_read.as_ref().map(graph_of);
    let dag_state = queries::dag_state::<DagStateView>(root, id);
    let proposer = proposer(root, id, row);
    let stage = row.job.stage();
    let add_actions = or_default(combination_read.as_ref(), |c| {
        job::queries::add_actions(stage, c.steps())
    });
    let own = job_pending(root, &rows, id, locale)?;
    let current_activity = current_activity(root, &rows, id, locale)?;
    let map = MapState::of(root, id);
    let (runs, total_runs, sessions_total) = runs(root, id, max, comb.as_ref());
    let (ds, decisions_error) = current_decisions(root, id, locale);
    let (marks, marks_error) = marks_of(root, id, locale);
    Ok(Some(JobDetail {
        row: super::Row::from_engine(row),
        baselines: row.job.baselines.clone(),
        accepted_bases: orquesta_engine::job::accepted_bases(root, id),
        observations: orquesta_engine::job::observations(root, id),
        combination: combination_with_requests,
        combination_file: file.map(str::to_string),
        combination_error: error,
        policy: policy.to_json(),
        audit,
        graph,
        dag_state,
        proposer,
        add_actions,
        map: map.map,
        map_path: map.path,
        map_error: map.error,
        map_edit: map.edit,
        map_confirm: map.confirm,
        map_digest: orquesta_engine::job::map_digest(root, id),
        runs,
        runs_total: total_runs,
        sessions_total,
        artifacts: artifact::list(root, id),
        area: None,
        artifacts_area: Vec::new(),
        answer_path: None,
        parallel: None,
        findings: Vec::new(),
        pending: own,
        // `origin_jobs`: the job that owns an inherited question; a job's own questions do not have it.
        decisions: decisions_with_origin(&ds),
        in_discovery: in_research_of(root, id, &ds),
        // The git state changes outside `.orquesta`: it is completed on every read, not cached.
        changes: Vec::new(),
        foreign: Vec::new(),
        origins: Vec::new(),
        marks,
        marks_error,
        decisions_error,
        activity: current_activity,
        growths: growth_records(&growths, locale),
        pending_growth: pending_growths(&pending_requests),
        scope: row.job.scope.clone(),
        scope_affected: affected_steps_of(root, id),
        checks: check_rows(&declared_checks(root), row.job.baselines.as_ref()),
        approvals: approvals_of(root, id),
    }))
}

/// The marks of the job's decisions, or why they could not be read (the detail shows either).
type Marks = std::collections::BTreeMap<String, Vec<(String, usize)>>;

fn marks_of(root: &Path, id: &JobId, locale: Locale) -> (Option<Marks>, Option<String>) {
    match engine_decisions::current_marks(root, id) {
        Ok(m) => (Some(m), None),
        Err(e) => (None, Some(e.message(locale))),
    }
}

/// The lines of the project's approvals registry that belong to `id`, oldest first. A line that does not
/// have the shape is skipped: the registry is append-only text and a view must not fail on it.
fn approvals_of(root: &Path, id: &JobId) -> Vec<super::ApprovalEntry> {
    let text = orquesta_core::file::read_text(orquesta_core::paths::Project::new(root).approvals())
        .for_view()
        .unwrap_or_default();
    approval_entries(&text, id.as_str())
}

fn approval_entries(text: &str, job: &str) -> Vec<super::ApprovalEntry> {
    #[derive(serde::Deserialize)]
    struct Line {
        what: String,
        outcome: String,
        by: String,
        #[serde(default)]
        reason: Option<String>,
        job: String,
        unix: u64,
    }
    text.lines()
        .filter_map(|l| serde_json::from_str::<Line>(l).discard(Discard::NotTheShape))
        .filter(|l| l.job == job)
        .map(|l| super::ApprovalEntry {
            what: l.what,
            outcome: l.outcome,
            by: l.by,
            reason: l.reason,
            unix: l.unix,
        })
        .collect()
}

/// The names of the checks `.orquesta/baselines.yaml` declares, in order; none if it is absent or unreadable.
fn declared_checks(root: &Path) -> Vec<String> {
    orquesta_engine::baselines::read(root)
        .discard(Discard::View)
        .flatten()
        .map(|b| b.checks.into_iter().map(|c| c.name).collect())
        .unwrap_or_default()
}

/// Each declared check with its state. The engine stops at the first red check, so the ones before
/// it passed and the ones after it have no result; a check that was already red at the start is red.
fn check_rows(
    declared: &[String],
    last: Option<&orquesta_domain::baselines::Last>,
) -> Vec<super::CheckRow> {
    use orquesta_domain::baselines::Outcome;
    let old = last.map(|l| l.already_red_names()).unwrap_or_default();
    let failing = last.and_then(|l| match &l.outcome {
        Outcome::NotMet { check: Some(c), .. } | Outcome::CouldNot { check: Some(c), .. } => {
            Some(c.name.clone())
        }
        _ => None,
    });
    let reached = |name: &String| match (last.map(|l| &l.outcome), &failing) {
        (None, _) => false,
        (Some(Outcome::Pass), _) => true,
        (_, Some(f)) => {
            declared.iter().position(|d| d == name) < declared.iter().position(|d| d == f)
        }
        _ => false,
    };
    declared
        .iter()
        .map(|name| super::CheckRow {
            name: name.clone(),
            state: if old.contains(name) || failing.as_ref() == Some(name) {
                super::CheckState::Red
            } else if reached(name) {
                super::CheckState::Pass
            } else {
                super::CheckState::NotRun
            },
        })
        .collect()
}

/// The done steps older than the job's current scope; if they cannot be read, none.
fn affected_steps_of(root: &Path, id: &JobId) -> Vec<String> {
    job::affected_steps(root, id)
        .discard(Discard::View)
        .unwrap_or_default()
}

/// The current combination, with the request that added each step (if any).
/// The pending requests of the job; if they cannot be read, none.
fn requests_of(root: &Path, id: &JobId) -> Vec<queries::Pending> {
    queries::read_pending(root, id)
        .discard(Discard::View)
        .unwrap_or_default()
}

fn growth_records(
    growths: &[queries::History],
    locale: Locale,
) -> Vec<super::response::GrowthRecord> {
    growths
        .iter()
        .map(|h| super::response::GrowthRecord::new(h, locale))
        .collect()
}

fn with_requests(
    comb: Option<orquesta_domain::combination::Combination>,
    growths: &[queries::History],
    requests: &[queries::Pending],
) -> Option<CombinationWithRequests> {
    let requested_by = requested_by_step(growths, requests);
    comb.map(|c| CombinationWithRequests {
        steps: c
            .steps()
            .iter()
            .map(|step| {
                let requested_by = requested_by.get(&step.name).cloned();
                StepWithRequest {
                    step: step.to_raw(),
                    requested_by,
                }
            })
            .collect(),
    })
}

/// The pending items that belong to the job `id`, in the view's shape.
fn job_pending(
    root: &Path,
    rows: &[orquesta_engine::R<job::Row>],
    id: &str,
    locale: Locale,
) -> Result<Vec<super::Pending>, Box<orquesta_engine::Error>> {
    Ok(pending::pending_of(root, rows)?
        .into_iter()
        .filter(|p| p.job == id)
        .map(|p| super::Pending::from_engine(&p, locale))
        .collect())
}

/// The decisions that are still under research against the job's approved plan.
fn in_research_of(root: &Path, id: &JobId, ds: &[decisions::Decision]) -> Vec<String> {
    // View: an approved plan that cannot be read is already reported in the detail's combination
    // error; here it is shown as having no plan, so the person can open the job and fix it.
    let plan = job::queries::approved_plan(root, id);
    let approved = plan.discard(Discard::View).unwrap_or(None);
    ds.iter()
        .filter(|d| decisions::in_discovery(d, approved.as_ref()))
        .map(|d| d.id.clone())
        .collect()
}

/// Each decision with the job that owns its id, if it is an inherited question.
fn decisions_with_origin(ds: &[decisions::Decision]) -> Vec<DecisionWithFrom> {
    ds.iter()
        .map(|d| DecisionWithFrom {
            decision: d.clone(),
            de: d.id.split_once('/').map(|(t, _)| t.to_string()),
        })
        .collect()
}

/// For each step, the request that added it: the applied growths and the pending requests.
fn requested_by_step(
    growths: &[orquesta_engine::job::queries::History],
    pending_requests: &[orquesta_engine::job::queries::Pending],
) -> HashMap<String, String> {
    let mut requested_by: HashMap<String, String> = HashMap::new();
    for h in growths {
        if h.outcome == orquesta_engine::job::queries::HistoryOutcome::Applied {
            for step in &h.steps {
                requested_by.insert(step.clone(), h.asked.clone());
            }
        }
    }
    for p in pending_requests {
        for step in p.aggregates() {
            requested_by.entry(step).or_insert_with(|| p.asked.clone());
        }
    }
    requested_by
}

/// The growth requests that have not been applied yet, in the view's shape.
fn pending_growths(requests: &[orquesta_engine::job::queries::Pending]) -> Vec<PendingGrowth> {
    requests
        .iter()
        .map(|p| PendingGrowth {
            asked: p.asked.clone(),
            why: p.why.clone(),
            steps: p.steps.iter().map(|q| q.name.clone()).collect(),
        })
        .collect()
}

/// The dependency graph of a combination, ready for the view.
fn graph_of(c: &orquesta_domain::combination::Combination) -> Graph {
    let g = c.graph();
    Graph {
        mode: match g.mode {
            dag::Mode::Dag => "dag",
            dag::Mode::Linear => "lineal",
        },
        dependencies: g.dependencies.clone(),
        waves: g.waves.clone(),
        max_width: g.max_width(),
        errors: g.errors.iter().map(ToString::to_string).collect(),
    }
}

/// Fills in the git state of a detail. It is called on every read, also when the detail comes
/// from the cache.
pub fn complete_changes(
    root: &Path,
    id: &JobId,
    detail: &mut JobDetail,
) -> Result<(), Box<orquesta_engine::Error>> {
    detail.changes = changes::state(root, id)?;
    changes::with_counts(root, id, &mut detail.changes);
    detail.foreign = changes::foreign(root, id);
    detail.artifacts_area = artifact::list_area(root, id);
    detail.answer_path = queries::answer_path(root, id);
    detail.parallel = job::effective_parallel(root);
    detail.findings = artifact::findings(root, id);
    detail.origins = origins(root, id)?;
    Ok(())
}

/// The jobs this one starts from, with what its steps receive of each (read-only files and handoff
/// notes, `links::from_origins`) and whether the origin was approved again since it took it. It is
/// completed on every read: an origin in another project does not move this project's signature.
fn origins(root: &Path, id: &JobId) -> Result<Vec<super::OriginView>, Box<orquesta_engine::Error>> {
    let part_of = job::load(root, id)?.part_of;
    if part_of.is_empty() {
        return Ok(Vec::new());
    }
    // A broken origin is its own pending item (catch-up): here it only stops marking.
    let changed = orquesta_engine::links::changed_origins(root, id)
        .discard(Discard::View)
        .unwrap_or_default();
    let received = orquesta_engine::links::from_origins(root, id);
    let halted = orquesta_engine::links::halted_origins(&part_of);
    Ok(part_of
        .iter()
        .zip(received)
        .map(|(o, r)| super::OriginView {
            changed: changed
                .iter()
                .any(|c| c.job == o.job && c.root.as_os_str() == o.root.as_str()),
            job: o.job.clone(),
            project: o.project.clone(),
            root: r.root.display().to_string(),
            seen: o.seen,
            accessible: r.accessible,
            halted: halted.contains(&o.job),
            files: r.files.iter().map(|f| f.display().to_string()).collect(),
            deleted_files: r.deleted_files,
            notes: r.notes.into_iter().map(|(step, _)| step).collect(),
        })
        .collect())
}

/// The provenance of the plan: the proposer's runs (they are not guessed from the step name), the
/// original task, the proposal and the provenance. The trace is requested separately.
fn proposer(root: &Path, id: &JobId, row: &job::Row) -> Proposer {
    let mut runs = Vec::new();
    for (name, c) in job::queries::runs(root, id) {
        if !name.contains("proposer") {
            continue;
        }
        let interrupted = queries::run_interruption(root, id, &name);
        runs.push(RunProposer {
            name: name.clone(),
            session: c.session,
            when: queries::modified_log(root, id, &name)
                .and_then(|t| t.duration_since(UNIX_EPOCH).discard(Discard::Accessory))
                .map(|d| d.as_secs()),
            cost_usd: c.cost_usd,
            seconds: c.seconds,
            closed: c.closed,
            state: if interrupted.is_some() {
                "interrupted".to_string()
            } else {
                String::new()
            },
            interrupted_reason: interrupted,
            prompt: queries::prompt(root, id, &name).map(|p| trim(&p, MAX_PROMPT)),
        });
    }
    let registered = queries::provenance(root, id);
    let harness = registered.as_ref().and_then(|p| p.harness.clone());
    let model = registered.as_ref().and_then(|p| p.model.clone());
    let task = registered
        .as_ref()
        .and_then(|p| p.request.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&row.job.task)
        .to_string();
    // `previous`: the plan in force before this proposal. The UI compares against it to show what
    // the agent added, without inventing a new file.
    let files = queries::plan_files(root, id);
    Proposer {
        task,
        file: files.proposal.to_string(),
        current: files.current.to_string(),
        previous: files.previous.map(str::to_string),
        harness,
        model,
        source: if registered.is_some() {
            "proposer"
        } else {
            "unregistered"
        }
        .to_string(),
        runs,
    }
}

fn runs(
    root: &Path,
    id: &JobId,
    max: usize,
    plan: Option<&orquesta_domain::combination::Combination>,
) -> (Vec<RunDetail>, usize, usize) {
    let all = job::queries::runs(root, id);
    let total = all.len();
    let sessions = all
        .iter()
        .map(|(_, c)| c.session.clone().unwrap_or_default())
        .collect::<std::collections::HashSet<_>>()
        .len();
    let from = total.saturating_sub(max);
    let visible = &all[from..];
    let rows = visible
        .iter()
        .enumerate()
        .map(|(i, (name, c))| {
            let text = queries::log(root, id, name).unwrap_or_default();
            let harness = job::queries::log_harness(&text);
            let pr = progress(harness, &text);
            let tq = if i + WITH_TOUCHES >= visible.len() {
                touches(harness, &text, root)
            } else {
                orquesta_domain::run::Touches::default()
            };
            // The mark belongs to this specific run: it stays visible even when the job is resumed
            // later. A full approach from before the pause is not marked.
            let interrupted = queries::run_interruption(root, id, name);
            let class = super::run_class::classify(name, plan);
            RunDetail {
                name: name.clone(),
                role: class.role,
                shape: class.shape,
                subject: class.subject,
                step: class.step,
                state: if interrupted.is_some() {
                    "interrupted".to_string()
                } else {
                    String::new()
                },
                interrupted_reason: interrupted,
                closed: c.closed,
                events: pr.events,
                tools: pr.tools,
                errors: pr.errors,
                last: pr.last,
                cost_usd: c.cost_usd,
                session: c.session.clone(),
                seconds: c.seconds,
                rejections: c.rejections.len(),
                final_text: trim(&c.final_text, 4000),
                prompt: queries::prompt(root, id, name).map(|p| trim(&p, MAX_PROMPT)),
                files: tq.files,
                commands: tq.commands,
                when: queries::modified_log(root, id, name)
                    .and_then(|t| t.duration_since(UNIX_EPOCH).discard(Discard::Accessory))
                    .map(|d| d.as_secs()),
                log: format!("{name}.jsonl"),
            }
        })
        .collect();
    (rows, total, sessions)
}

fn trim(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

/// The current decisions, or the reason they could not be read.
fn current_decisions(
    root: &Path,
    id: &JobId,
    locale: Locale,
) -> (Vec<decisions::Decision>, Option<String>) {
    match engine_decisions::current(root, id) {
        Ok(d) => (d, None),
        Err(e) => (Vec::new(), Some(e.message(locale))),
    }
}

#[cfg(test)]
mod check_rows_tests {
    use super::*;
    use crate::view::{CheckRow, CheckState};
    use orquesta_domain::baselines::{CheckDetail, CheckExit, Last, Outcome};

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }
    fn last(outcome: Outcome, old: &[&str]) -> Last {
        Last {
            outcome,
            unix: 0,
            already_red: (!old.is_empty()).then(|| {
                old.iter()
                    .map(|n| CheckDetail {
                        name: n.to_string(),
                        exit: CheckExit::Code(1),
                        tail: String::new(),
                    })
                    .collect()
            }),
        }
    }
    fn states(rows: Vec<CheckRow>) -> Vec<CheckState> {
        rows.into_iter().map(|r| r.state).collect()
    }
    fn not_met(name: &str) -> Outcome {
        Outcome::NotMet {
            reason: orquesta_core::Text::new("x", "x"),
            check: Some(CheckDetail {
                name: name.into(),
                exit: CheckExit::Code(1),
                tail: String::new(),
            }),
        }
    }

    #[test]
    fn passing_run_marks_all_pass_and_no_run_marks_none() {
        let d = names(&["tests", "build", "lint"]);
        assert_eq!(
            states(check_rows(&d, Some(&last(Outcome::Pass, &[])))),
            vec![CheckState::Pass; 3]
        );
        assert_eq!(states(check_rows(&d, None)), vec![CheckState::NotRun; 3]);
    }

    #[test]
    fn the_run_stopped_at_the_first_red_so_later_checks_have_no_result() {
        let d = names(&["tests", "build", "lint"]);
        let got = states(check_rows(&d, Some(&last(not_met("build"), &[]))));
        assert_eq!(
            got,
            vec![CheckState::Pass, CheckState::Red, CheckState::NotRun]
        );
    }

    #[test]
    fn a_check_red_since_the_start_is_red_and_not_the_jobs_failure() {
        let d = names(&["tests", "lint"]);
        let got = states(check_rows(&d, Some(&last(Outcome::Pass, &["lint"]))));
        assert_eq!(got, vec![CheckState::Pass, CheckState::Red]);
    }
}

#[cfg(test)]
mod approval_entries_tests {
    use super::approval_entries;

    #[test]
    fn only_the_lines_of_the_job_come_out_in_order_and_a_broken_line_is_skipped() {
        let text = concat!(
            r#"{"changed_lines":0,"reason":null,"by":"a","what":"combination","outcome":"as_is","job":"r1","unix":10}"#,
            "\n",
            r#"{"changed_lines":0,"reason":null,"by":"a","what":"combination","outcome":"as_is","job":"r3","unix":11}"#,
            "\nnot json\n",
            r#"{"changed_lines":2,"reason":"falta moneda","by":"a","what":"combination","outcome":"rejected","job":"r1","unix":12}"#,
            "\n",
        );
        let got = approval_entries(text, "r1");
        assert_eq!(
            got.iter()
                .map(|e| (e.outcome.as_str(), e.unix))
                .collect::<Vec<_>>(),
            [("as_is", 10), ("rejected", 12)]
        );
        assert_eq!(got[1].reason.as_deref(), Some("falta moneda"));
    }
}
