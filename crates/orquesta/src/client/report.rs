//! What the CLI prints when an action ends, with what the operation left in the owner: the same text
//! and the same exit code, whether the owner runs in the background or in this process (12b-6).

use crate::commands::report::report;
use crate::commands::{baselines_code, baselines_text, how_to_edit_plan};
use crate::error::{Error, Output, R, code_of, exit};
use crate::say::Label;
use crate::say::{After, Done, Left, Line};
use orquesta_core::Locale;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::baselines::Outcome;
use orquesta_domain::decisions::Effect;
use orquesta_domain::job::Stage;
use orquesta_domain::run::Run;
use orquesta_engine::JobId;
use orquesta_engine::job;
use orquesta_views::pending;
use serde_json::{Value, json};
use std::path::Path;

/// How each command reports the end of its action.
pub enum Report {
    /// One line when it ends well (`module`, `link`, `reject`, `close`).
    Line(String),
    /// The steps run, with their cost (`fix`, `follow_up`, `al-dia`, `research`).
    Steps {
        job: String,
        label: Label<'static>,
        /// The CLI contract reports its errors as usage errors (code 1), whatever the halt.
        usage_error: bool,
    },
    NewJob {
        job: String,
        /// The plan came from an intent: the server says which one wrote it, and any degrading.
        intent: bool,
    },
    Review {
        job: String,
    },
    AddStep {
        job: String,
    },
    Approve {
        job: String,
    },
    RunJob {
        job: String,
        json: bool,
    },
    CheckBaselines {
        job: String,
    },
    Pause {
        job: String,
    },
    Decide {
        job: String,
        question: String,
    },
    PreparePropose,
    PrepareTest,
}

/// The end of an operation, read from `GET /api/operations/{id}`.
struct Finish {
    done: bool,
    message: String,
    halt: Option<String>,
    kind: Option<orquesta_core::Kind>,
    job: Option<String>,
    run: Option<Run>,
    baselines: Option<Outcome>,
    effect: Option<Effect>,
    path: Option<String>,
}

/// An absent field is `None`; one that is present but not the shape the server promises is an error,
/// so a malformed answer never ends as a success.
fn field<T: serde::de::DeserializeOwned>(o: &Value, name: &str) -> R<Option<T>> {
    Ok(serde_json::from_value(o[name].clone())?)
}

impl Finish {
    fn from_value(o: &Value) -> R<Self> {
        Ok(Self {
            done: o["state"] == "done",
            message: o["message"].as_str().unwrap_or_default().to_string(),
            halt: field(o, "halt")?,
            kind: o["kind"].as_str().and_then(orquesta_core::Kind::from_name),
            job: field(o, "job")?,
            run: field(o, "run")?,
            baselines: field(o, "baselines")?,
            effect: field(o, "effect")?,
            path: field(o, "path")?,
        })
    }

    /// The error it ended with: a halt exits with the code of its halt (3 to 8); a failure, with that
    /// of its class (or the usage one, if the command reports its errors that way). Without a halt,
    /// the operation was paused or stopped on request: 6.
    fn error(&self, usage_error: bool) -> Error {
        let code = if usage_error {
            orquesta_core::Kind::Invalid.exit_code()
        } else {
            match &self.halt {
                Some(f) => match code_of(f) {
                    1 => self
                        .kind
                        .unwrap_or(orquesta_core::Kind::Internal)
                        .exit_code(),
                    c => c,
                },
                None => exit::PAUSED,
            }
        };
        Error::Operation {
            message: self.message.clone(),
            code,
        }
    }
}

fn id(job: &str) -> R<JobId> {
    Ok(job::verify_id(job)?)
}

pub fn finish(root: &Path, o: &Value, report_mode: &Report, language: Locale) -> R<Output> {
    let end = Finish::from_value(o)?;
    match report_mode {
        Report::RunJob { job, json } => return run(root, &end, job, *json, language),
        Report::Steps { usage_error, .. } if !end.done => return Err(end.error(*usage_error)),
        Report::AddStep { .. } | Report::PreparePropose if !end.done => {
            return Err(end.error(true));
        }
        _ if !end.done => return Err(end.error(false)),
        _ => {}
    }
    let code = match report_mode {
        Report::Line(l) => {
            println!("{l}");
            0
        }
        Report::Steps { job, label, .. } => steps(root, &end, job, *label, language)?,
        Report::NewJob { job, intent } => match &end.run {
            Some(c) => report(root, &id(job)?, Label::Role("author"), c, language),
            None => {
                if *intent {
                    println!("{}", end.message);
                }
                let edit = how_to_edit_plan(job);
                println!("{}", Left::LeftProposal { job, edit: &edit }.text(language));
                0
            }
        },
        Report::Review { job } => {
            let code = steps(root, &end, job, Label::Role("review"), language)?;
            let path = end.path.as_deref().unwrap_or("?");
            println!("{}", Left::ReviewAt { path }.text(language));
            code
        }
        Report::AddStep { job } => {
            let edit = how_to_edit_plan(job);
            println!("{}", Left::AddedSteps { job, edit: &edit }.text(language));
            0
        }
        Report::Approve { job } => approve(root, job, language)?,
        Report::CheckBaselines { job } => check(&end, job, language),
        Report::Pause { job } => pause(&end, job, language),
        Report::Decide { job, question } => {
            decide(
                root,
                job,
                question,
                end.effect.unwrap_or(Effect::Nothing),
                language,
            );
            0
        }
        Report::PreparePropose => prepare_propose(root, &end, language)?,
        Report::PrepareTest => match &end.baselines {
            Some(r) => {
                let text = baselines_text(r, language);
                println!(
                    "{}",
                    Left::PreparationBaselines { text: &text }.text(language)
                );
                baselines_code(r)
            }
            None => 0,
        },
        Report::RunJob { .. } => 0,
    };
    Ok(Output::with_code(code))
}

