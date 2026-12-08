//! The questions and decisions of a job.

use super::ago;
use crate::cli::{Decide, Decisions};
use crate::error::{Error, Output, R};
use crate::say::queries::Decisions as Say;
use orquesta_core::Locale;
use orquesta_domain::decisions::Output as Answer;
use orquesta_engine::decisions as decisions_engine;
use orquesta_engine::job::{self};

use std::path::Path;

pub(crate) fn decide_output(
    a: &Decide,
    level: Option<orquesta_domain::decisions::Level>,
) -> R<Answer> {
    if level.is_some() && !a.block {
        return Err(Error::LevelWithoutBlock);
    }
    let chosen = [
        a.answer.is_some(),
        a.assumption.is_some(),
        a.delegate,
        a.research,
        a.out_of_scope,
        a.block,
    ]
    .into_iter()
    .filter(|x| *x)
    .count();
    if chosen != 1 {
        return Err(Error::DecideOutput);
    }
    Ok(match &a.answer {
        Some(t) => Answer::Answer(t.clone()),
        None => match &a.assumption {
            Some(t) => Answer::Assumption(t.clone()),
            None if a.delegate => Answer::Delegate,
            None if a.research => Answer::Research,
            None if a.out_of_scope => Answer::OutOfScope,
            None => Answer::Block { level },
        },
    })
}

pub fn list(root: &Path, a: Decisions, language: Locale) -> R<Output> {
    let ds = decisions_engine::current(root, &job::verify_id(&a.job)?)?;
    let marks = match decisions_engine::current_marks(root, &a.job) {
        Ok(m) => m,
        Err(e) => {
            let reason = e.message(language);
            eprintln!("{}", Say::MarksNotFound { reason: &reason }.text(language));
            Default::default()
        }
    };
    if ds.is_empty() {
        println!("{}", Say::None { job: &a.job }.text(language));
    }
    let now = orquesta_core::now_unix();
    for d in ds {
        println!(
            "{} · {} · {} · {}",
            d.id,
            crate::say::queries::mark_word(d.mark, language),
            ago(now.saturating_sub(d.unix), language),
            crate::say::queries::level_word(d.level, language)
        );
        println!("{}{}", Say::Question.text(language), d.question);
        if let Some((t, _)) = d.id.split_once('/') {
            println!("{}{t}", Say::From.text(language));
        }
        if let Some(decision) = &d.decision {
            println!("{}{decision}", Say::Decision.text(language));
        }
        for (file, line) in marks.get(&d.id).into_iter().flatten() {
            println!("{}{file}:{line}", Say::Mark.text(language));
        }
    }
    Ok(Output::ok())
}
