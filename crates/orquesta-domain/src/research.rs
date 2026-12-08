//! Research into understanding with verified coverage: the map of what to research, the shape of
//! the findings, and that each area to research has its own folder. Pure: downloading and converting
//! the sources is the wiring's job.

use crate::Error;
use crate::error::R;
use orquesta_core::{Discard, Discardable};
use serde::{Deserialize, Serialize};

/// A map that orquesta accepts, for the prompt of whoever builds it. A test checks that it can be read.
pub const MAP_EXAMPLE: &str = r#"areas:
  - name: business
    decision: research
    from: [actors]
    why: "We need to know how the client makes money before proposing anything."
    questions:
      - "Who pays, and why?"
  - name: notice-rules
    decision: research
    why: "Suspending a service for late payment is regulated."
    questions:
      - "What prior notice does the regulator require before suspending?"
  - name: deployment
    decision: not_applicable
    why: "The challenge is demonstrated locally; there is no deployment to research."
"#;

/// The shape of `findings.md`, with an example that orquesta accepts. A test checks that it can be read.
pub const FINDINGS_SHAPE: &str = r#"## H-1. The regulator requires prior notice before suspending

**Finding.** Prose with what was found and why it matters for the job.
**Source.** https://example.test/rules/notice.htm
**Quote.** "If the user does not pay on this date, the service may be suspended after prior notice from the operator."

## H-2. The manager cuts service after 30 days overdue

**Finding.** What they said and what it changes for the job.
**Source.** person: Jane Doe (representative)
"#;

/// What gets added to the task of whoever merges the proposals into the map.
pub const MAP_PROMPT: &str = "

Several agents proposed, each from its own approach and without seeing the others, what needs to be researched to understand this job. Their proposals:
{proposals}

Merge them into a single map. Do not keep only what they all say: what only one of them saw also counts, because it is exactly what nobody else was going to look for. Do not research yet. Write the map to `{file}`; a person will approve it, and may edit it, before orquesta launches one researcher per area.

The map has the areas this job needs, at least one. Each area may say in `from` which proposals it came from (their names, as a list). Each area has `decision: research` with at least one question, `decision: not_applicable` with its `why`, or `decision: verified` with its `why`.

`verified` is for an area that was already researched in an earlier pass and whose evidence still holds: it is not researched again, it is checked again. It needs `why`, and its folder and its findings must still be there.

There are no fixed areas: add only the ones this job needs. Each one has to come from a proposal, from the repo or from a question in the request. If an area does not apply, use `not_applicable` with a concrete reason; do not fill it with generic market questions. Orquesta checks that there is at least one area, that `not_applicable` and `verified` say why, that `research` has at least one question, and that names are lowercase letters, digits and `-`, without repeats: each name is the folder of its research.

The shape, with an example that orquesta accepts:

```yaml
{example}```";

/// What gets added to the task of each researcher. What comes from the map goes at the end of the replacement.
pub const RESEARCH_PROMPT: &str = "

You are the researcher of one area of the map a person approved. Others research the other areas at the same time; you, only this one.

Area: `{area}`
Why: {why}
Questions:
{questions}

Search the web, the project's documents and what you know about the people in the job. The project is mounted read-only: the only thing you can write is `{dir}`.

Write what you found to `{dir}/findings.md`, one section per finding, with this shape, which orquesta checks:

{shape}
Number from H-1 without gaps. The source is an http(s) link, a project path that exists, or `person: <name> (stakeholder | representative)`: stakeholder if they are the one who has the problem, representative if they speak for them. If the job's operator told you and not the stakeholder, do not present it as the stakeholder's word: it is an assumption to confirm with the real owner. The quote is optional, verbatim and one continuous stretch: copy it from the source without ellipses, without paraphrasing and without joining separate parts. Orquesta looks for it in the source converted to text with `markitdown`; check it before writing it with that same path: `curl -sSL --fail --max-time 30 <link> -o /tmp/source && markitdown /tmp/source` for a link, or `markitdown <path>` for a path. The search ignores case, spaces, punctuation and markup, but the quote has to be in that text. If it does not appear, leave it out or change the source: the step halts. A person has no quote.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "MapDecision"))]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Research,
    NotApplicable,
    /// Already researched in an earlier pass, and its evidence still holds: it is not researched
    /// again, it is checked again. The map tells the truth about what was researched.
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "MapArea"))]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub name: String,
    pub decision: Decision,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub questions: Vec<String>,
    /// The proposals the area came from, by name. The agent that merges the proposals fills it in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
    /// Who researches this area, if not whoever the step says. A person sets it before approving the map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AreaAgent>,
}

