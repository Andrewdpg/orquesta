use orquesta_core::JobId;
use orquesta_domain::job::Job;
use orquesta_engine::job::{
    Element, InProgress, Row, in_progress, load, log_harness, log_owner, read_interruption,
    require_approved, runs,
};

use orquesta_core::paths::{OpenJob, Project};
use orquesta_core::{Discard, Discardable};
use orquesta_domain::combination;
use orquesta_domain::combination::{Combination, StepKind};
use orquesta_engine::R;
use orquesta_engine::baselines;
use orquesta_env::harness::{progress, touches};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

pub fn state(root: &Path) -> Vec<R<Row>> {
    // ponytail: a name that is not a valid id is skipped (it used to give a row with an error).
    let mut ids: Vec<JobId> = orquesta_core::file::list(Project::new(root).jobs())
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| JobId::new(n).discard(Discard::NotTheShape))
        })
        .filter(|id| orquesta_store::exists(&Project::new(root).job(id)))
        .collect();
    ids.sort();
    ids.into_iter()
        .filter_map(|id| match row(root, &id) {
            Ok(f) if f.job.archived => None,
            other => Some(other),
        })
        .collect()
}

pub fn row(root: &Path, id: &JobId) -> R<Row> {
    let mut job = load(root, id)?;
    // An old result is not shown if the project no longer declares baselines that verify it. A read
    // error is not erased here: the command that reads the baselines reports it.
    if job.baselines.is_some()
        && let Some(b) = baselines::read(root).discard(Discard::View)
        && !b.is_some_and(|b| b.verifies())
    {
        job.baselines = None;
    }
    let cs = runs(root, id);
    let lock = in_progress(root, id);
    let open = Project::new(root).job(id);
    // Read once: the cursor, the fan-out block and the step count all come from the same two reads.
    let approved = require_approved(root, &open).discard(Discard::View);
    let state = orquesta_store::progress_of(&open.dir());
    let in_progress = approved
        .as_ref()
        .and_then(|c| in_progress_of(root, id, &job, c, &state));
    let cursor = approved.as_ref().map_or(0, |c| state.dag.cursor(c));
    let steps_total = approved.as_ref().map_or(0, |c| c.steps().len());
    let out_of_date = out_of_date(root, id, &job);
    let changed_unix = changed_unix(&Project::new(root).job(id).dir());
    Ok(Row {
        out_of_date,
        changed_unix,
        cursor,
        steps_total,
        runs: cs.len(),
        cost_usd: cs.iter().map(|(_, c)| c.cost_usd).sum(),
        seconds: cs.iter().map(|(_, c)| c.seconds).sum(),
        no_cost_data: cs.iter().filter(|(_, c)| c.no_cost_data()).count(),
        rejections: cs.last().map_or(0, |(_, c)| c.rejections.len()),
        last_run: cs.last().map(|(n, _)| n.clone()),
        id: id.clone(),
        job,
        in_progress,
        lock,
        interrupted: read_interruption(&Project::new(root).job(id)),
    })
}

/// The newest modification time among the files of the job's folder, in unix seconds.
fn changed_unix(dir: &Path) -> u64 {
    orquesta_core::file::list(dir)
        .for_view()
        .unwrap_or_default()
        .iter()
        .filter_map(|e| modified(&e.path()))
        .filter_map(|t| {
            t.duration_since(SystemTime::UNIX_EPOCH)
                .discard(Discard::View)
        })
        .map(|d| d.as_secs())
        .max()
        .unwrap_or(0)
}

/// The origins whose base changed under the job. An origin that cannot be read is already its own
/// pending item (`pending::sources::from_news`): here it only stops marking.
fn out_of_date(root: &Path, id: &JobId, job: &Job) -> Vec<String> {
    if job.part_of.is_empty() || job.stage() == orquesta_domain::job::Stage::Closed {
        return Vec::new();
    }
    orquesta_engine::links::changed_origins(root, id)
        .discard(Discard::View)
        .unwrap_or_default()
        .into_iter()
        .map(|c| c.job)
        .collect()
}

