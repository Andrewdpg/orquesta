use super::read::load;
use super::types::{Gate, Halt, Stoppage, Which};
use crate::R;
use orquesta_core::JobId;
use orquesta_core::paths::{OpenJob, Project, REJECTION};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination::{self, Combination};
use orquesta_domain::harness::Harness;
use orquesta_domain::run::{Run, StepCost, Touches};
use orquesta_env::harness::{harness_from_header, read_run, touches};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The harness that wrote a log: the header it left when it started. A log without it is read as Claude's
/// (the only harness before the header existed).
pub fn log_harness(log: &str) -> Harness {
    harness_from_header(log).unwrap_or(Harness::Claude)
}

/// The job's logs in run order (the `NN-` prefix gives it).
pub fn runs(root: &Path, id: &JobId) -> Vec<(String, Run)> {
    let d = Project::new(root).job(id).dir();
    let mut names: Vec<String> = orquesta_core::file::list(&d)
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".jsonl")
                .map(String::from)
        })
        .collect();
    names.sort();
    // Each run's own cost: with accumulated cost, what grew since the previous one of the same session
    // (verified: Claude's accumulated figure is exactly head + teammates of the whole session).
    // A run without data does not move the base: the next one with data subtracts against the last one that had it.
    let mut previous: HashMap<String, f64> = HashMap::new();
    let mut out = Vec::new();
    for n in names {
        let paths = Project::new(root).job(id);
        let log = orquesta_core::file::read_text(paths.log(&n))
            .for_view()
            .unwrap_or_default();
        let err = orquesta_core::file::read_text(paths.log_err(&n))
            .for_view()
            .unwrap_or_default();
        let harness = log_harness(&log);
        let mut c = read_run(harness, &log, &err);
        if let Some(total) = c.session_cost {
            let before = c
                .session
                .as_ref()
                .and_then(|s| previous.insert(s.clone(), total))
                .unwrap_or(0.0);
            c.cost_usd = (total - before).max(0.0);
        }
        // What the host measured wins if it is higher: the log is written by the agent (review 11, step 11).
        if let Some(m) =
            orquesta_core::file::read_json::<crate::store::Measured>(&paths.measured(&n)).for_view()
        {
            c.cost_usd = c.cost_usd.max(m.usd);
        }
        out.push((n, c));
    }
    out
}

/// What the last run wrote, to count it when a step finishes. It reuses the same parsing as `activity`:
/// it shows that agent's, not the project's state nor that of earlier runs.
pub fn last_touches(root: &Path, id: &JobId) -> Touches {
    let cs = runs(root, id);
    let Some((name, _)) = cs.last() else {
        return Touches::default();
    };
    // A retry for shape is part of the same step: what the first attempt touched also counts,
    // as in `step_cost`.
    let n = step_runs(name);
    let mut t = Touches::default();
    for (name, _) in cs.iter().rev().take(n).rev() {
        let log = orquesta_core::file::read_text(Project::new(root).job(id).log(name))
            .for_view()
            .unwrap_or_default();
        let harness = log_harness(&log);
        let its_touches = touches(harness, &log, root);
        for a in its_touches.files {
            if !t.files.contains(&a) {
                t.files.push(a);
            }
        }
        for c in its_touches.commands {
            if !t.commands.contains(&c) {
                t.commands.push(c);
            }
        }
    }
    t
}

pub fn step_cost(root: &Path, id: &JobId) -> StepCost {
    let cs = runs(root, id);
    let Some((name, last_run)) = cs.last() else {
        return StepCost::default();
    };
    // A retry for shape is part of the same step, as in `require_no_rejections`.
    let n = step_runs(name);
    let (before, step) = cs.split_at(cs.len().saturating_sub(n));
    StepCost {
        usd: (!last_run.no_cost_data()).then(|| step.iter().map(|(_, c)| c.cost_usd).sum()),
        session_usd: last_run.session_cost,
        no_data_before: before
            .iter()
            .rev()
            .filter(|(_, c)| c.session == last_run.session)
            .take_while(|(_, c)| c.no_cost_data())
            .count(),
    }
}

/// The step that was about to launch, with the name the person uses and not the log's.
pub(super) fn missing_step(name: &str) -> Which {
    let step = name.split_once('-').map_or(name, |(_, p)| p);
    if step.starts_with("review") {
        Which::Review
    } else if step.starts_with("fix") {
        Which::Fix
    } else if step.starts_with("follow-up") {
        Which::FollowUp
    } else if step.starts_with("proposer") {
        Which::Proposal
    } else if step == "author" {
        Which::Author
    } else {
        Which::Step(step.to_string())
    }
}