fn check(end: &Finish, job: &str, language: Locale) -> i32 {
    let Some(r) = &end.baselines else {
        return 0;
    };
    match r {
        Outcome::Pass => println!("{}", After::BasesPass { job }.text(language)),
        _ => {
            let text = baselines_text(r, language);
            eprintln!("{}", After::BasesNot { job, text: &text }.text(language));
        }
    }
    baselines_code(r)
}

fn pause(end: &Finish, job: &str, language: Locale) -> i32 {
    println!("{}", Left::PauseRequested { job }.text(language));
    let path = end.path.as_deref().unwrap_or("?");
    println!("{}", Left::ResumeWith { job, path }.text(language));
    0
}

fn prepare_propose(root: &Path, end: &Finish, language: Locale) -> R<i32> {
    let job = end.job.clone().unwrap_or_default();
    let code = match &end.run {
        Some(c) => report(root, &id(&job)?, Label::PreparationProposal, c, language),
        None => 0,
    };
    println!(
        "{}",
        Left::PreparationProposalLeft { job: &job }.text(language)
    );
    Ok(code)
}

fn steps(root: &Path, end: &Finish, job: &str, label: Label<'_>, language: Locale) -> R<i32> {
    Ok(match &end.run {
        Some(c) => report(root, &id(job)?, label, c, language),
        None => 0,
    })
}

/// Approving a combination does not always end the job: it also re-approves the combination or the
/// output of a step. The message says which of the two went through.
fn approve(root: &Path, job: &str, language: Locale) -> R<i32> {
    let stage = job::queries::load(root, &id(job)?)
        .discard(Discard::View)
        .map(|t| t.stage());
    if stage == Some(Stage::Ready) {
        println!("{}", Done::ReadyToRun { job }.text(language));
        println!("{}", After::NextRun { job }.text(language));
    } else {
        println!("{}", Done::Approved { job }.text(language));
    }
    Ok(0)
}

/// An outcome as JSON in one language: a script reads a string, not both translations.
fn localized(outcome: &Outcome, language: Locale) -> Value {
    let mut v = serde_json::to_value(outcome)
        .discard(Discard::View)
        .unwrap_or_default();
    if let Some(reason) = v.get_mut("reason") {
        *reason = json!(match outcome {
            Outcome::NotMet { reason, .. } | Outcome::CouldNot { reason, .. } =>
                reason.get(language),
            Outcome::Pass => "",
        });
    }
    v
}

/// The end of `run` and `resume`. An invalid cost cap is reported before running, also with
/// `--json`: it does not print the JSON.
fn run(root: &Path, end: &Finish, job: &str, json: bool, language: Locale) -> R<Output> {
    if !end.done && end.halt.as_deref() == Some("cost_cap") {
        return Err(end.error(false));
    }
    if json {
        let code = match (&end.halt, end.done) {
            (_, true) => 0,
            (Some(f), false) => code_of(f),
            (None, false) => exit::PAUSED,
        };
        let f = id(job)
            .discard(Discard::View)
            .and_then(|i| orquesta_views::rows::row(root, &i).discard(Discard::View));
        let run = end.run.clone().unwrap_or_default();
        println!(
            "{}",
            json!({
                "job": job,
                "stage": f.as_ref().map(|f| f.job.stage().name().to_string()),
                "step": f.as_ref().and_then(|f| f.last_run.clone()),
                "reason": if end.done { None } else { end.halt.clone() },
                "evidence": (!end.done).then(|| end.message.clone()),
                "notes": run.notes.iter().map(|n| n.get(language)).collect::<Vec<_>>(),
                "baselines": run.baselines.as_ref().map(|b| localized(b, language)),
                "cost_usd": f.as_ref().map(|f| f.cost_usd),
                "seconds": f.as_ref().map(|f| f.seconds),
            })
        );
        return Ok(Output::with_code(code));
    }
    if !end.done {
        return Err(end.error(false));
    }
    println!("{}", Left::RanAll { job }.text(language));
    if let Some(c) = &end.run {
        if let Some(b) = &c.baselines {
            println!(
                "{}",
                Line::BasesLine {
                    text: &baselines_text(b, language)
                }
                .text(language)
            );
        }
        for n in &c.notes {
            println!(
                "{}",
                Line::Note {
                    text: n.get(language)
                }
                .text(language)
            );
        }
    }
    Ok(Output::ok())
}

