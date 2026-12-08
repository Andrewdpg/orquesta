//! The report of a run: cost, steps, baselines and rejections.

use super::{baselines_code, baselines_text};
use crate::say::{Cost, Label, Line, report_prefix};
use orquesta_core::Locale;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::Outcome;
use orquesta_domain::run::{Run, StepCost, StepRun};
use orquesta_engine::JobId;
use orquesta_engine::job;
use std::path::Path;

fn add_no_data_before(cost: &mut String, no_data_before: usize, locale: Locale) {
    if no_data_before > 0 {
        cost.push_str(
            &Cost::IncludesEarlier {
                runs: no_data_before,
            }
            .text(locale),
        );
    }
}

fn add_job_total(root: &Path, id: &JobId, cost: &mut String, locale: Locale) {
    if let Some(f) = orquesta_views::rows::row(root, id).discard(Discard::View) {
        cost.push_str(
            &Cost::JobTotal {
                usd: f.cost_usd,
                runs: f.runs,
            }
            .text(locale),
        );
        if f.no_cost_data > 0 {
            cost.push_str(
                &Cost::IncludesNoData {
                    runs: f.no_cost_data,
                }
                .text(locale),
            );
        }
    }
}

/// The cost of this run, the session and the job's running total, with the same count as `state`.
pub(super) fn cost_line(root: &Path, id: &JobId, locale: Locale) -> String {
    let StepCost {
        usd,
        session_usd,
        no_data_before,
    } = job::queries::step_cost(root, id);
    let mut cost = usd.map_or_else(
        || Cost::NoData.text(locale),
        |usd| Cost::ThisRun { usd }.text(locale),
    );
    if let Some(usd) = session_usd {
        cost += &Cost::Session { usd }.text(locale);
    }
    add_no_data_before(&mut cost, no_data_before, locale);
    add_job_total(root, id, &mut cost, locale);
    cost
}

/// The own cost of a step run in this command. The job total and what is left over from an earlier
/// run without data go on the last line, so they are not repeated for each step.
fn step_cost_line(root: &Path, id: &JobId, c: &Run, last: bool, locale: Locale) -> String {
    let mut cost = if c.no_cost_data() {
        Cost::NoData.text(locale)
    } else {
        Cost::ThisRun { usd: c.cost_usd }.text(locale)
    };
    if let Some(usd) = c.session_cost {
        cost += &Cost::Session { usd }.text(locale);
    }
    if last {
        let StepCost { no_data_before, .. } = job::queries::step_cost(root, id);
        add_no_data_before(&mut cost, no_data_before, locale);
        add_job_total(root, id, &mut cost, locale);
    }
    cost
}

/// The steps of a run, with retries of the same step added up on a single line.
fn report_steps(c: &Run) -> Vec<StepRun> {
    let mut out: Vec<StepRun> = Vec::new();
    for p in &c.steps {
        match out.last_mut() {
            Some(previous) if previous.name == p.name => {
                previous.run.cost_usd += p.run.cost_usd;
                previous.run.seconds += p.run.seconds;
                previous.run.rejections.extend(p.run.rejections.clone());
                previous.run.notes.extend(p.run.notes.clone());
                previous.run.closed |= p.run.closed;
                previous.run.accumulated_cost |= p.run.accumulated_cost;
                previous.run.session_cost = p.run.session_cost.or(previous.run.session_cost);
                if !p.run.final_text.is_empty() {
                    previous.run.final_text = p.run.final_text.clone();
                }
                previous.run.session = p.run.session.clone().or(previous.run.session.take());
            }
            _ => out.push(p.clone()),
        }
    }
    out
}

/// `id`: the cost comes from the job's logs, the same count that `state` makes.
pub(crate) fn report(root: &Path, id: &JobId, label: Label<'_>, c: &Run, locale: Locale) -> i32 {
    let code = step_code(c);
    let prefix = report_prefix(code, c.rejections.len(), locale);
    let steps = report_steps(c);
    let session = |s: &Option<String>| s.as_deref().unwrap_or("?").to_string();
    if steps.is_empty() {
        let say = Line::ReportLine {
            prefix,
            step: &label.text(locale),
            cost: &cost_line(root, id, locale),
            seconds: c.seconds,
            session: &session(&c.session),
        };
        println!("{}", say.text(locale));
    } else {
        let last = steps.len().saturating_sub(1);
        for (i, p) in steps.iter().enumerate() {
            let say = Line::ReportLine {
                prefix,
                step: &p.name,
                cost: &step_cost_line(root, id, &p.run, i == last, locale),
                seconds: p.run.seconds,
                session: &session(&p.run.session),
            };
            println!("{}", say.text(locale));
        }
    }
    for f in &job::queries::last_touches(root, id).files {
        println!("{}", Line::Wrote { file: f }.text(locale));
    }
    if !c.final_text.is_empty() {
        println!(
            "{}",
            Line::MessageLine {
                text: &c.final_text
            }
            .text(locale)
        );
    }
    if let Some(r) = &c.baselines {
        println!(
            "{}",
            Line::BasesLine {
                text: &baselines_text(r, locale)
            }
            .text(locale)
        );
    }
    if !c.rejections.is_empty() {
        eprintln!(
            "{}",
            Line::RejectedPermissions {
                count: c.rejections.len()
            }
            .text(locale)
        );
        for r in &c.rejections {
            eprintln!("  {r}");
        }
    }
    code
}

