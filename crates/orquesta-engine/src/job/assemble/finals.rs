//! The instructions at the end of the prompt (author or reviewer, decisions, message, note and growth)
//! and what the step carries in `AgentStep` besides the prompt.

use super::super::instructions::{
    delegated_instructions, mark_instructions, question_instructions, reviewer_instructions,
};
use super::super::prompts::{
    author_instructions, doubts_as_findings, foreign_for_reviewer, foreign_instructions,
    growth_instructions, guidelines, message_instructions, needs_instructions, note_instructions,
    origin_for_reviewer, origin_instructions, reading_material,
};
use super::{CtxPrompt, author_summary};
use crate::R;
use crate::baselines;
use orquesta_core::Discardable;
use orquesta_core::paths::Project;
use orquesta_domain::combination::{DeclaredShape, Session, Step, StepKind};
use std::path::PathBuf;

/// What the step carries in `AgentStep` besides the prompt.
pub(super) struct Finals {
    pub(super) receives_decisions: bool,
    pub(super) guard_step: String,
    pub(super) guard: bool,
    /// The step writes outside its report, so it leaves a suggested commit message.
    pub(super) commits: bool,
    pub(super) can_grow: bool,
    pub(super) note: Option<String>,
    pub(super) reads: Vec<PathBuf>,
}

/// The step whose commit message and changes this one shares: the fix is the same commit as the author;
/// a follow-up, on the other hand, is new work and carries its own name.
fn guard_step_of(ctx: &CtxPrompt<'_>, p: &Step) -> String {
    if p.shape == DeclaredShape::Answer {
        ctx.c.steps()[..ctx.i]
            .iter()
            .find(|q| q.is_author() && q.shape != DeclaredShape::Review)
            .map_or_else(|| p.name.clone(), |q| q.name.clone())
    } else {
        p.name.clone()
    }
}

/// The common instructions at the end of the prompt: author or reviewer, decisions, message, note and
/// growth.
pub(super) fn final_instructions(ctx: &CtxPrompt<'_>, p: &Step, prompt: &mut String) -> R<Finals> {
    let is_author = p.is_authoring();
    let reviewer = p.shape == DeclaredShape::Review;
    let report_only = super::is_report_only(p);
    let startup = !ctx.c.steps()[..ctx.i].iter().any(|p| p.is_authoring());
    let guard_step = guard_step_of(ctx, p);
    // What this job's origins wrote, only for whoever writes or reviews. It is mounted read-only even
    // when it is from the same project: it goes on top of the writable mount, so the dependent cannot
    // touch it even if it falls within what it writes.
    let from_origins = if is_author || reviewer {
        crate::links::from_origins(ctx.root, ctx.id)
    } else {
        Vec::new()
    };
    // The step's own reads and the project's context (a list the person keeps outside the repo).
    let step_reads = crate::project_context::with_step(ctx.root, &p.reads)?;
    let mut reads: Vec<PathBuf> = step_reads.iter().map(PathBuf::from).collect();
    reads.extend(from_origins.iter().flat_map(|d| &d.files).cloned());
    let mut receives_decisions = false;
    if is_author || reviewer {
        let ds = ctx.decisions.as_deref().ok_or_else(|| {
            crate::job::assemble::error::Error::NoCurrentDecisions {
                step: p.name.clone(),
            }
        })?;
        let dir = Project::new(ctx.root)
            .relative(&Project::new(ctx.root).job(ctx.id).questions(&p.name))
            .display()
            .to_string();
        if reviewer {
            note_review_instructions(ctx, p, &from_origins, &dir, ds, prompt)?;
        } else {
            receives_decisions =
                note_author_instructions(ctx, p, &from_origins, startup, &dir, ds, prompt)?;
        }
    }
    let guard = !reviewer && p.divergence_mode().is_none();
    let can_grow = guard
        && !report_only
        && !matches!(
            p.kind,
            StepKind::ProposesMap { .. } | StepKind::Researches { .. }
        );
    let project = Project::new(ctx.root);
    let job = project.job(ctx.id);
    let show = |p: std::path::PathBuf| project.relative(&p).display().to_string();
    let note = (is_author && guard).then(|| show(job.note(&p.name)));
    let commits = guard && !report_only;
    if commits {
        prompt.push_str(&message_instructions(&show(job.commit_of(&guard_step))));
    }
    if guard {
        if let Some(path) = &note {
            prompt.push_str(&note_instructions(path));
            prompt.push_str(&needs_instructions(&show(job.needs_of(&p.name))));
        }
        if can_grow {
            let author_again = is_author
                && startup
                && crate::store::read(&Project::new(ctx.root).job(ctx.id))
                    .discard(orquesta_core::Discard::SafeSide)
                    .is_some_and(|e| e.new_direct);
            let can_keep_going =
                (is_author && startup) || p.agent().is_some_and(|a| a.session == Session::Author);
            prompt.push_str(&growth_instructions(
                &show(job.growth(&p.name)),
                author_again,
                can_keep_going,
            ));
        }
    }
    prompt.push_str(&guidelines(ctx.root)?);
    Ok(Finals {
        receives_decisions,
        guard_step,
        guard,
        commits,
        can_grow,
        note,
        reads,
    })
}