/// The agent of one area. Without `harness` it is the one the model name belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct AreaAgent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<crate::harness::Harness>,
    pub model: String,
}

impl AreaAgent {
    /// The same bounds the model of a plan step has.
    fn valid(&self) -> bool {
        let m = self.model.trim();
        !m.is_empty() && m.chars().count() <= 200 && m.chars().all(|x| x.is_ascii_graphic())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub areas: Vec<Area>,
}

/// The map in `map.yaml`, or everything that breaks its rules, each error with the area that causes it.
pub fn read_map(text: &str) -> R<Map> {
    let m: Map = serde_saphyr::from_str(text).map_err(|source| Error::MalformedMap {
        source: Box::new(source),
    })?;
    let mut errors = Vec::new();
    if m.areas.is_empty() {
        errors.push(Error::MapWithoutAreas);
    }
    for (i, a) in m.areas.iter().enumerate() {
        let n = &a.name;
        // The name is the folder `research/<area>/`.
        if !crate::ids::valid_slug(n) {
            errors.push(Error::InvalidAreaName { name: n.clone() });
        }
        let times = m.areas.iter().filter(|b| &b.name == n).count();
        if times > 1 && m.areas[..i].iter().all(|b| &b.name != n) {
            errors.push(Error::RepeatedArea {
                name: n.clone(),
                times,
            });
        }
        if let Some(agent) = a.agent.as_ref().filter(|g| !g.valid()) {
            errors.push(Error::InvalidAreaModel {
                name: n.clone(),
                model: agent.model.clone(),
            });
        }
        if let Some(origin) = a.from.iter().find(|o| !crate::ids::valid_slug(o)) {
            errors.push(Error::InvalidAreaOrigin {
                name: n.clone(),
                origin: origin.clone(),
            });
        }
        match a.decision {
            Decision::NotApplicable if a.why.trim().is_empty() => {
                errors.push(Error::AreaNotApplicableWithoutReason { name: n.clone() })
            }
            Decision::Verified if a.why.trim().is_empty() => {
                errors.push(Error::VerifiedAreaWithoutReason { name: n.clone() })
            }
            Decision::Research if a.questions.iter().all(|q| q.trim().is_empty()) => {
                errors.push(Error::AreaWithoutQuestions { name: n.clone() })
            }
            _ => {}
        }
    }
    if errors.is_empty() {
        Ok(m)
    } else {
        Err(Error::Several { problems: errors })
    }
}

/// The areas to research in this pass (decision 4 of the design): all of them if there is no previous
/// map; if there is one, the ones that were not researched before or whose questions changed. The
/// rest keep their folder, which is still checked again.
pub fn to_research(new: &Map, previous: Option<&Map>) -> Vec<String> {
    let equal = |a: &Area| {
        previous.is_some_and(|m| {
            m.areas.iter().any(|b| {
                b.name == a.name && b.decision == Decision::Research && b.questions == a.questions
            })
        })
    };
    new.areas
        .iter()
        .filter(|a| a.decision == Decision::Research && !equal(a))
        .map(|a| a.name.clone())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Link(String),
    Path(String),
    Person { name: String, interested: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub number: usize,
    pub title: String,
    pub source: Source,
    pub quote: Option<String>,
}

/// `H-3. Title` → (3, "Title"). A `## ` without that shape is context, not a finding.
fn header(l: &str) -> Option<(usize, String)> {
    let (n, rest) = l.strip_prefix("H-")?.split_once('.')?;
    (rest.is_empty() || rest.starts_with(' ')).then_some(())?;
    Some((
        n.parse().discard(Discard::NotTheShape)?,
        rest.trim().to_string(),
    ))
}

/// The source as written after `**Source.**`. Whether the path exists is checked by the wiring.
fn source(t: &str) -> Option<Source> {
    if t.starts_with("http://") || t.starts_with("https://") {
        return (!t.contains(char::is_whitespace)).then(|| Source::Link(t.into()));
    }
    if let Some(p) = t.strip_prefix("person:") {
        let (name, role) = p.trim_end().strip_suffix(')')?.rsplit_once('(')?;
        let name = name.trim();
        let interested = match role {
            "stakeholder" => true,
            "representative" => false,
            _ => return None,
        };
        return (!name.is_empty()).then(|| Source::Person {
            name: name.into(),
            interested,
        });
    }
    // Only relative paths that stay inside the project: that is what the researcher can cite.
    let r = t.trim_matches('`');
    let inside = std::path::Path::new(r).components().all(|c| {
        matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    });
    (!r.is_empty() && inside && !r.contains(char::is_whitespace)).then(|| Source::Path(r.into()))
}

/// The findings in `research/<area>/findings.md`, or what its shape is missing. It does not
/// check whether the quote appears in the source: that requires downloading or reading it.
pub fn read_findings(text: &str) -> R<Vec<Finding>> {
    let mut sections: Vec<(usize, String, String)> = Vec::new();
    let mut current: Option<(usize, String, String)> = None;
    for l in text.lines() {
        if let Some(title) = l.strip_prefix("## ") {
            sections.extend(current.take());
            current = header(title).map(|(n, t)| (n, t, String::new()));
        } else if let Some((_, _, body)) = current.as_mut() {
            body.push_str(l);
            body.push('\n');
        }
    }
    sections.extend(current);
    if sections.is_empty() {
        return Err(Error::FindingsWithoutSections);
    }
    let mut findings = Vec::new();
    let mut errors = Vec::new();
    for (i, (n, title, body)) in sections.into_iter().enumerate() {
        if n != i + 1 {
            return Err(Error::UnorderedResearchFindings {
                expected: i + 1,
                found: n,
            });
        }
        // ponytail: each label is worth what remains of its line; a quote split across several lines is not joined.
        let label = |e: &str| {
            body.lines()
                .find_map(|l| l.trim_start().strip_prefix(e).map(str::trim))
        };
        let lack: Vec<&str> = ["**Finding.**", "**Source.**"]
            .into_iter()
            .filter(|e| label(e).is_none())
            .collect();
        if !lack.is_empty() {
            errors.push(Error::FindingWithoutLabels {
                number: n,
                lack: lack.iter().map(|e| e.to_string()).collect(),
            });
            continue;
        }
        let raw_step = label("**Source.**").unwrap_or_default();
        let Some(f) = source(raw_step) else {
            errors.push(Error::InvalidSource {
                number: n,
                value: raw_step.to_string(),
            });
            continue;
        };
        let quote = label("**Quote.**").map(|c| {
            c.trim_matches(['"', '\u{201c}', '\u{201d}', '\u{ab}', '\u{bb}'])
                .trim()
                .to_string()
        });
        match (&f, &quote) {
            // What a person said has no text to check the quote against.
            (Source::Person { .. }, Some(_)) => errors.push(Error::PersonWithQuote { number: n }),
            (_, Some(c)) if c.is_empty() => errors.push(Error::EmptyQuote { number: n }),
            _ => findings.push(Finding {
                number: n,
                title,
                source: f,
                quote,
            }),
        }
    }
    if errors.is_empty() {
        Ok(findings)
    } else {
        Err(Error::Several { problems: errors })
    }
}

/// What a text conversion (`markitdown`) or the researcher changes without changing what was said:
/// spaces, line breaks, quotes, punctuation, case, bold, links and HTML entities. What remains is a
/// sequence of lowercase words: two texts with the same words in the same order are equal even if
/// the markup changed.
pub fn normalize(t: &str) -> String {
    let clean = unmarked(t);
    let mut output = String::with_capacity(clean.len());
    let mut separation = true;
    for c in clean.chars() {
        if c.is_alphanumeric() {
            output.extend(c.to_lowercase());
            separation = false;
        } else if !separation {
            output.push(' ');
            separation = true;
        }
    }
    if output.ends_with(' ') {
        output.pop();
    }
    output
}

/// Removes from the text whatever is not a word: HTML tags, Markdown link targets, footnote marks
/// and invisible characters. Entities are decoded first, so that `&amp;` does not count as the word
/// `amp`.
fn unmarked(t: &str) -> String {
    let t = decode_entities(t);
    let mut output = String::with_capacity(t.len());
    let mut rest = t.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\u{ad}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}' => {}
            '[' => {
                let mut label = String::new();
                let mut closed = false;
                for d in rest.by_ref() {
                    if d == ']' {
                        closed = true;
                        break;
                    }
                    label.push(d);
                }
                let link = closed && rest.peek() == Some(&'(');
                if link {
                    rest.next();
                    let mut level = 1;
                    for d in rest.by_ref() {
                        if d == '(' {
                            level += 1;
                        } else if d == ')' {
                            level -= 1;
                            if level == 0 {
                                break;
                            }
                        }
                    }
                }
                // `[texto](url)` keeps the text; `[1]` or `[^1]` are footnote marks, not words.
                let note = !link
                    && (label.starts_with('^')
                        || (!label.is_empty() && label.chars().all(|d| d.is_ascii_digit())));
                if !note {
                    output.push(' ');
                    output.push_str(&label);
                }
            }
            '<' if rest
                .peek()
                .is_some_and(|d| d.is_alphabetic() || *d == '/' || *d == '!') =>
            {
                for d in rest.by_ref() {
                    if d == '>' {
                        break;
                    }
                }
            }
            _ => output.push(c),
        }
    }
    output
}