/// A rejected permission is not success: code 3 tells whoever launched the task to look. 1 is an
/// error and 2 is a usage error. Baselines take precedence: 7 if they could not run, 3 if they are
/// not met.
pub(super) fn step_code(c: &Run) -> i32 {
    if let Some(r) = &c.baselines
        && !matches!(r, Outcome::Pass)
    {
        return baselines_code(r);
    }
    if c.rejections.is_empty() { 0 } else { 3 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orquesta_engine::JobId;
    use std::fs;

    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    fn with_job(root: &Path, id: &JobId) {
        let d = orquesta_core::paths::Project::new(root).job(id).dir();
        orquesta_store::test_support::write_to(
            &d,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: run\nauthor_session: s\n",
        );
    }

    fn outcome(session: &str, usd: f64) -> String {
        format!(
            r#"{{"type":"result","session_id":"{session}","total_cost_usd":{usd},"duration_ms":1000,"result":"done","permission_denials":[]}}"#
        )
    }

    #[test]
    fn a_step_with_rejections_exits_with_three() {
        let d = tempfile::tempdir().unwrap();
        let mut c = Run::default();
        assert_eq!(
            report(d.path(), &id("x"), Label::Role("follow"), &c, Locale::En),
            0
        );
        c.rejections.push("Bash: rm x".into());
        assert_eq!(
            report(d.path(), &id("x"), Label::Role("follow"), &c, Locale::En),
            3
        );
    }

    #[test]
    fn report_with_baselines() {
        let d = tempfile::tempdir().unwrap();
        let mut c = Run {
            baselines: Some(Outcome::CouldNot {
                reason: orquesta_core::Text::same("java missing"),
                check: None,
            }),
            ..Run::default()
        };
        assert_eq!(
            report(d.path(), &id("x"), Label::Role("follow"), &c, Locale::En),
            7
        );
        c.baselines = Some(Outcome::NotMet {
            reason: orquesta_core::Text::same("red"),
            check: None,
        });
        assert_eq!(
            report(d.path(), &id("x"), Label::Role("follow"), &c, Locale::En),
            3
        );
    }

    #[test]
    fn a_red_baselines_is_not_reported_as_rejection() {
        assert_eq!(report_prefix(3, 0, Locale::En), "attention");
        assert_eq!(report_prefix(3, 1, Locale::En), "rejections");
        assert_eq!(report_prefix(0, 0, Locale::En), "ok");
    }

    #[test]
    fn spanish_a_red_baselines_is_not_reported_as_rejection() {
        assert_eq!(report_prefix(3, 0, Locale::Es), "atención");
        assert_eq!(report_prefix(3, 1, Locale::Es), "rechazos");
        assert_eq!(report_prefix(0, 0, Locale::Es), "ok");
    }

    #[test]
    fn job_total_matches_state() {
        let d = tempfile::tempdir().unwrap();
        with_job(d.path(), &id("t"));
        let dir = orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir();
        fs::write(dir.join("01-author.jsonl"), outcome("a", 1.0)).unwrap();
        fs::write(dir.join("02-reviewer.jsonl"), outcome("b", 2.0)).unwrap();
        fs::write(dir.join("03-correct.jsonl"), outcome("c", 0.5)).unwrap();
        let f = orquesta_views::rows::state(d.path())
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let line = cost_line(d.path(), &id("t"), Locale::En);
        assert!(line.contains(&format!("US${:.2} the job ({} runs)", f.cost_usd, f.runs)));
    }

    #[test]
    fn job_warns_if_any_run_has_no_cost() {
        let d = tempfile::tempdir().unwrap();
        with_job(d.path(), &id("t"));
        let dir = orquesta_core::paths::Project::new(d.path())
            .job(&id("t"))
            .dir();
        fs::write(dir.join("01-author.jsonl"), outcome("a", 1.0)).unwrap();
        fs::write(
            dir.join("02-follow.jsonl"),
            r#"{"type":"system","subtype":"init","session_id":"a"}"#,
        )
        .unwrap();
        let f = orquesta_views::rows::state(d.path())
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let line = cost_line(d.path(), &id("t"), Locale::En);
        assert!(line.contains(&format!("US${:.2} the job ({} runs)", f.cost_usd, f.runs)));
        assert!(line.contains("includes 1 run without cost data"));
    }
}
