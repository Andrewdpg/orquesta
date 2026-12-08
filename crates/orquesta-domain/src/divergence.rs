//! Creative mode: several agents, each with one approach and without seeing the others, propose how to
//! tackle a task, and a judge says whether the proposals are really different or variants of the same
//! idea. It comes from Inerxia: the author explored only `filter` and its patches, and never
//! `raw prerouting`. Independence is guaranteed by the container; the shape of the proposals and of the
//! judgment, by orquesta. The map mode reuses the same to propose what to research, with other
//! approaches and no judge.

use crate::Error;
use crate::error::R;

/// Where each approach writes (`<paso>/<enfoque>/`) and where the judge writes (`<paso>/judge/`).
pub const DIR: &str = ".orquesta-divergence";
pub const JUDGE: &str = "judge";

/// Each approach with the text that is added to the task.
pub const APPROACHES: [(&str, &str); 5] = [
    (
        "generalize",
        "Generalize: solve a more general problem than the one asked, of which this one is a particular case.",
    ),
    (
        "change-deliverable",
        "Change the deliverable: propose delivering something else that solves the underlying need, not what was asked to the letter.",
    ),
    (
        "eliminate",
        "Eliminate the problem: look for how to make it not exist, instead of solving it.",
    ),
    (
        "opposite",
        "Do the opposite of the obvious: think about what the evident path would be and propose the contrary.",
    ),
    (
        "minimal",
        "The minimum: propose the smallest thing that works, even if it leaves things out.",
    ),
];

const SECTIONS: [&str; 4] = [
    "## Approach",
    "## What changes",
    "## What it costs",
    "## When it fits",
];

/// The approaches of the research map: each one looks at the job from a different side, so that what
/// a single agent would not look for shows up.
pub const MAP_APPROACHES: [(&str, &str); 5] = [
    (
        "actors",
        "Look at the actors: who touches the problem, who decides, who bears the consequences and who is not in the conversation.",
    ),
    (
        "risks",
        "Look at the risks: what can go wrong and why, from the legal to the technical.",
    ),
    (
        "dependencies",
        "Look at the dependencies: what the job depends on, technically and legally, and what happens if that changes or fails.",
    ),
    (
        "money",
        "Look at the money: who pays, how much it costs to build and run it, and how the business makes a living.",
    ),
    (
        "time",
        "Look at time: what changes over time, what expires, what grows and what stops being worth it.",
    ),
];

const MAP_SECTIONS: [&str; 2] = ["## Areas", "## What others would miss"];

pub const MAP_APPROACH_PROMPT: &str = "

You are one of several agents proposing what needs to be researched to understand this job; you will not see the others. Your approach:

{approach}

Do not research yet: propose which areas need to be researched and why. The project is mounted read-only: the only thing you can write is `{dir}`.

Write your proposal to `{dir}/proposal.md` with these sections, both with content, which orquesta checks:

## Areas
## What others would miss";

/// What changes between one divergence mode and another. The map has no judge: that two maps
/// coincide is to be expected, and the one that joins them is the step that comes after.
#[derive(Debug, PartialEq)]
pub struct Mode {
    /// The field of the combination that declares the mode, to name it in the errors.
    pub field: &'static str,
    pub approaches: &'static [(&'static str, &'static str)],
    sections: &'static [&'static str],
    pub prompt: &'static str,
    pub with_judge: bool,
}

pub static CREATIVE: Mode = Mode {
    field: "divergence",
    approaches: &APPROACHES,
    sections: &SECTIONS,
    prompt: APPROACH_PROMPT,
    with_judge: true,
};
pub static MAP: Mode = Mode {
    field: "map_divergence",
    approaches: &MAP_APPROACHES,
    sections: &MAP_SECTIONS,
    prompt: MAP_APPROACH_PROMPT,
    with_judge: false,
};

