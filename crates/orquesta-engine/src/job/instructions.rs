//! The instructions about questions, marks and delegated decisions that go into a step's prompt:
//! `build` and the questions module assemble them, and both use them.

use crate::decisions as decisions_engine;
use orquesta_core::JobId;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::decisions;
use std::path::Path;

pub(in crate::job) fn delegated_instructions(dir: &str, ds: &[decisions::Decision]) -> String {
    let delegated: Vec<&decisions::Decision> = ds
        .iter()
        .filter(|d| d.mark == decisions::Mark::Delegated && d.decision.is_none())
        .collect();
    if delegated.is_empty() {
        return String::new();
    }
    let mut s = format!(
        "\n\nThe person delegated these decisions to you. Decide them and write `{dir}/decision.yaml` with `id`, `decision` and `why` (one for each):"
    );
    for d in delegated {
        s.push_str(&format!(
            "\n- {}: {} — what depends on it: {}",
            d.id, d.question, d.depends
        ));
    }
    s
}

pub(in crate::job) fn mark_instructions(
    root: &Path,
    id: &str,
    ds: &[decisions::Decision],
    alone: Option<&str>,
    only_resolved: bool,
) -> String {
    let marks = match decisions_engine::current_marks(root, id) {
        Ok(m) => m,
        Err(e) => {
            if alone.is_some() {
                return format!("\n\nThe marks in the code could not be searched: {e}");
            }
            return String::new();
        }
    };
    let mut lines = Vec::new();
    for d in ds {
        if alone.is_some_and(|p| d.id != p) {
            continue;
        }
        if alone.is_none()
            && only_resolved
            && matches!(d.mark, decisions::Mark::Open | decisions::Mark::Assumption)
        {
            continue;
        }
        let Some(locations) = marks.get(&d.id) else {
            continue;
        };
        let locations = locations
            .iter()
            .map(|(a, l)| format!("{a}:{l}"))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("- {} ({}): {locations}", d.id, d.mark.name()));
    }
    if lines.is_empty() {
        if alone.is_some() {
            return "\n\nNo marks of that decision were found in the code.".into();
        }
        return String::new();
    }
    format!(
        "\n\nAssumption marks in the code; update or remove the ones that no longer apply:\n{}",
        lines.join("\n")
    )
}

pub(in crate::job) fn question_instructions(
    root: &Path,
    id: &JobId,
    dir: &str,
    ds: &[decisions::Decision],
    startup: bool,
    ids: Option<(u32, u32)>,
) -> String {
    let mut s = if startup {
        "\n\nBefore implementing, read the request, the context and the repo. If something that changes the design or affects later parts or phases is not settled, ask it before writing code.".to_string()
    } else {
        "\n\nIf something that changes the design or affects later parts or phases is not settled, ask it before deciding on your own.".to_string()
    };
    s.push_str(" First look for the answer in the project (documents, folders, databases).");
    let free = ds
        .iter()
        .filter_map(|d| {
            d.id.strip_prefix("Q-")?
                .parse::<u32>()
                .discard(Discard::NotTheShape)
        })
        .max()
        .unwrap_or(0)
        + 1;
    let (first, ids_rule) = match ids {
        Some((a, b)) => (
            a,
            format!(
                "Your ids are `Q-{a}` to `Q-{b}`: use them in order, and cite them in your report; any other id may already be someone else's."
            ),
        ),
        None => (
            free,
            format!(
                "The next free id is `Q-{free}`; if you bring no `id`, orquesta assigns the next free one."
            ),
        ),
    };
    s.push_str(&format!(
        "\n\nWrite your questions only to `{dir}/questions.yaml`, with this shape:\n\n- id: Q-{first}\n  question: \"…\"\n  level: short            # short | partial | free\n  options: [\"…\", \"…\"]   # optional\n  depends: \"which parts or phases depend on the answer\"\n  is_discovered: \"…\"      # optional: where an agent of this job finds it out\n  answers: \"…\"            # optional: who or what answers it when the source is out of reach\n\n`is_discovered` is where an agent of this job finds it out, with what it has mounted (the project, its documents, public sources): a standard, a regulation, some documentation, something of the project you did not find. Orquesta researches it before asking the person, and such a question does not halt your step. If the source is out of reach (a system without access, like Jira without credentials or an external database; or a person), do not use `is_discovered`: put in `answers` who or what answers it. Leave both empty only if a person decides it: preferences, their own policies, scope. Never put them together.\n\nA `short` question changes the underlying model and halts the step; a `partial` one affects only one part and lets the rest finish; a `free` one halts nothing and the job can finish with it open. Every doubt you leave open in what you write, register it in `questions.yaml` too; if your deliverable lists questions, each one carries its orquesta `Q-n`. {ids_rule} While you wait for the answer, move forward with everything that does not depend on it. When that runs out, finish and say what was left waiting on which question. Do not carry on with an assumption the person did not choose.\n\nOnly where you use an assumption the person chose (`mark: assumption`), leave a comment with `ASSUMPTION({id}/Q-n): <short phrase>` in the syntax of the language you are touching; if the question is inherited, the mark carries the owner job, as in its id: `ASSUMPTION(<job>/Q-n)`. You can share an inference of your own as information, but do not build on it or mark it. That questions directory is the exception to the step's write limit."
    ));
    s.push_str(&list_decisions(ds));
    s.push_str(&list_inherited(root, id));
    s
}

