use super::inherited::{decide_inherited, declare_inherited};
use crate::R;
use crate::job::persistence::Section;
use orquesta_core::JobId;
use orquesta_domain::decisions::{
    Change, Decision, Effect, Level, Mark, Output, Question, effect_of, id_number,
};
use std::path::Path;

/// The `Q-n` numbers a registration can hand out: the taken ones, the step's own reserved block and the
/// next free one beyond them.
struct IdAlloc {
    taken: Vec<u32>,
    own: Option<std::ops::Range<u32>>,
    next: u32,
}

impl IdAlloc {
    fn free(&mut self) -> String {
        // An id the agent did not bring comes from its own block first, so the report matches.
        let n = match self
            .own
            .clone()
            .and_then(|mut r| r.find(|n| !self.taken.contains(n)))
        {
            Some(n) => n,
            None => {
                while self.taken.contains(&self.next) {
                    self.next += 1;
                }
                self.next += 1;
                self.next - 1
            }
        };
        self.taken.push(n);
        format!("Q-{n}")
    }
}

pub(crate) fn register(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    step: &str,
    ps: Vec<Question>,
    reviewer: bool,
) -> R<Vec<String>> {
    let outcome = crate::job::persistence::with_section(owner, root, id, |s| {
        // Those that inherit do not open a question nor spend a Q-n: they only declare a level.
        let (inherited, ps): (Vec<Question>, Vec<Question>) =
            ps.into_iter().partition(|q| q.inherits.is_some());
        let mut d = s.load_decisions()?;
        let scope = s.job_if_exists()?.map(|j| j.scope).unwrap_or_default();
        let mut taken_ids: Vec<u32> = d.iter().filter_map(|x| id_number(&x.id)).collect();
        let explicit = reserve_explicit(id, step, &ps, &mut taken_ids)?;
        let reserved = s.with_state(|st| st.reserved_ids.clone());
        let mut alloc = IdAlloc {
            next: super::reservation::first_free(taken_ids.iter().copied(), &reserved),
            own: reserved
                .get(step)
                .map(|f| *f..*f + super::reservation::ID_BLOCK),
            taken: taken_ids,
        };
        let mut outcome = Vec::new();
        let mut new_decisions = Vec::new();
        let mut updated = false;
        for (q, number) in ps.into_iter().zip(explicit) {
            let level = match q.level {
                Level::Short if reviewer => Level::Partial,
                n => n,
            };
            let answers = q
                .answers
                .as_deref()
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .map(String::from);
            let nid = pick_id(&d, step, &q, number, || alloc.free());
            if let Some(old) = d.iter_mut().find(|x| id_number(&x.id) == id_number(&nid)) {
                outcome.push(nid.clone());
                // The same id with the same text is the same question, better described (a correction
                // changes `is_discovered` for `answers`): if it is still open, its data is updated. The
                // level is not, because the person adjusts it; nor is the step that made it. A resolved
                // one is not touched.
                if old.question == q.question {
                    updated |= update_open(old, q, answers);
                    continue;
                }
                return Err(crate::decisions::error::Error::QuestionIdTaken {
                    id: id.to_string(),
                    step: step.to_string(),
                    nid,
                }
                .into());
            }
            if let Some(existing) = merge_into_open(&mut d, step, &q, level) {
                outcome.push(existing);
                updated = true;
                continue;
            }
            outcome.push(nid.clone());
            let outside = scope.mentions_outside(&[&q.question, &q.depends]);
            let mut new = new_decision(q.clone(), nid, level, answers, step);
            if let Some(path) = outside {
                close_outside(&mut new, path);
            }
            new_decisions.push(new);
        }
        // Only here, with its own already validated: a registry that fails writes nothing.
        if !inherited.is_empty() {
            declare_inherited(s, root, id, step, &inherited)?;
        }
        if !new_decisions.is_empty() || updated {
            d.extend(new_decisions);
            s.save_decisions(&d)?;
        }
        Ok(outcome)
    })?;
    Ok(outcome)
}

pub fn decide(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    p: &str,
    output: Output,
) -> R<Effect> {
    decide_with_save(owner, root, id, p, output, |s, d| Ok(s.save_decisions(d)?))
}