impl Mode {
    /// That the proposal has the mode's sections, each with something in it.
    pub fn verify_proposal(&self, text: &str) -> R<()> {
        let s = sections(text);
        let mut errors = Vec::new();
        for title in self.sections {
            match s.iter().find(|(t, _)| t == &title[3..]) {
                None => errors.push(Error::DivergenceWithoutSection { section: title }),
                Some((_, body)) if body.trim().is_empty() => {
                    errors.push(Error::DivergenceEmptySection { section: title })
                }
                Some(_) => {}
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Error::Several { problems: errors })
        }
    }
}

pub const APPROACH_PROMPT: &str = "

You are one of several agents proposing independent approaches to this task; you will not see the others. Your approach:

{approach}

Do not implement anything. The project is mounted read-only: the only thing you can write is `{dir}`.

Write your proposal to `{dir}/proposal.md` with these sections, all with content, which orquesta checks:

## Approach
## What changes
## What it costs
## When it fits";

pub const JUDGE_PROMPT: &str = "You judge a divergence. Several agents, each with a fresh context and without seeing the others, proposed how to approach this task:
---
{task}
---

The proposals:
{proposals}

Do not judge which one is better. What matters is whether they are truly distinct or variants of the same idea: they are variants if they share the underlying mechanism even if the details change (the same filter with different patches, for example).

The project is mounted read-only: the only thing you can write is `{dir}`. Write your judgment to `{dir}/judgment.md` with exactly these sections, one per pair, which orquesta checks:

{pairs}

In each one, a line `**Difference.**` with how they differ at bottom and a line `**Verdict.** distinct` or `**Verdict.** variants`.";

/// The `## ` sections of a markdown text, with their body.
fn sections(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in text.lines() {
        if let Some(t) = l.strip_prefix("## ") {
            out.push((t.trim().to_string(), String::new()));
        } else if let Some((_, body)) = out.last_mut() {
            body.push_str(l);
            body.push('\n');
        }
    }
    out
}

/// Each pair of approaches once, in the declared order.
pub fn pairs(approaches: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (i, a) in approaches.iter().enumerate() {
        for b in &approaches[i + 1..] {
            out.push((a.clone(), b.clone()));
        }
    }
    out
}