/// Before launching any agent: if the job's accumulated cost already reached the cap, it is not launched.
/// It is `Gate` so that a combination halts like any other gate. Without `job.yaml` (the author of
/// `new`, the proposer of a plan) there is no accumulated cost nor cap to look at.
/// What is left of the job's cap; `None` if it has none.
pub(super) fn remaining(root: &Path, id: &JobId) -> crate::R<Option<f64>> {
    if !crate::job::persistence::exists(&Project::new(root).job(id)) {
        return Ok(None);
    }
    let Some(cap) = load(root, id)?.max_cost() else {
        return Ok(None);
    };
    let spent: f64 = runs(root, id).iter().map(|(_, c)| c.cost_usd).sum();
    Ok(Some((cap - spent).max(0.0)))
}

pub(super) fn require_cap(root: &Path, id: &JobId, name: &str) -> Result<(), Halt> {
    if !crate::job::persistence::exists(&Project::new(root).job(id)) {
        return Ok(());
    }
    let t = load(root, id)?;
    let Some(cap) = t.max_cost() else {
        return Ok(());
    };
    let cs = runs(root, id);
    let spent: f64 = cs.iter().map(|(_, c)| c.cost_usd).sum();
    if spent < cap {
        return Ok(());
    }
    let no_data = cs.iter().filter(|(_, c)| c.no_cost_data()).count();
    Err(Halt::Stopped(Stoppage::Gate(Gate::CostCap {
        id: id.to_string(),
        spent,
        cap,
        step: missing_step(name),
        no_data,
    })))
}

/// What stops a step from starting: the cost cap, and too many open questions for one that can raise more.
pub(super) fn require_launchable(
    root: &Path,
    id: &JobId,
    name: &str,
    raises_questions: bool,
) -> Result<(), Halt> {
    require_cap(root, id, name)?;
    if raises_questions {
        require_room_for_questions(root, id, name)?;
    }
    Ok(())
}

/// The most open questions a job may carry before a step that can raise more starts. Free ones halt
/// nothing, so without this a job piles them up (37 open of 51 in the incident of 2026-11-25).
pub const OPEN_QUESTIONS_LIMIT: usize = 20;

/// A step that can raise questions does not start while too many wait for a person. Research steps
/// (`discover-q-*`) are what lowers the count and always run.
pub(super) fn require_room_for_questions(root: &Path, id: &JobId, name: &str) -> Result<(), Halt> {
    if !crate::job::persistence::exists(&Project::new(root).job(id)) || name.contains("discover-q-")
    {
        return Ok(());
    }
    let open = crate::decisions::current(root, id)?
        .iter()
        .filter(|d| d.mark == orquesta_domain::decisions::Mark::Open)
        .count();
    if open < OPEN_QUESTIONS_LIMIT {
        return Ok(());
    }
    Err(Halt::Stopped(Stoppage::Gate(Gate::OpenQuestions {
        id: id.to_string(),
        open,
        limit: OPEN_QUESTIONS_LIMIT,
        step: missing_step(name),
    })))
}

/// Reserves `count` consecutive numbers (a fan-out) and returns the first: no other node slips in
/// between.
pub(crate) fn reserve_block(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    count: usize,
) -> R<usize> {
    super::persistence::with_section(owner, root, id, |s| Ok(s.reserve_run(count)))
}

/// The name of the retry a step makes when its output does not have the requested shape. The retry
/// is part of the same step as the run it follows (see `step_runs`).
pub(crate) fn shape_retry_name(step: &str) -> String {
    orquesta_domain::log_name::LogName::shape_retry(step)
}

pub(crate) fn is_shape_retry(name: &str) -> bool {
    orquesta_domain::log_name::LogName::parse(name).shape
}

/// How many runs the step whose last run is `name` has: a shape retry counts with the run before it.
fn step_runs(name: &str) -> usize {
    if is_shape_retry(name) { 2 } else { 1 }
}

/// The next run's name (`NN-step`). The `NN` is reserved in a transaction: two threads or two processes
/// never get the same one, and a listing that fails does not make it go back to `01` (C2.6).
pub(crate) fn next(owner: &orquesta_core::Owner, root: &Path, id: &JobId, step: &str) -> R<String> {
    let n = super::persistence::with_section(owner, root, id, |s| Ok(s.reserve_run(1)))?;
    Ok(format!("{n:02}-{step}"))
}

/// A step's rejection stays on disk until a person sees it: a clean retry does not erase the record
/// that the harness denied it something.
pub(super) fn step_rejection(t: &OpenJob, name: &str) -> PathBuf {
    t.rejection(name)
}