fn decide_with_save<F>(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    p: &str,
    output: Output,
    save_decisions: F,
) -> R<Effect>
where
    F: FnOnce(&Section, &[Decision]) -> R<()>,
{
    if p.contains('/') {
        return decide_inherited(owner, root, id, p, output);
    }
    let number = id_number(p).ok_or_else(|| crate::decisions::error::Error::QuestionNotId {
        id: id.to_string(),
        value: p.to_string(),
    })?;
    let output = match output {
        Output::Answer(t) => Output::Answer(t.trim().to_string()),
        Output::Assumption(t) => Output::Assumption(t.trim().to_string()),
        other => other,
    };
    require_text(id, &format!("Q-{number}"), &output)?;
    // The decision does not take the job's lock: it can be answered while the DAG runs. The reopening
    // of `job.yaml` and the decision's record go in the same data section, which is what separates
    // whoever decides from another decision and from any write of the state.
    let effect = crate::job::persistence::with_section(owner, root, id, |s| {
        let mut d = s.load_decisions()?;
        let i = d
            .iter()
            .position(|x| id_number(&x.id) == Some(number))
            .ok_or_else(|| crate::decisions::error::Error::QuestionNotFound {
                id: id.to_string(),
                number,
                path: crate::store::path(&orquesta_core::paths::Project::new(root).job(id)),
            })?;
        let old = d[i].clone();
        let effect = effect_of(&old, &output);
        let (mark, decision, why) = exit_status(&output, &old);
        let level = match output {
            Output::Block { level: Some(n) } => n,
            _ => old.level,
        };
        let changed = mark != old.mark || decision != old.decision || level != old.level;
        if changed {
            let unix = orquesta_core::now_unix();
            let by = orquesta_env::origin::user();
            let state_change = mark != old.mark || decision != old.decision;
            let change = Change {
                mark,
                decision: decision.clone(),
                by: by.clone(),
                unix,
                level: (level != old.level).then_some(level),
            };
            let x = &mut d[i];
            if state_change || level != old.level {
                note_history(x, &old, change);
            }
            x.level = level;
            x.mark = mark;
            x.decision = decision;
            x.why = why;
            x.by = by;
            x.unix = unix;
            if effect == Effect::Fix {
                x.fix_pending_unix = Some(unix);
            }
            x.continue_pending_unix = (effect == Effect::Continue).then_some(unix);
            save_decisions(s, &d)?;
            // Only after the decision was saved: if saving fails, the job does not reopen without the
            // record that justifies it.
            reopen_if_job(s, root, id)?;
        }
        Ok(effect)
    })?;
    Ok(effect)
}

/// Validates the `Q-n` that the agent brings and reserves their numbers so that the next free one does
/// not overwrite them. Returns each question's own number (`None` if it brings no id), in order.
fn reserve_explicit(
    id: &str,
    step: &str,
    ps: &[Question],
    taken_ids: &mut Vec<u32>,
) -> R<Vec<Option<u32>>> {
    let mut explicit = Vec::new();
    for q in ps {
        let Some(s) = &q.id else {
            explicit.push(None);
            continue;
        };
        let n = id_number(s).ok_or_else(|| crate::decisions::error::Error::QuestionIdInvalid {
            id: id.to_string(),
            step: step.to_string(),
            value: s.clone(),
        })?;
        if explicit.contains(&Some(n)) {
            return Err(crate::decisions::error::Error::QuestionIdRepeated {
                id: id.to_string(),
                step: step.to_string(),
                value: s.clone(),
            }
            .into());
        }
        explicit.push(Some(n));
    }
    for n in explicit.iter().flatten() {
        if !taken_ids.contains(n) {
            taken_ids.push(*n);
        }
    }
    Ok(explicit)
}

/// The same id with the same text is the same question, better described (a correction changes
/// `is_discovered` for `answers`): if it is still open, its data is updated. The level is not, because
/// the person adjusts it; nor is the step that made it. A resolved one is not touched. Returns whether
/// anything changed.
fn update_open(old: &mut Decision, q: Question, answers: Option<String>) -> bool {
    let is_discovered = q.is_discovered.filter(|s| !s.trim().is_empty());
    let changed = old.depends != q.depends
        || old.options != q.options
        || old.is_discovered != is_discovered
        || old.answers != answers;
    if old.mark != Mark::Open || !changed {
        return false;
    }
    old.depends = q.depends;
    old.options = q.options;
    old.is_discovered = is_discovered;
    old.answers = answers;
    true
}