/// The pairs the judge marked as variants (`a / b`), or what the judgment is missing. Each pair goes
/// only once and in any order.
pub fn judge(text: &str, approaches: &[String]) -> R<Vec<String>> {
    let expected = pairs(approaches);
    let mut seen = vec![0usize; expected.len()];
    let mut variants = Vec::new();
    let mut errors = Vec::new();
    for (title, body) in sections(text) {
        let Some((a, b)) = title.split_once(" / ").map(|(a, b)| (a.trim(), b.trim())) else {
            continue;
        };
        let Some(i) = expected
            .iter()
            .position(|(x, y)| (x == a && y == b) || (x == b && y == a))
        else {
            errors.push(Error::DivergenceForeignPair {
                a: a.to_string(),
                b: b.to_string(),
            });
            continue;
        };
        seen[i] += 1;
        let pair = format!("{} / {}", expected[i].0, expected[i].1);
        if !body.contains("**Difference.**") {
            errors.push(Error::DivergenceWithoutDifference { pair: pair.clone() });
        }
        let verdict = body
            .lines()
            .find_map(|l| l.split_once("**Verdict.**"))
            .map(|(_, v)| {
                v.trim()
                    .trim_matches(|c| c == '*' || c == '.')
                    .to_lowercase()
            });
        match verdict.as_deref() {
            Some("distinct") => {}
            Some("variants") => variants.push(pair),
            Some(v) => errors.push(Error::DivergenceInvalidVerdict {
                pair,
                verdict: v.to_string(),
            }),
            None => errors.push(Error::DivergenceWithoutVerdict { pair }),
        }
    }
    for ((a, b), n) in expected.iter().zip(&seen) {
        match n {
            0 => errors.push(Error::DivergenceMissingPair {
                a: a.clone(),
                b: b.clone(),
            }),
            1 => {}
            n => errors.push(Error::DivergenceRepeatedPair {
                a: a.clone(),
                b: b.clone(),
                times: *n,
            }),
        }
    }
    if errors.is_empty() {
        Ok(variants)
    } else {
        Err(Error::Several { problems: errors })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orquesta_core::{Discard, Discardable};

    const PROPOSAL: &str = "## Approach\nCut in raw.\n\n## What changes\nThe cut point.\n## What it costs\nA rule.\n## When it fits\nAlways.\n";

    fn three() -> Vec<String> {
        ["generalize", "eliminate", "minimal"]
            .map(String::from)
            .to_vec()
    }

    fn judgment(verdict: &str) -> String {
        format!(
            "Context.\n\n## generalize / eliminate\n**Difference.** a\n**Verdict.** distinct\n\n## minimal / generalize\n**Difference.** b\n**Verdict.** **distinct**\n\n## eliminate / minimal\n**Difference.** c\n**Verdict.** {verdict}\n"
        )
    }

    #[test]
    fn proposal_needs_four_sections_with_content() {
        assert!(
            CREATIVE
                .verify_proposal(PROPOSAL)
                .discard(Discard::NotTheShape)
                .is_some()
        );
        let without_cost = PROPOSAL.replace("## What it costs\nA rule.\n", "");
        assert_eq!(
            CREATIVE
                .verify_proposal(&without_cost)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "section `## What it costs` is missing"
        );
        let empty = PROPOSAL.replace("Always.", "  ");
        assert_eq!(
            CREATIVE
                .verify_proposal(&empty)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "section `## When it fits` is empty"
        );
        assert!(
            CREATIVE
                .verify_proposal("")
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("`## Approach`")
        );
    }

    #[test]
    fn map_proposal_needs_areas_and_content_no_one_else_would_check() {
        let good =
            "## Areas\n- regulation of cuts\n\n## What others would miss\nThe client's blog.\n";
        assert!(
            MAP.verify_proposal(good)
                .discard(Discard::NotTheShape)
                .is_some()
        );
        let empty = good.replace("The client's blog.", " ");
        assert_eq!(
            MAP.verify_proposal(&empty)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "section `## What others would miss` is empty"
        );
        assert_eq!(
            MAP.verify_proposal(PROPOSAL)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "section `## Areas` is missing; section `## What others would miss` is missing"
        );
        // Each map approach has its fixed text and does not share a name with the creative ones.
        assert_eq!(
            MAP.approaches.iter().map(|(e, _)| *e).collect::<Vec<_>>(),
            ["actors", "risks", "dependencies", "money", "time"]
        );
        assert!(
            MAP.approaches
                .iter()
                .all(|(e, t)| !t.is_empty() && !CREATIVE.approaches.iter().any(|(c, _)| c == e))
        );
        assert!(!MAP.with_judge && CREATIVE.with_judge);
    }

    #[test]
    fn judgment_covers_each_pair_once_and_returns_variants() {
        assert_eq!(
            judge(&judgment("distinct"), &three()).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            judge(&judgment("Variants."), &three()).unwrap(),
            vec!["eliminate / minimal".to_string()]
        );
    }

    #[test]
    fn judgment_names_pair_missing_extra_or_without_verdict() {
        let missing = judgment("distinct").replace(
            "## eliminate / minimal\n**Difference.** c\n**Verdict.** distinct\n",
            "",
        );
        assert_eq!(
            judge(&missing, &three())
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "pair `eliminate / minimal` is missing"
        );
        let double = format!(
            "{}\n## eliminate / generalize\n**Difference.** x\n**Verdict.** distinct\n",
            judgment("distinct")
        );
        assert_eq!(
            judge(&double, &three())
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "pair `generalize / eliminate` appears 2 times"
        );
        assert_eq!(
            judge(&judgment("similar"), &three())
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "the verdict of pair `eliminate / minimal` is `similar`: it must be `distinct` or `variants`"
        );
        let foreign = format!(
            "{}\n## opposite / minimal\n**Difference.** x\n**Verdict.** distinct\n",
            judgment("distinct")
        );
        assert!(
            judge(&foreign, &three())
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("`opposite / minimal`")
        );
        let without_difference = judgment("distinct").replace("**Difference.** c\n", "");
        assert_eq!(
            judge(&without_difference, &three())
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "pair `eliminate / minimal` is missing **Difference.**"
        );
    }
}