pub(super) fn require_no_rejections(root: &Path, id: &JobId, seen: bool) -> R<()> {
    let d = Project::new(root).job(id).dir();
    // It is a gate: if the folder cannot be listed, it does not pass (review 9, A3).
    let pending: Vec<(String, String)> = orquesta_core::file::list(&d)
        .if_exists()?
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            if !n.starts_with(REJECTION) || !n.ends_with(".txt") {
                return None;
            }
            Some((
                n,
                orquesta_core::file::read_text(e.path())
                    .for_view()
                    .unwrap_or_default(),
            ))
        })
        .collect();
    if seen {
        for (n, _) in &pending {
            let p = d.join(n);
            orquesta_core::file::delete_if_exists(&p)?;
        }
        return Ok(());
    }
    if !pending.is_empty() {
        let detail: Vec<String> = pending
            .iter()
            .map(|(n, t)| format!("{n}: {}", t.trim()))
            .collect();
        return Err(crate::job::error::Error::PermissionsRejected {
            id: id.to_string(),
            count: pending.len(),
            detail: detail.join("\n  "),
        }
        .into());
    }
    let cs = runs(root, id);
    let Some((name, _)) = cs.last() else {
        return Ok(());
    };
    // A retry for shape is part of the same step: what was rejected in the first attempt also halts it.
    let n = step_runs(name);
    let rejections: Vec<String> = cs
        .iter()
        .rev()
        .take(n)
        .flat_map(|(_, c)| c.rejections.clone())
        .collect();
    if rejections.is_empty() {
        return Ok(());
    }
    Err(crate::job::error::Error::RunPermissionsRejected {
        name: name.clone(),
        id: id.to_string(),
        count: rejections.len(),
        detail: rejections.join("\n  "),
    }
    .into())
}

pub(in crate::job) fn last_step_log(
    d: &Path,
    c: &Combination,
    name: &str,
) -> Option<(String, Option<String>)> {
    let mut logs: Vec<String> = orquesta_core::file::list(d)
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.file_name().into_string().discard(Discard::NotTheShape))
        .filter(|n| n.ends_with(".jsonl"))
        .collect();
    logs.sort();
    logs.into_iter().rev().find_map(|n| {
        let (i, _) = log_owner(&n, c.steps())?;
        if c.steps()[i].name != name {
            return None;
        }
        let text = orquesta_core::file::read_text(d.join(&n)).for_view()?;
        let harness = crate::job::logs::log_harness(&text);
        let log = n.trim_end_matches(".jsonl").to_string();
        Some((log, read_run(harness, &text, "").session))
    })
}