/// A question's new decision: open, without answer or history.
fn new_decision(
    q: Question,
    nid: String,
    level: Level,
    answers: Option<String>,
    step: &str,
) -> Decision {
    Decision {
        id: nid,
        question: q.question,
        level,
        options: q.options,
        depends: q.depends,
        is_discovered: q.is_discovered.filter(|s| !s.trim().is_empty()),
        answers,
        step: step.into(),
        mark: Mark::Open,
        decision: None,
        why: None,
        by: None,
        unix: orquesta_core::now_unix(),
        fix_pending_unix: None,
        continue_pending_unix: None,
        history: Vec::new(),
    }
}

/// The id a question gets: the one the agent brings, unless it clashes with another step's different
/// question (it usually copies the `Q-1` from the example), then the next free one.
fn pick_id(
    d: &[Decision],
    step: &str,
    q: &Question,
    number: Option<u32>,
    mut free: impl FnMut() -> String,
) -> String {
    match number {
        Some(n)
            if d.iter().any(|x| {
                id_number(&x.id) == Some(n) && x.step != step && x.question != q.question
            }) =>
        {
            free()
        }
        Some(n) => format!("Q-{n}"),
        None => free(),
    }
}

/// Questions are the same when their words are, ignoring case, punctuation and spacing, or when they
/// are long enough (5+ distinct words) and share at least 80% of them (Jaccard).
// ponytail: word overlap, no semantics; a reworded question with other vocabulary is asked twice.
fn same_question(a: &str, b: &str) -> bool {
    use std::collections::BTreeSet;
    let words = |t: &str| {
        t.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect::<BTreeSet<_>>()
    };
    let (a, b) = (words(a), words(b));
    if a.is_empty() || a == b {
        return a == b;
    }
    let shared = a.intersection(&b).count();
    let all = a.union(&b).count();
    a.len() >= 5 && b.len() >= 5 && shared * 5 >= all * 4
}

/// Another step's open question that `q` repeats: it stays one question, noting who else asked it
/// and taking the blocking level if the asker is blocked. Returns its id.
fn merge_into_open(d: &mut [Decision], step: &str, q: &Question, level: Level) -> Option<String> {
    let open = d.iter_mut().find(|x| {
        x.mark == Mark::Open && x.step != step && same_question(&x.question, &q.question)
    })?;
    note_asked_again(open, step, &q.depends);
    if level == Level::Short {
        open.level = Level::Short;
    }
    Some(open.id.clone())
}

/// Another step asked an open question again: the existing one says so, once.
fn note_asked_again(open: &mut Decision, step: &str, depends: &str) -> bool {
    let note = format!("also asked by step {step}");
    if open.depends.contains(&note) {
        return false;
    }
    let depends = depends.trim();
    let extra = if depends.is_empty() || open.depends.contains(depends) {
        note
    } else {
        format!("{note}: {depends}")
    };
    open.depends = format!("{}; {extra}", open.depends);
    true
}

/// A question about something the job's scope leaves out is born closed, with the reason: nobody
/// researches it or waits for it, and the person can reopen it.
fn close_outside(d: &mut Decision, path: &str) {
    d.mark = Mark::OutOfScope;
    d.by = Some("scope".into());
    d.why = Some(format!("outside the job's scope: `{path}`"));
}

/// What the exit leaves as mark, decision and why. Answering or assuming keeps the `why` that the
/// question already had; the other exits delete it.
fn exit_status(output: &Output, old: &Decision) -> (Mark, Option<String>, Option<String>) {
    match output {
        Output::Answer(t) => (Mark::Answered, Some(t.clone()), old.why.clone()),
        Output::Assumption(t) => (Mark::Assumption, Some(t.clone()), old.why.clone()),
        Output::Delegate => (Mark::Delegated, None, None),
        Output::Research => (Mark::Researched, None, None),
        Output::Block { .. } => (Mark::Open, None, None),
        Output::OutOfScope => (Mark::OutOfScope, None, None),
    }
}

/// Before the first change, the history stores what the decision said; afterwards it only adds the change.
fn note_history(x: &mut Decision, old: &Decision, change: Change) {
    if x.history.is_empty() && (old.mark != Mark::Open || old.decision.is_some()) {
        x.history.push(Change {
            mark: old.mark,
            decision: old.decision.clone(),
            by: old.by.clone(),
            unix: old.unix,
            level: None,
        });
    }
    x.history.push(change);
}