/// The automatic reviewer does not have the task in its own text: it is given the task and what the
/// author said, the baselines, the focus, the reading material and the decisions instructions.
fn note_review_instructions(
    ctx: &CtxPrompt<'_>,
    p: &Step,
    from_origins: &[crate::links::FromOrigin],
    dir: &str,
    ds: &[orquesta_domain::decisions::Decision],
    prompt: &mut String,
) -> R<()> {
    // The automatic reviewer does not have the task in its own text: orquesta gives it, as the simple
    // path did, along with what the author said it did.
    if let Some(q) = ctx.c.steps()[..ctx.i]
        .iter()
        .find(|q| q.is_author() && q.shape != DeclaredShape::Review)
    {
        if let Some(task) = q.agent().map(|a| a.task.as_str()) {
            prompt.push_str(&format!("\n\nWhat the author was asked:\n---\n{task}\n---"));
        }
        if let Some(summary) = author_summary(ctx.root, ctx.id, ctx.c, &q.name) {
            prompt.push_str(&format!(
                "\n\nWhat the author says it did:\n---\n{summary}\n---"
            ));
        }
    }
    if let Some(b) = baselines::read(ctx.root)? {
        prompt.push_str(&baselines::for_reviewer(&b, ctx.last_baselines));
    }
    if let Some(f) = &p.focus {
        prompt.push_str(&format!("\n\nFocus of this review:\n{f}"));
    }
    prompt.push_str(&reading_material(&crate::project_context::with_step(
        ctx.root, &p.reads,
    )?));
    prompt.push_str(&origin_instructions(from_origins));
    prompt.push_str(&origin_for_reviewer(from_origins));
    prompt.push_str(&foreign_for_reviewer(&crate::changes::foreign(
        ctx.root, ctx.id,
    )));
    prompt.push_str(&reviewer_instructions(
        ctx.root,
        ctx.id,
        dir,
        ds,
        crate::decisions::block_of(ctx.root, ctx.id, &p.name)?,
    ));
    Ok(())
}

/// The author's instructions: what it can write, its readings, the current decisions, the questions and
/// the marks. Returns whether the author's session received the decisions.
fn note_author_instructions(
    ctx: &CtxPrompt<'_>,
    p: &Step,
    from_origins: &[crate::links::FromOrigin],
    startup: bool,
    dir: &str,
    ds: &[orquesta_domain::decisions::Decision],
    prompt: &mut String,
) -> R<bool> {
    let mut receives_decisions = false;
    // `writes: [.]` is the whole project: for the mounts and the prompt it is the same as not
    // restricting, but the floor still sees a declared `writes`.
    let writes = p
        .writes
        .as_deref()
        .filter(|v| !(v.len() == 1 && v[0] == "."));
    let report_only = super::is_report_only(p);
    let questions_dir = if report_only { "" } else { dir };
    let context = crate::project_context::with_step(ctx.root, &p.reads)?;
    prompt.push_str(&author_instructions(writes, &context, questions_dir));
    prompt.push_str(&origin_instructions(from_origins));
    if startup {
        prompt.push_str(&foreign_instructions(&crate::changes::foreign(
            ctx.root, ctx.id,
        )));
    }
    if report_only {
        prompt.push_str(&doubts_as_findings());
        return Ok(false);
    }
    prompt.push_str(&question_instructions(
        ctx.root,
        ctx.id,
        dir,
        ds,
        startup,
        crate::decisions::block_of(ctx.root, ctx.id, &p.name)?,
    ));
    // The author's session receives the current decisions here: there is no longer anything pending
    // to continue with them, whether they come from a `follow_up`, from a fix or from resuming after an
    // interruption.
    let author_session = p.agent().is_some_and(|a| a.session == Session::Author)
        || ctx
            .c
            .steps()
            .iter()
            .find(|q| q.is_author())
            .is_some_and(|q| q.name == p.name);
    // Assembling the prompt does not write: whoever runs the step marks them in a row (`receives_decisions`).
    if author_session {
        receives_decisions = true;
    }
    prompt.push_str(&delegated_instructions(dir, ds));
    if let Some(pid) = &p.decision {
        prompt.push_str(&mark_instructions(ctx.root, ctx.id, ds, Some(pid), false));
    } else {
        prompt.push_str(&mark_instructions(ctx.root, ctx.id, ds, None, true));
    }
    Ok(receives_decisions)
}