pub(in crate::job) fn reviewer_instructions(
    root: &Path,
    id: &JobId,
    dir: &str,
    ds: &[decisions::Decision],
    ids: Option<(u32, u32)>,
) -> String {
    let mut s = question_instructions(root, id, dir, ds, false, ids);
    s.push_str("\n\nAssumption marks found in the code:");
    match decisions_engine::current_marks(root, id) {
        Ok(m) if m.is_empty() => s.push_str("\n- none"),
        Ok(m) => {
            for (pid, locations) in m {
                let locations = locations
                    .iter()
                    .map(|(a, l)| format!("{a}:{l}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                s.push_str(&format!("\n- {pid}: {locations}"));
            }
        }
        Err(e) => s.push_str(&format!("\n- they could not be searched: {e}")),
    }
    s.push_str("\n\nMarks that do not point to a chosen assumption (open, answered or nonexistent question):");
    match decisions_engine::marks_without_assumption(root, id) {
        Ok(m) if m.is_empty() => s.push_str("\n- none"),
        Ok(m) => m.iter().for_each(|l| s.push_str(&format!("\n- {l}"))),
        Err(e) => s.push_str(&format!("\n- they could not be searched: {e}")),
    }
    s.push_str("\n\nAs a reviewer, mark as a finding:\n- a decision that crosses a boundary (changes an agreement, another part or a later phase) and is not registered;\n- an `ASSUMPTION(<job>/Q-n)` mark of a decision already confirmed or changed;\n- an assumption used without its mark;\n- a doubt the job leaves open (in the code or in the text) without its `Q-n` in `decisions.yaml`;\n- a question whose level does not fit: a `free` one whose answer changes something the step did anyway;\n- a question with `is_discovered` whose source is out of reach.\n\nYour questions always count as `partial`: they do not cut the step.");
    s
}

pub(in crate::job) fn list_decisions(ds: &[decisions::Decision]) -> String {
    if ds.is_empty() {
        return "\n\nThere are no registered decisions yet.".into();
    }
    let mut s = String::from("\n\nCurrent decisions:");
    for d in ds {
        s.push_str(&format!(
            "\n- {} [{}; {}]: {}",
            d.id,
            d.mark.name(),
            d.level.name(),
            d.question
        ));
        if let Some(x) = &d.decision {
            s.push_str(&format!(" — decision: {x}"));
        }
        if let Some(x) = &d.why {
            s.push_str(&format!(" — why: {x}"));
        }
    }
    s
}

/// The origins' open questions: they are shared, so they are not asked again; one's own level is
/// declared.
pub(in crate::job) fn list_inherited(root: &Path, id: &JobId) -> String {
    let mut s = String::new();
    for (r, o) in crate::links::origins(root, id)
        .discard(Discard::View)
        .unwrap_or_default()
    {
        let Some(oid) = crate::job::verify_id(&o).discard(Discard::NotTheShape) else {
            continue;
        };
        for d in decisions_engine::load(&r, &oid)
            .discard(Discard::View)
            .unwrap_or_default()
        {
            if d.mark != decisions::Mark::Open {
                continue;
            }
            if s.is_empty() {
                s.push_str("\n\nOpen questions inherited from other jobs: if one of these holds you back here, declare it with `inherits: <job>/Q-n` and its `level` (plus its `depends`, without `question`); do not ask it again.");
            }
            s.push_str(&format!("\n- {o}/{}: {}", d.id, d.question));
        }
    }
    s
}
