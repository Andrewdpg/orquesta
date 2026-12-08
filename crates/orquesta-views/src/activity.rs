//! What is happening now: the step at the cursor of the jobs that may still be running, with what
//! each agent touched. It is the other half of the home that already has `pending`.

use orquesta_core::{JobId, Text};
use orquesta_domain::job::Stage;
use orquesta_engine::job::{self, Row};

use orquesta_core::{Discard, Discardable};
use orquesta_engine::R;
use orquesta_env::harness::{progress, touches};
use std::path::Path;

/// A job that may still be running. There is no "running" state: while `run` works,
/// `job.yaml` stays in `ready` or `paused`, and what says what is happening are the logs at the cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    pub job: String,
    pub stage: Stage,
    pub cursor: usize,
    pub total_steps: Option<usize>,
    /// The step at the cursor.
    pub step: String,
    /// How long ago the most recent log of the step was touched; `None` if it has not written any yet.
    pub no_activity: Option<u64>,
    /// How many elements the fan-out declares; `None` if the step is not a fan-out. The agents that
    /// have not started yet are not in `agents`, so this is the denominator.
    pub total_agents: Option<usize>,
    /// One agent per element of the fan-out; just one if the step is not a fan-out.
    pub agents: Vec<Agent>,
    /// One line per growth request, in the order in which it was recorded.
    pub growths: Vec<Text>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub name: String,
    pub ready: bool,
    /// The `type` of the last event in the log.
    pub last: String,
    pub no_activity: u64,
    /// Files it wrote or edited, relative to the root when possible.
    pub files: Vec<String>,
    /// Shell commands, one line each.
    pub commands: Vec<String>,
}

fn growth_lines(root: &Path, id: &JobId) -> Vec<Text> {
    orquesta_engine::job::queries::history(root, id)
        .into_iter()
        .map(|h| {
            let steps = h.steps.join(", ");
            match h.outcome {
                orquesta_engine::job::queries::HistoryOutcome::Applied => Text::new(
                    format!("{} added {steps}: {}", h.asked, h.why),
                    format!("{} sumó {steps}: {}", h.asked, h.why),
                ),
                orquesta_engine::job::queries::HistoryOutcome::Pending => Text::new(
                    format!("{} asked for {steps} (awaiting approval)", h.asked),
                    format!("{} pidió {steps} (espera aprobación)", h.asked),
                ),
                orquesta_engine::job::queries::HistoryOutcome::Discarded => {
                    let reason = h.reason.unwrap_or_else(|| Text::same(""));
                    Text::new(
                        format!(
                            "{} asked for steps, discarded: {}",
                            h.asked,
                            reason.get(orquesta_core::Locale::En)
                        ),
                        format!(
                            "{} pidió pasos, descartado: {}",
                            h.asked,
                            reason.get(orquesta_core::Locale::Es)
                        ),
                    )
                }
            }
        })
        .collect()
}

/// What is happening, from most recent to oldest. It includes the fan-outs that stopped writing: that
/// they are still here with a high `no_activity` is precisely the warning that they hung.
pub fn activity(root: &Path) -> R<Vec<Activity>> {
    let rows = crate::rows::state(root);
    activity_of(root, &rows)
}

/// The same count with the rows that another caller already read: the server's home builds everything in one pass.
pub fn activity_of(root: &Path, rows: &[R<Row>]) -> R<Vec<Activity>> {
    let mut out = Vec::new();
    for row in rows {
        // A job that cannot be read is already reported in `state`; it does not hide the pending items or
        // the activity of the others.
        let Some(f) = row.as_ref().discard(Discard::View) else {
            continue;
        };
        // A gate or a wait has nothing running: what they left is in `pending`.
        if !matches!(f.job.stage(), Stage::Ready | Stage::Paused) {
            continue;
        }
        if let Some(mut a) = from_fan_out(root, f).or_else(|| from_step(root, f)) {
            a.growths = growth_lines(root, &f.id);
            out.push(a);
        }
    }
    out.sort_by_key(|a| a.no_activity.unwrap_or(u64::MAX));
    Ok(out)
}

fn from_fan_out(root: &Path, f: &Row) -> Option<Activity> {
    let e = f.in_progress.as_ref()?;
    // Without any log yet nothing is happening: the combination is ready but has not started.
    if e.elements.is_empty() && e.no_activity.is_none() {
        return None;
    }
    Some(Activity {
        job: f.id.to_string(),
        stage: f.job.stage(),
        cursor: f.cursor,
        total_steps: crate::rows::declared_steps(root, &f.id),
        step: e.step.clone(),
        no_activity: e.no_activity,
        total_agents: Some(e.total),
        agents: e
            .elements
            .iter()
            .map(|x| Agent {
                name: x.name.clone(),
                ready: x.ready,
                last: x.last.clone(),
                no_activity: x.seconds,
                files: x.files.clone(),
                commands: x.commands.clone(),
            })
            .collect(),
        growths: Vec::new(),
    })
}

fn from_step(root: &Path, f: &Row) -> Option<Activity> {
    let (log, element) = crate::rows::cursor_log(root, &f.id)?;
    // If the log names an element, it is a fan-out: `from_fan_out` builds it, not a simple step.
    if element.is_some() {
        return None;
    }
    let p = orquesta_core::paths::Project::new(root)
        .job(&f.id)
        .dir()
        .join(&log);
    let text = orquesta_core::file::read_text(&p).for_view()?;
    let harness = job::log_harness(&text);
    let t = touches(harness, &text, root);
    let pr = progress(harness, &text);
    let sin = crate::rows::seconds_since_last_write(&p);
    let step = log_step(&log);
    Some(Activity {
        job: f.id.to_string(),
        stage: f.job.stage(),
        cursor: f.cursor,
        total_steps: crate::rows::declared_steps(root, &f.id),
        step: step.clone(),
        no_activity: sin,
        total_agents: None,
        agents: vec![Agent {
            name: step,
            ready: false,
            last: pr.last,
            no_activity: sin.unwrap_or(0),
            files: t.files,
            commands: t.commands,
        }],
        growths: Vec::new(),
    })
}