/// The activity of a fan-out element while its logs are being collected.
struct Advance {
    name: String,
    events: usize,
    tools: usize,
    errors: usize,
    last: String,
    ready: bool,
    modified: Option<SystemTime>,
    files: Vec<String>,
    commands: Vec<String>,
}

pub(super) fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .discard(Discard::View)
}

/// Not every harness brings a timestamp inside the log, and the one they bring is not always that of
/// the last write: the file system does know when it was last touched.
pub(super) fn seconds_since(m: Option<SystemTime>, now: SystemTime) -> u64 {
    m.and_then(|m| now.duration_since(m).discard(Discard::View))
        .map_or(0, |d| d.as_secs())
}

/// The areas that the approved map says to research, in order. `None` if the map cannot be read:
/// without it, it is not known how many areas there are, and `total` comes from the logs that already exist.
pub(super) fn areas_to_research(
    t: &OpenJob,
    c: &Combination,
    decl: &combination::Step,
) -> Option<Vec<String>> {
    let StepKind::Researches { map, .. } = &decl.kind else {
        return None;
    };
    let q = c.steps().iter().find(|q| &q.name == map)?;
    let p = t.step_approved(&q.name).join(q.map_file()?);
    let map = orquesta_domain::research::read_map(&orquesta_core::file::read_text(p).for_view()?)
        .discard(Discard::View)?;
    Some(orquesta_domain::research::to_research(&map, None))
}

/// The fan-out progress at the cursor. It is best-effort: `state` cannot fail because a progress view
/// does not find the combination or the map; in that case it simply does not show the block.
fn in_progress_of(
    root: &Path,
    id: &JobId,
    t: &Job,
    c: &Combination,
    state: &orquesta_store::Progress,
) -> Option<InProgress> {
    // Only these stages can have a step running. While `run` works, the stage remains the one from before
    // it started: there is no "running" state that someone has to maintain.
    t.allows(&orquesta_domain::verb::Verb::Run)
        .discard(Discard::NotTheShape)?;
    let d = Project::new(root).job(id).dir();
    let i = state.dag.cursor(c);
    let decl = c.steps().get(i)?;
    // The denominator is what is declared; the logs only say what started and how it is going. If the map
    // of a research cannot be read, the total is not invented: the block is turned off.
    let declared = match (decl.divergence_mode(), &decl.kind) {
        (Some((_, approaches)), _) => approaches.to_vec(),
        (None, StepKind::Researches { .. }) => {
            areas_to_research(&Project::new(root).job(id), c, decl)?
        }
        _ => return None,
    };
    // If all the areas are verified, no researchers are launched: there is no fan-out to show, even though
    // the step still re-checks the evidence.
    if declared.is_empty() {
        return None;
    }
    let names = logs_in(&d);
    let mut elements: Vec<Advance> = Vec::new();
    let mut last_run = None;
    for raw in &names {
        let Some((owner, Some(name))) = log_owner(raw, c.steps()) else {
            continue;
        };
        if owner != i {
            continue;
        }
        // A retry by form is the same element, not a new one: its activity is added and the `last` kept
        // is that of the most recent log. The judge of a divergence is not a fan-out element either and is
        // left out when filtering by the declared approaches, but its write does count to know whether the
        // step is still alive.
        let p = d.join(raw);
        let m = modified(&p);
        last_run = last_run.max(m);
        if !declared.contains(&name) {
            continue;
        }
        // The `hecho-` mark is written by orquesta only once the element has finished and passed its check.
        // A `result` is not enough: in a Claude team there is one per wake-up of the head, and OpenCode does
        // not emit it.
        let ready = state
            .elements
            .get(&decl.name)
            .is_some_and(|e| e.contains_key(&name));
        let text = orquesta_core::file::read_text(&p)
            .for_view()
            .unwrap_or_default();
        let harness = log_harness(&text);
        let pr = progress(harness, &text);
        let tq = touches(harness, &text, root);
        merge_advance(
            &mut elements,
            Advance {
                name,
                events: pr.events,
                tools: pr.tools,
                errors: pr.errors,
                last: pr.last,
                ready,
                modified: m,
                files: tq.files,
                commands: tq.commands,
            },
        );
    }
    // The declaration's order takes precedence, so that the elements do not move around between runs of `state`.
    elements.sort_by_key(|e| {
        declared
            .iter()
            .position(|n| n == &e.name)
            .unwrap_or(usize::MAX)
    });
    let now = orquesta_core::now();
    Some(InProgress {
        step: decl.name.clone(),
        total: declared.len(),
        ready_nodes: elements.iter().filter(|e| e.ready).count(),
        no_activity: last_run.map(|m| seconds_since(Some(m), now)),
        elements: elements.into_iter().map(|e| element_of(e, now)).collect(),
    })
}