/// Decodes the HTML entities that usually appear in a source: the named ones and the numeric ones.
fn decode_entities(t: &str) -> String {
    let mut output = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find('&') {
        output.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|f| *f <= 10) else {
            output.push('&');
            rest = &rest[i + 1..];
            continue;
        };
        let body = &tail[1..end];
        let c = match body {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => body
                .strip_prefix("#x")
                .or_else(|| body.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).discard(Discard::NotTheShape))
                .or_else(|| {
                    body.strip_prefix('#')
                        .and_then(|d| d.parse::<u32>().discard(Discard::NotTheShape))
                })
                .and_then(char::from_u32),
        };
        if let Some(c) = c {
            output.push(c);
            rest = &tail[end + 1..];
        } else {
            output.push('&');
            rest = &rest[i + 1..];
        }
    }
    output.push_str(rest);
    output
}

/// Whether the quote is in the source text. An empty quote proves nothing.
pub fn appears(quote: &str, text: &str) -> bool {
    let c = normalize(quote);
    !c.is_empty() && normalize(text).contains(&c)
}

/// (areas to research without a folder, folders that do not belong to an area to research). The
/// first one halts; the second is a notice for the reviewer (decision 4), including the folder of an
/// area that became `no_aplica`.
pub fn coverage(map: &Map, existing: &[String]) -> (Vec<String>, Vec<String>) {
    // A `verificada` also has to have its folder: it is the evidence that gets checked again.
    let required: Vec<&str> = map
        .areas
        .iter()
        .filter(|a| matches!(a.decision, Decision::Research | Decision::Verified))
        .map(|a| a.name.as_str())
        .collect();
    let lack = required
        .iter()
        .filter(|n| !existing.iter().any(|e| e == *n))
        .map(|n| n.to_string())
        .collect();
    let extra = existing
        .iter()
        .filter(|e| !required.contains(&e.as_str()))
        .cloned()
        .collect();
    (lack, extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The problems of an error: those of `Several`, or the error itself.
    fn problems(e: &Error) -> &[Error] {
        match e {
            Error::Several { problems } => problems,
            other => std::slice::from_ref(other),
        }
    }

    const MAP: &str = r#"areas:
  - name: negocio
    decision: research
    why: "We need to know how it earns money."
    questions: ["Who pays?"]
  - name: competencia
    decision: research
    questions: ["Who else does it?"]
  - name: usuarios
    decision: research
    questions: ["Who uses it?"]
  - name: notice-rules
    decision: research
    why: "Late-payment suspensions are regulated."
    questions:
      - "What prior notice does the regulator require before suspending?"
  - name: tecnologia
    decision: research
    questions: ["How does RouterOS work?"]
  - name: despliegue
    decision: not_applicable
    why: "The challenge is shown locally; there is no deployment to research."
  - name: blog-cliente
    decision: research
    questions: ["What does the client publish?"]
"#;

    fn map() -> Map {
        read_map(MAP).unwrap()
    }

    #[test]
    fn reads_map_that_complies_with_rules() {
        let m = map();
        assert_eq!(m.areas.len(), 7);
        assert_eq!(m.areas[5].decision, Decision::NotApplicable);
    }

    #[test]
    fn map_with_single_own_area_is_accepted() {
        let m = read_map(
            "areas:\n  - name: precios\n    decision: research\n    questions: [\"How much does the competition charge?\"]\n",
        )
        .unwrap();
        assert_eq!(m.areas.len(), 1);
        assert_eq!(m.areas[0].name.to_string(), "precios");
    }

    #[test]
    fn map_without_areas_is_rejected() {
        let e = read_map("areas: []\n").unwrap_err();
        assert!(
            problems(&e)
                .iter()
                .any(|p| matches!(p, Error::MapWithoutAreas)),
            "{e}"
        );
    }

    #[test]
    fn not_applicable_needs_reason() {
        let m = MAP.replace(
            "    why: \"The challenge is shown locally; there is no deployment to research.\"\n",
            "",
        );
        assert!(problems(&read_map(&m).unwrap_err()).iter().any(
            |p| matches!(p, Error::AreaNotApplicableWithoutReason { name } if name == "despliegue")
        ));
    }

    #[test]
    fn research_needs_at_least_one_question() {
        let m = MAP.replace("    questions: [\"Who uses it?\"]\n", "");
        assert!(
            problems(&read_map(&m).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::AreaWithoutQuestions { name } if name == "usuarios"))
        );
        let empty = MAP.replace("[\"Who uses it?\"]", "[\" \"]");
        assert!(
            problems(&read_map(&empty).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::AreaWithoutQuestions { name } if name == "usuarios"))
        );
    }

    #[test]
    fn names_are_unique_and_lowercase() {
        let m = MAP.replace("name: blog-cliente", "name: negocio");
        assert!(
            problems(&read_map(&m).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::RepeatedArea { name, times: 2 } if name == "negocio"))
        );
        let m = MAP.replace("name: blog-cliente", "name: Blog Cliente");
        assert!(
            problems(&read_map(&m).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::InvalidAreaName { name } if name == "Blog Cliente"))
        );
    }

    #[test]
    fn map_rejects_unknown_fields() {
        let m = MAP.replace(
            "  - name: blog-cliente\n",
            "  - name: blog-cliente\n    priority: alta\n",
        );
        assert!(
            problems(&read_map(&m).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::MalformedMap { .. }))
        );
    }

    #[test]
    fn in_one_pass_only_new_or_changed_is_researched() {
        let previous = map();
        assert_eq!(
            to_research(&previous, None),
            [
                "negocio",
                "competencia",
                "usuarios",
                "notice-rules",
                "tecnologia",
                "blog-cliente"
            ]
        );
        let new = read_map(
            &MAP.replace("\"Who uses it?\"", "\"Who uses it and how much?\"")
                .replace("name: blog-cliente", "name: precios"),
        )
        .unwrap();
        // `usuarios` changed its questions, `precios` is new; the rest stay the same.
        assert_eq!(to_research(&new, Some(&previous)), ["usuarios", "precios"]);
        // An area that did not apply before and is now researched is new for the research.
        let before = read_map(&MAP.replace(
            "    decision: research\n    questions: [\"Who else",
            "    decision: not_applicable\n    why: x\n    questions: [\"Who else",
        ))
        .unwrap();
        assert_eq!(to_research(&previous, Some(&before)), ["competencia"]);
    }

    #[test]
    fn verified_is_rechecked_but_not_researched() {
        let verified = read_map(&MAP.replace(
            "    decision: research\n    questions: [\"How does RouterOS work?\"]",
            "    decision: verified\n    why: \"Already researched, and the evidence still holds.\"",
        ))
        .unwrap();
        // It does not go back on the research list, but its folder is required: it is the evidence
        // that gets checked again.
        assert!(
            to_research(&verified, None)
                .iter()
                .all(|n| n != "tecnologia")
        );
        let existing: Vec<String> = [
            "negocio",
            "competencia",
            "usuarios",
            "notice-rules",
            "blog-cliente",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (lack, extra) = coverage(&verified, &existing);
        assert_eq!(lack, ["tecnologia"]);
        // The verified area's folder is not "extra": it is the evidence that gets checked again.
        assert!(extra.is_empty(), "{extra:?}");
        // Without `why`, it is not accepted.
        let sin = MAP.replace(
            "    decision: research\n    questions: [\"How does RouterOS work?\"]",
            "    decision: verified",
        );
        assert!(
            problems(&read_map(&sin).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::VerifiedAreaWithoutReason { .. }))
        );
    }

    #[test]
    fn an_area_may_say_where_it_came_from_and_who_researches_it() {
        let m = read_map(
            "areas:\n  - name: pricing\n    decision: research\n    from: [actors, risks]\n    agent: {harness: claude, model: claude-haiku-5-5}\n    questions: [\"How much?\"]\n  - name: plain\n    decision: research\n    agent: {model: other}\n    questions: [\"x?\"]\n",
        )
        .unwrap();
        assert_eq!(m.areas[0].from, ["actors", "risks"]);
        assert_eq!(
            m.areas[0].agent.as_ref().and_then(|g| g.harness),
            Some(crate::harness::Harness::Claude)
        );
        assert_eq!(
            m.areas[1].agent.as_ref().map(|g| g.model.as_str()),
            Some("other")
        );
        // What an area does not say stays out of the YAML: an old map reads and writes as before.
        let bare = read_map(MAP).unwrap();
        assert!(!serde_saphyr::to_string(&bare).unwrap().contains("agent"));
        assert!(!serde_saphyr::to_string(&bare).unwrap().contains("from"));
    }

    #[test]
    fn a_model_or_an_origin_out_of_bounds_is_refused() {
        let bad_model = "areas:\n  - name: a\n    decision: research\n    agent: {model: \"two words\"}\n    questions: [\"x?\"]\n";
        assert!(
            problems(&read_map(bad_model).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::InvalidAreaModel { .. }))
        );
        let bad_origin = "areas:\n  - name: a\n    decision: research\n    from: [\"Not A Name\"]\n    questions: [\"x?\"]\n";
        assert!(
            problems(&read_map(bad_origin).unwrap_err())
                .iter()
                .any(|p| matches!(p, Error::InvalidAreaOrigin { .. }))
        );
    }

    const FINDINGS: &str = "# Regulation\n\n## H-1. The regulator requires prior notice before suspending\n\n**Finding.** Notice must be given before cutting.\n**Source.** https://example.test/x\n**Quote.** \u{201c}The service may be suspended, with prior notice from the operator.\u{201d}\n\n## H-2. The standard contract\n**Finding.** The brief says so.\n**Source.** `docs/brief.md`\n\n## H-3. What the manager said\n**Finding.** They cut after 30 days.\n**Source.** person: Jane Doe (representative)\n";

    #[test]
    fn reads_findings_with_each_source_kind() {
        let h = read_findings(FINDINGS).unwrap();
        assert_eq!(h.len(), 3);
        assert_eq!(
            h[0].title.to_string(),
            "The regulator requires prior notice before suspending"
        );
        assert_eq!(h[0].source, Source::Link("https://example.test/x".into()));
        assert_eq!(
            h[0].quote.as_deref(),
            Some("The service may be suspended, with prior notice from the operator.")
        );
        assert_eq!(h[1].source, Source::Path("docs/brief.md".into()));
        assert_eq!(h[1].quote, None);
        assert_eq!(
            h[2].source,
            Source::Person {
                name: "Jane Doe".into(),
                interested: false
            }
        );
        let h = read_findings(&FINDINGS.replace("(representative)", "(stakeholder)")).unwrap();
        assert_eq!(
            h[2].source,
            Source::Person {
                name: "Jane Doe".into(),
                interested: true
            }
        );
    }

    #[test]
    fn findings_are_numbered_from_1_without_gaps() {
        assert!(matches!(
            read_findings("# Nada\n").unwrap_err(),
            Error::FindingsWithoutSections
        ));
        let e = read_findings(&FINDINGS.replace("## H-2.", "## H-4.")).unwrap_err();
        assert!(matches!(e, Error::UnorderedResearchFindings { .. }), "{e}");
    }

    #[test]
    fn each_finding_has_finding_and_source() {
        let e = read_findings(&FINDINGS.replace("**Source.** `docs/brief.md`\n", "")).unwrap_err();
        assert_eq!(
            e.message(orquesta_core::Locale::En),
            "H-2 is missing **Source.**"
        );
        let e = read_findings(&FINDINGS.replace("**Finding.** They cut", "They cut")).unwrap_err();
        assert_eq!(
            e.message(orquesta_core::Locale::En),
            "H-3 is missing **Finding.**"
        );
    }

    #[test]
    fn person_does_not_admit_quote() {
        let e = read_findings(&format!("{FINDINGS}**Quote.** \"after 30 days\"\n")).unwrap_err();
        assert!(
            problems(&e)
                .iter()
                .any(|p| matches!(p, Error::PersonWithQuote { number: 3 })),
            "{e}"
        );
    }

    #[test]
    fn source_is_link_path_or_person() {
        for bad in [
            "the regulator's web page",
            "/etc/passwd",
            "../other/x.md",
            "person: Juan",
            "person: Juan (manager)",
            "persona:  (stakeholder)",
        ] {
            let e = read_findings(&FINDINGS.replace("`docs/brief.md`", bad)).unwrap_err();
            assert!(
                problems(&e).iter().any(
                    |p| matches!(p, Error::InvalidSource { number: 2, value } if value == bad)
                ),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn quote_cannot_be_empty() {
        let e = read_findings(&FINDINGS.replace(
            "**Source.** `docs/brief.md`\n",
            "**Source.** `docs/brief.md`\n**Quote.** \"\"\n",
        ))
        .unwrap_err();
        assert!(
            problems(&e)
                .iter()
                .any(|p| matches!(p, Error::EmptyQuote { number: 2 })),
            "{e}"
        );
    }

    #[test]
    fn quote_appears_regardless_of_spaces_breaks_quotes_or_case() {
        let source = "If the user does not pay, the  service\nmay be SUSPENDED, \u{201c}prior notice\u{201d} of the\u{a0}operator.";
        assert!(appears(
            "the service may be suspended, \"prior notice\" of the operator.",
            source
        ));
        assert!(appears("  The Service\tmay be suspended", source));
        assert!(appears("user does not pay", "The user does not pay"));
        assert!(appears("the \u{2018}notice\u{2019}", "the 'notice'"));
        assert!(!appears("the service will be suspended", source));
        // An empty quote proves nothing.
        assert!(!appears("  ", source));
    }

    #[test]
    fn quote_appears_even_if_conversion_changes_markup() {
        let source = "The **service** may be [suspended](https://example.test/norm), prior notice of the operator.";
        // The researcher copied it from another render: without bold, without the link target, and with
        // another dash.
        assert!(appears(
            "the service may be suspended — prior notice of the operator",
            source
        ));
        // The punctuation does not have to match either.
        assert!(appears(
            "The service may be suspended prior notice of the operator",
            source
        ));
        // An HTML tag or an entity does not change the words.
        assert!(appears("the notice", "the <strong>notice</strong>"));
        assert!(appears("A & B", "A &amp; B"));
        assert!(appears("cost 5", "cost &#53;"));
        // Still rejects a paraphrase.
        assert!(!appears("the service will be suspended", source));
        assert!(!appears("the service may be cut off", source));
    }

    #[test]
    fn prompt_examples_comply_with_what_orquesta_checks() {
        // They go in the prompt of whoever builds the map and of the researcher: if they stopped
        // complying, the agent would copy a shape that orquesta then rejects.
        let m = read_map(MAP_EXAMPLE).unwrap();
        assert!(!m.areas.is_empty(), "the example shows own areas");
        assert!(
            m.areas
                .iter()
                .any(|a| a.decision == Decision::NotApplicable)
        );
        let h = read_findings(FINDINGS_SHAPE).unwrap();
        assert!(matches!(h[0].source, Source::Link(_)) && h[0].quote.is_some());
        assert!(h.iter().any(|x| matches!(x.source, Source::Person { .. })));
    }

    #[test]
    fn coverage_names_areas_without_dir_and_extra_dirs() {
        let existing: Vec<String> = [
            "negocio",
            "usuarios",
            "notice-rules",
            "tecnologia",
            "blog-cliente",
            "viejo",
            "despliegue",
        ]
        .map(String::from)
        .into();
        // `despliegue` does not apply: its folder is extra, just like that of an area that left the map.
        assert_eq!(
            coverage(&map(), &existing),
            (
                vec!["competencia".to_string()],
                vec!["viejo".to_string(), "despliegue".to_string()]
            )
        );
        let all: Vec<String> = to_research(&map(), None);
        assert_eq!(coverage(&map(), &all), (vec![], vec![]));
    }
}
