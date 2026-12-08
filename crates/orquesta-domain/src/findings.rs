//! The shape of a review and of the author's answer, checked by orquesta and not requested by prompt
//! (rule "determinista primero", spec v2). The quality of each finding is still judgment; this only
//! guarantees that they are complete and that none is left without an answer.

use crate::Error;
use crate::error::R;
use orquesta_core::{Discard, Discardable};

// `Environment`: what in the environment could give that result without the mechanism, and how it was
// discarded (H-24 of Inerxia: a virtio NIC "measured" a FastTrack that never happened).
const FILES: &str = "**Files.**";
const LABELS: [&str; 5] = [
    "**Evidence.**",
    "**Consequence.**",
    "**What to change.**",
    "**Environment.**",
    FILES,
];
const CLAIMS: &str = "## Claims reviewed";
const STATES: [&str; 3] = ["partially applied", "applied", "discarded"];

/// `## 3. Title` → 3. A `## ` without a number (context, "what is fine") is not a finding.
fn number(title: &str) -> Option<usize> {
    let (n, rest) = title.split_once('.')?;
    if rest.starts_with(' ') {
        n.parse().discard(Discard::NotTheShape)
    } else {
        None
    }
}

/// A finding and the project files it is about (`**Files.**`): the engine uses them to tell whether the
/// author can apply it or it belongs to the job that owns the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub number: usize,
    pub title: String,
    pub files: Vec<String>,
}

/// The paths of a `**Files.**` line: the ones in backticks, or the comma-separated words; `none` is empty.
fn files_of(body: &str) -> Vec<String> {
    let Some(line) = body.lines().find_map(|l| l.trim().strip_prefix(FILES)) else {
        return Vec::new();
    };
    let ticks: Vec<String> = line
        .split('`')
        .skip(1)
        .step_by(2)
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if !ticks.is_empty() {
        return ticks;
    }
    line.split(',')
        .map(|p| p.trim().trim_end_matches('.').to_string())
        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("none"))
        .collect()
}

/// How many findings the review has, or what its shape is missing.
pub fn count(review: &str) -> R<usize> {
    parse(review).map(|f| f.len())
}

/// The review's findings with their files, or what its shape is missing.
pub fn parse(review: &str) -> R<Vec<Finding>> {
    if review.trim().is_empty() {
        return Err(Error::EmptyReview);
    }
    let mut findings: Vec<(usize, String, String)> = Vec::new();
    let mut current: Option<(usize, String, String)> = None;
    for l in review.lines() {
        if let Some(title) = l.strip_prefix("## ") {
            findings.extend(current.take());
            current = number(title).map(|n| {
                let name = title.split_once('.').map_or("", |(_, t)| t.trim());
                (n, name.to_string(), String::new())
            });
        } else if let Some((_, _, body)) = current.as_mut() {
            body.push_str(l);
            body.push('\n');
        }
    }
    findings.extend(current);
    if findings.is_empty() {
        let line = |s: &str| review.lines().any(|l| l.trim() == s);
        // With no findings, the answer also goes through the environment: which claims were reviewed and why they hold.
        return match (line("No findings."), line(CLAIMS)) {
            (true, true) => Ok(Vec::new()),
            (true, false) => Err(Error::ReviewWithoutClaims),
            _ => Err(Error::ReviewWithoutFindings),
        };
    }
    let mut errors = Vec::new();
    for (i, (n, _, body)) in findings.iter().enumerate() {
        if *n != i + 1 {
            return Err(Error::UnorderedFindings {
                expected: i + 1,
                found: *n,
            });
        }
        let lack: Vec<&str> = LABELS.into_iter().filter(|e| !body.contains(*e)).collect();
        if !lack.is_empty() {
            errors.push(Error::IncompleteFinding {
                number: *n,
                lack: lack.iter().map(|e| e.to_string()).collect(),
            });
        }
    }
    if errors.is_empty() {
        Ok(findings
            .iter()
            .map(|(number, title, body)| Finding {
                number: *number,
                title: title.clone(),
                files: files_of(body),
            })
            .collect())
    } else {
        Err(Error::Several { problems: errors })
    }
}

/// `2. partially applied: motivo` → 2. Accepts the state in bold and in capitals.
fn answer(l: &str) -> Option<usize> {
    let (n, rest) = l.trim().split_once('.')?;
    let n = n.parse().discard(Discard::NotTheShape)?;
    let rest = rest.trim_start().trim_start_matches("**").to_lowercase();
    let state = STATES.into_iter().find(|e| rest.starts_with(*e))?;
    rest[state.len()..]
        .trim_start_matches("**")
        .starts_with(':')
        .then_some(n)
}