/// `01-write-shape.jsonl` is the `write` step; the prefix is the run number, not the step.
fn log_step(log: &str) -> String {
    orquesta_domain::log_name::LogName::parse(log)
        .base
        .to_string()
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use orquesta_core::Locale;
    use orquesta_domain::harness::Harness;
    use std::fs;

    #[test]
    fn running_step_shows_what_it_touched() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let dir = orquesta_core::paths::Project::new(root).job(&id("x")).dir();
        fs::create_dir_all(&dir).unwrap();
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
        orquesta_store::test_support::save_job(root, &id("x"), &t);
        orquesta_store::test_support::write_to(
            &dir,
            "combination.approved.yaml",
            "steps:\n  - name: write\n    harness: claude\n    model: m\n    session: new\n    task: t\n",
        );
        let canon = root.canonicalize().unwrap();
        let file = canon.join("docs/x.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "x").unwrap();
        let log = serde_json::json!({
            "type": "assistant",
            "message": { "content": [
                { "type": "tool_use", "name": "Write", "input": { "file_path": file.to_str().unwrap() } },
                { "type": "tool_use", "name": "Bash", "input": { "command": "cargo test\nsecond line" } }
            ]}
        })
        .to_string();
        fs::write(dir.join("01-write.jsonl"), log).unwrap();

        let a = activity(root).unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].step.as_str(), a[0].total_steps), ("write", Some(1)));
        assert_eq!(a[0].agents[0].files, vec!["docs/x.md"]);
        assert_eq!(a[0].agents[0].commands, vec!["cargo test"]);
    }

    #[test]
    fn activity_shows_growths() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let dir = orquesta_core::paths::Project::new(root).job(&id("x")).dir();
        fs::create_dir_all(dir.join("growth")).unwrap();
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
        orquesta_store::test_support::save_job(root, &id("x"), &t);
        orquesta_store::test_support::write_to(
            &dir,
            "combination.approved.yaml",
            "steps:\n  - name: author\n    harness: claude\n    model: m\n    session: new\n    task: t\n",
        );
        fs::write(
            dir.join("01-author.jsonl"),
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"listo"}]}}"#,
        )
        .unwrap();
        let history: Vec<orquesta_domain::growth::History> = concat!(
                r#"{"asked":"author","why":"need to research","steps":["research"],"outcome":"applied","unix":1}"#,
                "\n",
                r#"{"asked":"author","why":"need to write","steps":["write-more"],"outcome":"pending","unix":2}"#,
                "\n",
                r#"{"asked":"author","why":"","steps":[],"outcome":"discarded","reason":{"en":"missed the shape","es":"faltó la forma"},"unix":3}"#,
                "\n",
            )
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
        orquesta_store::test_support::edit(
            &orquesta_core::paths::Project::new(root).job(&id("x")),
            |e| e.growth.history = history,
        );

        let a = activity(root).unwrap();
        assert_eq!(
            a[0].growths
                .iter()
                .map(|t| t.get(Locale::En))
                .collect::<Vec<_>>(),
            [
                "author added research: need to research",
                "author asked for write-more (awaiting approval)",
                "author asked for steps, discarded: missed the shape",
            ]
        );
    }
    #[test]
    fn spanish_activity_shows_growths() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let dir = orquesta_core::paths::Project::new(root).job(&id("x")).dir();
        fs::create_dir_all(dir.join("growth")).unwrap();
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
        orquesta_store::test_support::save_job(root, &id("x"), &t);
        orquesta_store::test_support::write_to(
            &dir,
            "combination.approved.yaml",
            "steps:\n  - name: author\n    harness: claude\n    model: m\n    session: new\n    task: t\n",
        );
        fs::write(
            dir.join("01-author.jsonl"),
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"listo"}]}}"#,
        )
        .unwrap();
        let history: Vec<orquesta_domain::growth::History> = concat!(
                r#"{"asked":"author","why":"need to research","steps":["research"],"outcome":"applied","unix":1}"#,
                "\n",
                r#"{"asked":"author","why":"need to write","steps":["write-more"],"outcome":"pending","unix":2}"#,
                "\n",
                r#"{"asked":"author","why":"","steps":[],"outcome":"discarded","reason":{"en":"missed the shape","es":"faltó la forma"},"unix":3}"#,
                "\n",
            )
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
        orquesta_store::test_support::edit(
            &orquesta_core::paths::Project::new(root).job(&id("x")),
            |e| e.growth.history = history,
        );

        let a = activity(root).unwrap();

        assert_eq!(
            a[0].growths
                .iter()
                .map(|t| t.get(Locale::Es))
                .collect::<Vec<_>>(),
            [
                "author sumó research: need to research",
                "author pidió write-more (espera aprobación)",
                "author pidió pasos, descartado: faltó la forma",
            ]
        );
    }

    #[test]
    fn step_not_written_yet_does_not_appear() {
        let d = tempfile::tempdir().unwrap();
        let dir = orquesta_core::paths::Project::new(d.path())
            .job(&id("x"))
            .dir();
        fs::create_dir_all(&dir).unwrap();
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
        orquesta_store::test_support::save_job(d.path(), &id("x"), &t);
        orquesta_store::test_support::write_to(
            &dir,
            "combination.approved.yaml",
            "steps:\n  - name: write\n    harness: claude\n    model: m\n    session: new\n    task: t\n",
        );
        assert!(activity(d.path()).unwrap().is_empty());
    }
}