/// The `.jsonl` logs of a job's folder, in order.
fn logs_in(d: &Path) -> Vec<String> {
    let mut names: Vec<String> = orquesta_core::file::list(d)
        .for_view()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.file_name().into_string().discard(Discard::View))
        .filter(|n| n.ends_with(".jsonl"))
        .collect();
    names.sort();
    names
}

/// Adds a log to its element if it already exists in `elements`; otherwise it adds it.
fn merge_advance(elements: &mut Vec<Advance>, new: Advance) {
    match elements.iter_mut().find(|e| e.name == new.name) {
        Some(e) => {
            e.events += new.events;
            e.tools += new.tools;
            e.errors += new.errors;
            e.ready = new.ready;
            for a in new.files {
                if !e.files.contains(&a) {
                    e.files.push(a);
                }
            }
            for c in new.commands {
                if !e.commands.contains(&c) {
                    e.commands.push(c);
                }
            }
            if new.modified >= e.modified {
                e.last = new.last;
                e.modified = new.modified;
            }
        }
        None => elements.push(new),
    }
}

/// The shape the view takes for a fan-out element, with its seconds without activity.
fn element_of(e: Advance, now: SystemTime) -> Element {
    Element {
        name: e.name,
        events: e.events,
        tools: e.tools,
        errors: e.errors,
        last: e.last,
        seconds: seconds_since(e.modified, now),
        ready: e.ready,
        files: e.files,
        commands: e.commands,
    }
}

/// The most recent log of the step at the cursor and, if it belongs to a fan-out, its element. The last
/// log of the job may be that of an earlier step: for the "now" view, the one at the cursor takes precedence.
pub(crate) fn cursor_log(root: &Path, id: &JobId) -> Option<(String, Option<String>)> {
    let d = Project::new(root).job(id).dir();
    let c = require_approved(root, &Project::new(root).job(id)).discard(Discard::View)?;
    let cursor = orquesta_store::progress_of(&Project::new(root).job(id).dir())
        .dag
        .cursor(&c);
    let names = logs_in(&d);
    names
        .into_iter()
        .filter_map(|n| {
            let (owner, element) = log_owner(&n, c.steps())?;
            (owner == cursor).then_some((n, element))
        })
        .next_back()
}

/// How many steps the approved combination declares. `None` if there is no readable one yet.
pub(crate) fn declared_steps(root: &Path, id: &JobId) -> Option<usize> {
    let text = orquesta_store::plan(&Project::new(root).job(id), orquesta_store::Plan::Approved)
        .discard(Discard::View)??;
    orquesta_engine::combination::read(root, &text)
        .discard(Discard::View)
        .map(|c| c.steps().len())
}