/// The step that owns `NN-<paso>[-<elemento>].jsonl` and the element it names. The most specific name
/// wins, as with the `hecho-` marks: `map-largo` does not take the logs of `map`.
pub fn log_owner(log: &str, steps: &[combination::Step]) -> Option<(usize, Option<String>)> {
    let name = orquesta_domain::log_name::LogName::parse(log);
    name.number?;
    let (i, element) = name.owner(steps.iter().map(|s| s.name.as_str()))?;
    Some((i, element.map(str::to_string)))
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use std::fs;

    #[test]
    fn harness_comes_from_header_not_content() {
        let with_header = format!(
            "{}\n{{\"sessionID\":\"x\"}}",
            orquesta_env::harness::header(Harness::Claude)
        );
        assert_eq!(log_harness(&with_header), Harness::Claude);
        let without_header = "{\"sessionID\":\"x\"}";
        assert_eq!(log_harness(without_header), Harness::Claude);
    }

    #[test]
    fn accumulated_session_cost_is_not_counted_twice() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let claude = |s: &str, usd: f64| {
            format!(
                r#"{{"type":"result","session_id":"{s}","total_cost_usd":{usd},"duration_ms":1000,"result":"x","permission_denials":[]}}"#
            )
        };
        fs::write(d.join("01-author.jsonl"), claude("author", 1.0)).unwrap();
        fs::write(d.join("02-reviewer.jsonl"), claude("reviewer", 0.4)).unwrap();
        fs::write(d.join("03-fix.jsonl"), claude("author", 1.5)).unwrap();
        // OpenCode already reports only the run's own cost: nothing is subtracted.
        let opencode = |usd: f64| {
            format!(
                "# orquesta-harness: opencode\n{{\"type\":\"step_finish\",\"sessionID\":\"oc\",\"part\":{{\"cost\":{usd}}}}}"
            )
        };
        fs::write(d.join("04-continue.jsonl"), opencode(0.3)).unwrap();
        fs::write(d.join("05-continue.jsonl"), opencode(0.2)).unwrap();
        let costs: Vec<f64> = runs(root.path(), &id("t"))
            .iter()
            .map(|(_, c)| c.cost_usd)
            .collect();
        assert_eq!(costs, vec![1.0, 0.4, 0.5, 0.3, 0.2]);
    }

    #[test]
    fn a_run_without_result_does_not_move_base_of_its_session() {
        // What happened in Inerxia: the computer shut down in the middle of a run and the next one
        // reported the whole accumulated cost of the session as if it were its own.
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let result = |usd: f64| {
            format!(
                r#"{{"type":"result","session_id":"s","total_cost_usd":{usd},"duration_ms":1000,"result":"x","permission_denials":[]}}"#
            )
        };
        fs::write(d.join("01-author.jsonl"), result(1.0)).unwrap();
        fs::write(
            d.join("02-continue.jsonl"),
            r#"{"type":"system","subtype":"init","session_id":"s"}"#,
        )
        .unwrap();
        fs::write(d.join("03-continue.jsonl"), result(2.5)).unwrap();
        let cs = runs(root.path(), &id("t"));
        let costs: Vec<(f64, Option<f64>, bool)> = cs
            .iter()
            .map(|(_, c)| (c.cost_usd, c.session_cost, c.no_cost_data()))
            .collect();
        assert_eq!(
            costs,
            vec![
                (1.0, Some(1.0), false),
                (0.0, None, true),
                (1.5, Some(2.5), false)
            ]
        );
        let p = step_cost(root.path(), &id("t"));
        assert_eq!(
            (p.usd, p.session_usd, p.no_data_before),
            (Some(1.5), Some(2.5), 1)
        );
    }

    #[test]
    fn final_touches_are_those_of_the_last_run() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let canon = root.path().canonicalize().unwrap();
        let writes = |tool: &str, file: &Path| {
            serde_json::json!({
                "type": "assistant",
                "message": { "content": [
                    { "type": "tool_use", "name": tool, "input": { "file_path": file.to_str().unwrap() } }
                ]}
            })
            .to_string()
        };
        fs::write(
            d.join("01-author.jsonl"),
            writes("Write", &canon.join("before.md")),
        )
        .unwrap();
        fs::write(
            d.join("02-continue.jsonl"),
            writes("Edit", &canon.join("after.md")),
        )
        .unwrap();
        assert_eq!(last_touches(root.path(), &id("t")).files, vec!["after.md"]);
    }

    #[test]
    fn retry_for_form_keeps_touches_of_first_attempt() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        let canon = root.path().canonicalize().unwrap();
        let edit = serde_json::json!({
            "type": "assistant",
            "message": { "content": [
                { "type": "tool_use", "name": "Edit", "input": { "file_path": canon.join("fixed.md").to_str().unwrap() } }
            ]}
        })
        .to_string();
        let form_fix = serde_json::json!({
            "type": "assistant",
            "message": { "content": [
                { "type": "text", "text": "done" }
            ]}
        })
        .to_string();
        fs::write(d.join("01-fix.jsonl"), edit).unwrap();
        fs::write(d.join("02-fix-shape.jsonl"), form_fix).unwrap();
        assert_eq!(last_touches(root.path(), &id("t")).files, vec!["fixed.md"]);
    }

    /// Runs `f` with `dir` without read permission (but with traverse permission) and restores it.
    fn without_read<T>(dir: &std::path::Path, f: impl FnOnce() -> T) -> T {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o300)).unwrap();
        let r = f();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        r
    }

    /// The rejection gate does not answer "no rejections" because it could not look (review 9, A3).
    #[test]
    fn rejection_gate_does_not_pass_if_it_cannot_look() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("t")).dir();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("rejection-author.txt"), "denied Bash").unwrap();
        assert!(require_no_rejections(root.path(), &id("t"), false).is_err());
        let r = without_read(&d, || require_no_rejections(root.path(), &id("t"), false));
        assert!(
            r.is_err(),
            "passed without being able to list the job folder"
        );
    }

    /// Review 11, C2.6: the run number is assigned in a transaction, not by listing the folder. Threads
    /// in parallel (the nodes of a DAG) never get the same one, and a block from a fan-out does not
    /// overlap with another number.
    #[test]
    fn run_numbers_do_not_repeat_across_threads() {
        let root = tempfile::tempdir().unwrap();
        let names = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    let n = next(
                        &orquesta_core::Owner::for_test(),
                        root.path(),
                        &id("t"),
                        "x",
                    )
                    .unwrap();
                    names.lock().unwrap().push(n);
                });
            }
        });
        let mut names = names.into_inner().unwrap();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 8, "{names:?}");
        let block =
            reserve_block(&orquesta_core::Owner::for_test(), root.path(), &id("t"), 3).unwrap();
        assert_eq!(block, 9);
        assert_eq!(
            next(
                &orquesta_core::Owner::for_test(),
                root.path(),
                &id("t"),
                "y"
            )
            .unwrap(),
            "12-y"
        );
    }
}