/// The decision's effect and the command that follows.
fn decide(root: &Path, job: &str, question: &str, effect: Effect, language: Locale) {
    let id = job::verify_id(job).discard(Discard::View);
    let stage = id.as_ref().and_then(|i| {
        job::queries::load(root, i)
            .discard(Discard::View)
            .map(|t| t.stage())
    });
    let plan = id.as_ref().is_some_and(|i| job::queries::has_plan(root, i));
    let next = match effect {
        Effect::Research => After::NextResearch { job, question }.text(language),
        _ if plan && stage.is_some_and(|e| orquesta_domain::verb::Verb::Run.allowed_in(e)) => {
            After::NextRun { job }.text(language)
        }
        // If news arrived, catching up covers them all together, this one too. With a review that
        // has not been applied yet, the pending item is still fix.
        Effect::Continue | Effect::Fix if has_catch_up(root, job) => {
            After::NextCatchUp { job }.text(language)
        }
        Effect::Fix => After::NextFix { job, question }.text(language),
        _ => pending_command(root, job, language)
            .unwrap_or_else(|| After::NextPending { job }.text(language)),
    };
    println!("{}", After::EffectIs { effect }.text(language));
    if effect == Effect::Nothing {
        println!("{}", After::NoEffectWhy.text(language));
    }
    println!("{next}");
}

/// Whether the job has the catch-up pending item: after deciding, that step covers all the news
/// together.
fn has_catch_up(root: &Path, id: &str) -> bool {
    pending::pending(root)
        .discard(Discard::View)
        .is_some_and(|ps| {
            ps.iter()
                .any(|p| p.job == id && p.action == orquesta_domain::verb::Verb::CatchUp)
        })
}

/// The command of the pending item the job has now. It serves after deciding: the decision can
/// leave continue, fix or approve as the next step, depending on the plan.
fn pending_command(root: &Path, id: &str, language: Locale) -> Option<String> {
    pending::pending(root)
        .discard(Discard::View)?
        .into_iter()
        .find(|p| p.job == id)
        .map(|p| orquesta_presentation::cli_text::command(&p.action, id, language))
}

/// What the answer to a new journey says: the jobs it made, which ones started as another intent,
/// and where. Other answers carry none of it and print nothing.
pub(super) fn journey_made(body: &str, language: Locale) {
    if let Some(v) = serde_json::from_str::<serde_json::Value>(body).discard(Discard::View)
        && let Some(jobs) = v["jobs"].as_array()
    {
        for j in jobs.iter().filter_map(serde_json::Value::as_str) {
            println!("  {j}");
        }
        for d in v["degraded"].as_array().into_iter().flatten() {
            let (job, asked, used) = (
                d["job"].as_str().unwrap_or("?"),
                d["asked"].as_str().unwrap_or("?"),
                d["used"].as_str().unwrap_or("?"),
            );
            println!(
                "{}",
                Line::JourneyDegraded { job, asked, used }.text(language)
            );
        }
        if let Some(root) = v["root"].as_str() {
            println!("{}", Line::JourneyIn { root }.text(language));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_answer_is_an_error_and_not_a_success() {
        let ok = serde_json::json!({"state": "done"});
        assert!(Finish::from_value(&ok).is_ok());
        let bad = serde_json::json!({"state": "done", "run": 7});
        assert!(Finish::from_value(&bad).is_err());
    }

    #[test]
    fn json_outcome_carries_one_language() {
        let o = Outcome::NotMet {
            reason: orquesta_core::Text::new("tests fail", "fallan los tests"),
            check: None,
        };
        assert_eq!(localized(&o, Locale::En)["reason"], "tests fail");
        assert_eq!(localized(&Outcome::Pass, Locale::En)["state"], "pass");
    }

    #[test]
    fn spanish_json_outcome_carries_one_language() {
        let o = Outcome::NotMet {
            reason: orquesta_core::Text::new("tests fail", "fallan los tests"),
            check: None,
        };
        assert_eq!(localized(&o, Locale::Es)["reason"], "fallan los tests");
    }
}