/// How many seconds ago the file was last written, if it exists.
pub(crate) fn seconds_since_last_write(p: &Path) -> Option<u64> {
    let m = modified(p)?;
    orquesta_core::now()
        .duration_since(m)
        .discard(Discard::View)
        .map(|d| d.as_secs())
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use orquesta_domain::harness::Harness;
    use orquesta_engine::job::{clear_interruption, mark_interrupted};

    #[test]
    fn interruption_is_read_in_row_and_cleared_by_next_action() {
        let root = tempfile::tempdir().unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "something".into(),
                "s".into(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        fs::create_dir_all(Project::new(root.path()).job(&id("t")).dir()).unwrap();
        orquesta_store::test_support::save_job(root.path(), &id("t"), &t);
        mark_interrupted(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            Some("stopped from the UI"),
        )
        .unwrap();
        assert_eq!(
            row(root.path(), &id("t")).unwrap().interrupted.as_deref(),
            Some("stopped from the UI")
        );
        clear_interruption(&orquesta_core::Owner::for_test(), root.path(), &id("t")).unwrap();
        assert!(row(root.path(), &id("t")).unwrap().interrupted.is_none());
    }

    #[test]
    fn state_shows_ongoing_fan_out_progress() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("x")).dir();
        fs::create_dir_all(&d).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "t".into(),
                String::new(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        orquesta_store::test_support::save_job(root.path(), &id("x"), &t);
        orquesta_store::test_support::write_to(
            &d,
            orquesta_core::paths::APPROVED_COMBINATION,
            "steps:
  - name: idea
    harness: claude
    model: m
    session: new
    task: propose
    divergence: [generalize, eliminate, minimal]
",
        );
        let finished = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}
{"type":"result","session_id":"s"}"#;
        let running = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"rg x"}},{"type":"tool_use","name":"Edit","input":{"file_path":"/tmp/x.md"}},{"type":"tool_use","name":"Read"}]}}"#;
        fs::write(d.join("01-idea-generalize.jsonl"), finished).unwrap();
        fs::write(d.join("02-idea-eliminate.jsonl"), running).unwrap();
        // A `result` without the mark is not enough: it may be a wake-up of a team, not the end.
        fs::write(d.join("03-idea-minimal.jsonl"), "{\"type\":\"result\"}").unwrap();
        // The element verified in the progress is what says it finished and passed its check.
        orquesta_store::test_support::edit_progress_in(&d, |p| {
            p.elements
                .entry("idea".into())
                .or_default()
                .insert("generalize".into(), 1);
        });

        let rows = state(root.path());
        assert_eq!(rows.len(), 1);
        let e = rows
            .into_iter()
            .next()
            .unwrap()
            .unwrap()
            .in_progress
            .expect("fan-out is in progress");
        assert_eq!((e.step.as_str(), e.total, e.ready_nodes), ("idea", 3, 1));
        let names: Vec<&str> = e.elements.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["generalize", "eliminate", "minimal"]);
        assert!(e.elements[0].ready && !e.elements[1].ready && !e.elements[2].ready);
        assert_eq!(
            (
                e.elements[0].events,
                e.elements[0].tools,
                e.elements[0].last.as_str()
            ),
            (2, 1, "result")
        );
        assert_eq!(
            (
                e.elements[1].events,
                e.elements[1].tools,
                e.elements[1].last.as_str()
            ),
            (1, 3, "assistant")
        );
        assert_eq!(e.elements[2].last, "result");
        assert_eq!(e.elements[1].files, ["/tmp/x.md"]);
        assert_eq!(e.elements[1].commands, ["rg x"]);
    }

    #[test]
    fn research_map_does_not_invent_progress() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("x")).dir();
        fs::create_dir_all(&d).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "t".into(),
                String::new(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        orquesta_store::test_support::save_job(root.path(), &id("x"), &t);
        orquesta_store::test_support::write_to(
            &d,
            orquesta_core::paths::APPROVED_COMBINATION,
            "steps:
  - name: ideas
    harness: claude
    model: m
    session: new
    task: propose
    map_divergence: [actors, risks, dependencies]
  - name: map
    harness: claude
    model: m
    session: new
    task: merge
    writes: [.orquesta-map/]
    proposes_map: true
  - name: approve-map
    approves: map
  - name: research
    harness: claude
    model: m
    session: new
    task: investigate
    writes: [docs/]
    researches: map
",
        );
        // The cursor stays at `research`: the three earlier steps are done.
        let c = require_approved(root.path(), &Project::new(root.path()).job(&id("x"))).unwrap();
        orquesta_store::test_support::edit_progress_in(&d, |p| {
            for n in ["ideas", "map", "approve-map"] {
                p.dag.meet(&c, n);
            }
        });
        fs::write(
            d.join("04-research-business.jsonl"),
            "{\"type\":\"assistant\"}",
        )
        .unwrap();
        // Without `approved-map/map.yaml` it is not known how many areas the research covers: nothing is invented.
        let row = row(root.path(), &id("x")).unwrap();
        assert!(row.in_progress.is_none(), "{:?}", row.in_progress);
    }

    #[test]
    fn research_without_new_areas_shows_no_block() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("x")).dir();
        fs::create_dir_all(d.join("approved-map/.orquesta-map")).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "t".into(),
                String::new(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        orquesta_store::test_support::save_job(root.path(), &id("x"), &t);
        orquesta_store::test_support::write_to(
            &d,
            orquesta_core::paths::APPROVED_COMBINATION,
            "steps:
  - name: ideas
    harness: claude
    model: m
    session: new
    task: propose
    map_divergence: [actors, risks, dependencies]
  - name: map
    harness: claude
    model: m
    session: new
    task: merge
    writes: [.orquesta-map/]
    proposes_map: true
  - name: approve-map
    approves: map
  - name: research
    harness: claude
    model: m
    session: new
    task: investigate
    writes: [docs/]
    researches: map
",
        );
        // The cursor stays at `research`: the three earlier steps are done.
        let c = require_approved(root.path(), &Project::new(root.path()).job(&id("x"))).unwrap();
        orquesta_store::test_support::edit_progress_in(&d, |p| {
            for n in ["ideas", "map", "approve-map"] {
                p.dag.meet(&c, n);
            }
        });
        fs::write(
            d.join("approved-map/.orquesta-map/map.yaml"),
            "areas:
  - { name: business, decision: verified, why: already done }
  - { name: competition, decision: not_applicable, why: internal }
  - { name: users, decision: not_applicable, why: we know them }
  - { name: regulation, decision: not_applicable, why: no regulation }
  - { name: technology, decision: not_applicable, why: well known }
  - { name: deployment, decision: not_applicable, why: local }
",
        )
        .unwrap();
        fs::write(
            d.join("04-research-business.jsonl"),
            "{\"type\":\"assistant\"}",
        )
        .unwrap();
        // All verified or not_applicable: there are no researchers to show, even though the evidence is
        // checked again. The fan-out block is turned off.
        assert!(row(root.path(), &id("x")).unwrap().in_progress.is_none());
    }

    #[test]
    fn normal_step_does_not_invent_fan_out_progress() {
        let root = tempfile::tempdir().unwrap();
        let d = Project::new(root.path()).job(&id("y")).dir();
        fs::create_dir_all(&d).unwrap();
        let t = {
            let mut t = orquesta_domain::job::Job::new(
                Harness::Claude,
                "m".into(),
                "t".into(),
                String::new(),
                orquesta_domain::job::RunStage::Ready,
            );
            t.self_grown = 0;
            t.module = None;
            t.archived = false;
            t.baselines = None;
            t.kind = orquesta_domain::job::JobKind::Common;
            t.part_of = Vec::new();
            t.up_to_date_unix = 0;
            t
        };
        orquesta_store::test_support::save_job(root.path(), &id("y"), &t);
        orquesta_store::test_support::write_to(
            &d,
            orquesta_core::paths::APPROVED_COMBINATION,
            "steps:
  - name: author
    harness: claude
    model: m
    session: new
    task: write
",
        );
        fs::write(
            d.join("01-author.jsonl"),
            r#"{"type":"result","session_id":"s"}"#,
        )
        .unwrap();
        assert!(row(root.path(), &id("y")).unwrap().in_progress.is_none());
    }
}