/// Reopens the job if it already has `job.yaml`; one that does not exist yet is not touched.
fn reopen_if_job(s: &crate::job::persistence::Section, root: &Path, id: &JobId) -> R<()> {
    if crate::job::persistence::exists(s.job()) {
        crate::job::reopen_under_decisions_in(s, root, id, "decision about a question")?;
    }
    Ok(())
}

/// The correction by `Q-n` finished: applying it is no longer pending.
pub(crate) fn mark_fixed(owner: &orquesta_core::Owner, root: &Path, id: &JobId, p: &str) -> R<()> {
    let number = id_number(p).ok_or_else(|| crate::decisions::error::Error::QuestionNotId {
        id: id.to_string(),
        value: p.to_string(),
    })?;
    crate::job::persistence::with_section(owner, root, id, |s| {
        let mut d = s.load_decisions()?;
        let Some(x) = d.iter_mut().find(|x| id_number(&x.id) == Some(number)) else {
            return Ok(());
        };
        if x.fix_pending_unix.take().is_some() {
            s.save_decisions(&d)?;
        }
        Ok(())
    })?;
    Ok(())
}

/// The author already continued with the resolved decisions: notifying them is no longer pending.
pub(crate) fn mark_followed(owner: &orquesta_core::Owner, root: &Path, id: &JobId) -> R<()> {
    crate::job::persistence::with_section(owner, root, id, |s| {
        let mut d = s.load_decisions()?;
        let mut change = false;
        for x in d.iter_mut() {
            change |= x.continue_pending_unix.take().is_some();
        }
        if change {
            s.save_decisions(&d)?;
        }
        Ok(())
    })?;
    Ok(())
}

/// An answer or an assumption carries text. It is the `decide` request's rule: the case requires it when
/// validating (so the UI receives it in the request) and `decide` when recording, with the same error.
pub(crate) fn require_text(id: &str, question: &str, output: &Output) -> R<()> {
    let text = match output {
        Output::Answer(t) | Output::Assumption(t) => Some(t.trim()),
        _ => None,
    };
    if text.is_some_and(str::is_empty) {
        return Err(crate::decisions::error::Error::EmptyDecision {
            id: id.to_string(),
            question: question.to_string(),
        }
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    fn id(s: &str) -> JobId {
        JobId::new(s).unwrap()
    }

    use super::*;
    use crate::job::{self};
    use orquesta_domain::job::Stage;

    use orquesta_core::paths::Project;
    use orquesta_domain::decisions::{Level, Question};
    use std::fs;

    fn open_decision(root: &Path) {
        let d = Project::new(root).job(&id("t")).dir();
        fs::create_dir_all(&d).unwrap();
        crate::store::test_support::write_to(
            &d,
            "job.yaml",
            "harness: claude\nmodel: m\ntask: t\nstage: approved\nauthor_session: s\napproval:\n  by: ann\n  unix: 1\n",
        );
        register(
            &orquesta_core::Owner::for_test(),
            root,
            &id("t"),
            "author",
            vec![Question {
                id: Some("Q-1".into()),
                question: "Are snapshots saved?".into(),
                level: Level::Short,
                options: vec![],
                depends: "the model".into(),
                inherits: None,
                is_discovered: None,
                answers: None,
            }],
            false,
        )
        .unwrap();
    }

    #[test]
    fn if_saving_decisions_fails_job_is_not_reopened() {
        let root = tempfile::tempdir().unwrap();
        open_decision(root.path());
        let error = decide_with_save(
            &orquesta_core::Owner::for_test(),
            root.path(),
            &id("t"),
            "Q-1",
            Output::Answer("x".into()),
            |_, _| {
                Err(crate::decisions::error::Error::DecisionsIo {
                    id: "t".to_string(),
                    source: Box::new(crate::Error::from(orquesta_core::Error::Io {
                        path: "decisions.yaml".into(),
                        source: std::io::Error::other("could not save decisions.yaml"),
                    })),
                }
                .into())
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("could not save"), "{error}");
        let t = job::load(root.path(), &id("t")).unwrap();
        assert_eq!(t.stage(), Stage::Approved);
        assert!(t.approval().is_some());
        assert!(t.previous_approvals().is_empty());
    }
}