/// That the author's answer has exactly one line for each of the `n` findings. The other lines are
/// ignored: it can explain whatever it wants around them.
pub fn verify_answer(text: &str, n: usize) -> R<()> {
    let mut times = vec![0usize; n + 1];
    let mut outside = Vec::new();
    for num in text.lines().filter_map(answer) {
        match times.get_mut(num).filter(|_| num > 0) {
            Some(v) => *v += 1,
            None => outside.push(num.to_string()),
        }
    }
    let lack: Vec<usize> = (1..=n).filter(|i| times[*i] == 0).collect();
    let find_repeated: Vec<usize> = (1..=n).filter(|i| times[*i] > 1).collect();
    let mut errors = Vec::new();
    if !lack.is_empty() {
        errors.push(Error::MissingAnswers { numbers: lack });
    }
    if !find_repeated.is_empty() {
        errors.push(Error::RepeatedAnswers {
            numbers: find_repeated,
        });
    }
    if !outside.is_empty() {
        errors.push(Error::AnswersOutside {
            total: n,
            numbers: outside
                .iter()
                .filter_map(|x| x.parse().discard(Discard::NotTheShape))
                .collect(),
        });
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(Error::Several { problems: errors })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "# Review\n\nScope: everything.\n\n## 1. Missing X\n\n**Evidence.** a\n**Consequence.** b\n**What to change.** c\n**Environment.** d\n**Files.** `docs/a.md`\n\n## 2. Extra Y\n**Evidence.** a\n**Consequence.** b\n**What to change.** c\n**Environment.** d\n**Files.** `docs/a.md`\n\n## What is fine\nNothing else.\n";

    #[test]
    fn counts_numbered_findings_and_ignores_sections_without_number() {
        assert_eq!(count(GOOD).unwrap(), 2);
        assert!(
            count("No findings.\n")
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("## Claims reviewed")
        );
        assert_eq!(
            count("## Claims reviewed\nI reviewed X.\n\nNo findings.\n").unwrap(),
            0
        );
    }

    #[test]
    fn error_names_missing_finding_and_label() {
        let bad = GOOD.replace("## 2. Extra Y\n**Evidence.** a\n", "## 2. Extra Y\n");
        assert_eq!(
            count(&bad).unwrap_err().message(orquesta_core::Locale::En),
            "finding 2 is missing **Evidence.**"
        );
        assert!(
            count(&GOOD.replace("## 2.", "## 3."))
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("`## 3.`")
        );
        let without_environment = GOOD.replacen("**Environment.** d\n", "", 1);
        assert_eq!(
            count(&without_environment)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "finding 1 is missing **Environment.**"
        );
        assert!(count("").discard(Discard::NotTheShape).is_none());
        assert!(
            count("I reviewed it and everything is fine.")
                .unwrap_err()
                .message(orquesta_core::Locale::En)
                .contains("No findings.")
        );
    }

    #[test]
    fn each_finding_names_its_files() {
        let f = parse(GOOD).unwrap();
        assert_eq!(f[0].title, "Missing X");
        assert_eq!(f[0].files, vec!["docs/a.md".to_string()]);
        let plain = GOOD.replacen("`docs/a.md`", "a.md, b/c.md.", 1);
        assert_eq!(parse(&plain).unwrap()[0].files, ["a.md", "b/c.md"]);
        let none = GOOD.replacen("`docs/a.md`", "none", 1);
        assert!(parse(&none).unwrap()[0].files.is_empty());
        let lacks = GOOD.replacen("**Files.** `docs/a.md`\n", "", 1);
        assert_eq!(
            count(&lacks)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "finding 1 is missing **Files.**"
        );
    }

    #[test]
    fn answer_covers_each_finding_once() {
        let ok = "I applied almost everything.\n\n1. **Applied**: it was true.\n2. partially applied: only half.\n3. Discarded: does not apply.\n";
        assert!(verify_answer(ok, 3).discard(Discard::NotTheShape).is_some());
        assert!(
            verify_answer("whatever", 0)
                .discard(Discard::NotTheShape)
                .is_some()
        );
        assert_eq!(
            verify_answer(ok, 4)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "answers to findings 4 are missing"
        );
        let bad = "1. applied: x\n1. discarded: y\n5. applied: z\n0. applied: w\n";
        assert_eq!(
            verify_answer(bad, 2)
                .unwrap_err()
                .message(orquesta_core::Locale::En),
            "answers to findings 2 are missing; you answered findings 1 more than once; the review has 2 findings and you answered 5, 0"
        );
        // A state that is not in the list does not count as an answer.
        assert!(
            verify_answer("1. Done: x\n", 1)
                .discard(Discard::NotTheShape)
                .is_none()
        );
    }
}
