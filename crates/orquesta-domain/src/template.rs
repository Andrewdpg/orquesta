//! Deliverable templates: declarative validation of the structure of a markdown file.
//!
//! Each template defines the required sections (`## `) and, through HTML comments,
//! the explanation of what goes in each section and the required ID prefixes (e.g.: `ids: RF`).

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateSection {
    pub title: String,
    pub explanation: Option<String>,
    pub prefix_ids: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub sections: Vec<TemplateSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "domain.template")]
pub enum TemplateError {
    #[error("the template has no section (`##`)")]
    #[es("la plantilla no tiene ninguna sección (##)")]
    #[kind(Invalid)]
    WithoutSections,
    #[error("section `## {0}` is duplicated in the template")]
    #[es("sección `## {0}` duplicada en la plantilla")]
    #[kind(Invalid)]
    DuplicateSection(String),
}

/// What a deliverable lacks to meet its template.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "domain.shape")]
pub enum ShapeProblem {
    #[error("invalid template: {cause}")]
    #[es("plantilla inválida: {cause}")]
    #[kind(wrap)]
    InvalidTemplate { cause: TemplateError },
    #[error("section `## {title}` is missing")]
    #[es("falta la sección `## {title}`")]
    #[kind(Invalid)]
    MissingSection { title: String },
    #[error("section `## {title}` is empty")]
    #[es("la sección `## {title}` está vacía")]
    #[kind(Invalid)]
    EmptySection { title: String },
    #[error("section `## {title}` has no id with prefix `{prefix}`")]
    #[es("la sección `## {title}` no contiene ningún id con prefijo `{prefix}`")]
    #[kind(Invalid)]
    MissingIds { title: String, prefix: String },
}

/// Extracts the ID prefix if the comment includes `ids: <prefix>`.
fn extract_prefix_ids(comment: &str) -> Option<String> {
    let i = comment.find("ids:")?;
    let rest = &comment[i + 4..];
    let prefix = rest
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-');
    if prefix.is_empty() {
        None
    } else {
        Some(prefix.to_string())
    }
}

/// Removes HTML comments `<!-- ... -->` from a text.
fn clean_comments(text: &str) -> String {
    let mut output = String::new();
    let mut remaining = text;
    while let Some(start) = remaining.find("<!--") {
        output.push_str(&remaining[..start]);
        if let Some(end) = remaining[start..].find("-->") {
            remaining = &remaining[start + end + 3..];
        } else {
            // Unclosed comment
            remaining = "";
            break;
        }
    }
    output.push_str(remaining);
    output
}

/// Parses a markdown template, extracting the `## ` sections and their explanatory comments.
pub fn parse_template(markdown: &str) -> Result<Template, TemplateError> {
    let mut sections = Vec::new();
    let mut vistas = BTreeSet::new();

    let mut current_section: Option<(String, String)> = None;

    for line in markdown.lines() {
        let trim = line.trim();
        if trim.starts_with("## ") && !trim.starts_with("### ") {
            let title = trim[3..].trim().to_string();
            if let Some((prev_title, prev_body)) = current_section.take() {
                let explanation = extract_comment(&prev_body);
                let prefix_ids = explanation.as_deref().and_then(extract_prefix_ids);
                sections.push(TemplateSection {
                    title: prev_title,
                    explanation,
                    prefix_ids,
                });
            }
            if !vistas.insert(title.clone()) {
                return Err(TemplateError::DuplicateSection(title));
            }
            current_section = Some((title, String::new()));
        } else if let Some((_, body)) = &mut current_section {
            body.push_str(line);
            body.push('\n');
        }
    }

    if let Some((prev_title, prev_body)) = current_section {
        let explanation = extract_comment(&prev_body);
        let prefix_ids = explanation.as_deref().and_then(extract_prefix_ids);
        sections.push(TemplateSection {
            title: prev_title,
            explanation,
            prefix_ids,
        });
    }

    if sections.is_empty() {
        return Err(TemplateError::WithoutSections);
    }

    Ok(Template { sections })
}

/// Extracts the first `<!-- ... -->` comment inside a markdown fragment.
fn extract_comment(text: &str) -> Option<String> {
    let start = text.find("<!--")?;
    let end = text[start..].find("-->")?;
    let interior = &text[start + 4..start + end];
    Some(interior.trim().to_string())
}

/// Checks whether a text fragment contains identifiers with the given prefix (e.g.: `RF-01`, `RF1`).
fn contains_id(text: &str, prefix: &str) -> bool {
    for word in text.split(|c: char| c.is_whitespace() || ",;:()[]`*\"'".contains(c)) {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-');
        if let Some(rest) = word.strip_prefix(prefix)
            && (rest.starts_with('-')
                || rest.starts_with('_')
                || rest.chars().all(|c| c.is_ascii_digit()))
            && rest.chars().any(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// Parses a markdown deliverable, extracting the content under each `## ` section.
fn parse_deliverable(markdown: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut current_section: Option<(String, String)> = None;

    for line in markdown.lines() {
        let trim = line.trim();
        if trim.starts_with("## ") && !trim.starts_with("### ") {
            let title = trim[3..].trim().to_string();
            if let Some((prev_title, prev_body)) = current_section.take() {
                map.insert(prev_title, prev_body);
            }
            current_section = Some((title, String::new()));
        } else if let Some((_, body)) = &mut current_section {
            body.push_str(line);
            body.push('\n');
        }
    }

    if let Some((prev_title, prev_body)) = current_section {
        map.insert(prev_title, prev_body);
    }

    map
}

/// Verifies that `deliverable_md` meets the sections, non-empty content and ID prefixes
/// defined in `template_md`.
pub fn verify_shape(template_md: &str, deliverable_md: &str) -> Result<(), Vec<ShapeProblem>> {
    let template = match parse_template(template_md) {
        Ok(p) => p,
        Err(cause) => return Err(vec![ShapeProblem::InvalidTemplate { cause }]),
    };

    let deliverable_sections = parse_deliverable(deliverable_md);
    let mut errors = Vec::new();

    for expected in &template.sections {
        // Find the section, ignoring case differences in the title
        let found = deliverable_sections
            .iter()
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(expected.title.trim()));

        match found {
            None => {
                errors.push(ShapeProblem::MissingSection {
                    title: expected.title.clone(),
                });
            }
            Some((_, body)) => {
                let without_comments = clean_comments(body);
                if without_comments.trim().is_empty() {
                    errors.push(ShapeProblem::EmptySection {
                        title: expected.title.clone(),
                    });
                } else if let Some(prefix) = &expected.prefix_ids
                    && !contains_id(&without_comments, prefix)
                {
                    errors.push(ShapeProblem::MissingIds {
                        title: expected.title.clone(),
                        prefix: prefix.clone(),
                    });
                }
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orquesta_core::Locale;

    fn es(problems: &[ShapeProblem]) -> Vec<String> {
        problems.iter().map(|p| p.message(Locale::En)).collect()
    }

    const TEMPLATE_OK: &str = r#"# Documento
## Contexto
<!-- Explain what problem it solves -->

## Requisitos funcionales
<!-- Each requirement must be verifiable. ids: RF -->

## Requisitos no funcionales
<!-- Performance and security constraints. ids: RNF -->
"#;

    #[test]
    fn parse_template_extracts_sections_and_prefixes() {
        let p = parse_template(TEMPLATE_OK).unwrap();
        assert_eq!(p.sections.len(), 3);
        assert_eq!(p.sections[0].title, "Contexto");
        assert_eq!(p.sections[0].prefix_ids, None);
        assert_eq!(p.sections[1].title, "Requisitos funcionales");
        assert_eq!(p.sections[1].prefix_ids, Some("RF".into()));
        assert_eq!(p.sections[2].title, "Requisitos no funcionales");
        assert_eq!(p.sections[2].prefix_ids, Some("RNF".into()));
    }

    #[test]
    fn template_without_sections_is_error() {
        assert_eq!(
            parse_template("# Only title\nNo H2 sections\n"),
            Err(TemplateError::WithoutSections)
        );
    }

    #[test]
    fn template_with_duplicate_sections_is_error() {
        let md = "## Section A\nText\n## Section A\nOther text\n";
        assert_eq!(
            parse_template(md),
            Err(TemplateError::DuplicateSection("Section A".into()))
        );
    }

    #[test]
    fn valid_deliverable_passes_verification() {
        let deliverable = r#"# My Deliverable
## Contexto
This module handles data sync between agents.

## Requisitos funcionales
- RF-01: The agent must emit structured events.
- RF-02: The gate must validate the events.

## Requisitos no funcionales
- RNF-1: Latency under 100ms.
"#;
        assert_eq!(verify_shape(TEMPLATE_OK, deliverable), Ok(()));
    }

    #[test]
    fn deliverable_with_missing_section_fails() {
        let deliverable = r#"
## Contexto
Some text.

## Requisitos funcionales
- RF-01: The agent emits events.
"#;
        let err = verify_shape(TEMPLATE_OK, deliverable).unwrap_err();
        assert_eq!(
            es(&err),
            vec!["section `## Requisitos no funcionales` is missing"]
        );
    }

    #[test]
    fn deliverable_with_empty_section_fails() {
        let deliverable = r#"
## Contexto
Some text.

## Requisitos funcionales
<!-- comment left unfinished -->

## Requisitos no funcionales
- RNF-01: High performance.
"#;
        let err = verify_shape(TEMPLATE_OK, deliverable).unwrap_err();
        assert_eq!(
            es(&err),
            vec!["section `## Requisitos funcionales` is empty"]
        );
    }

    #[test]
    fn deliverable_without_required_ids_fails() {
        let deliverable = r#"
## Contexto
Some text.

## Requisitos funcionales
I wrote requirements but forgot the formal identifiers.

## Requisitos no funcionales
- RNF-01: High performance.
"#;
        let err = verify_shape(TEMPLATE_OK, deliverable).unwrap_err();
        assert_eq!(
            es(&err),
            vec!["section `## Requisitos funcionales` has no id with prefix `RF`"]
        );
        assert_eq!(
            err[0].message(Locale::En),
            "section `## Requisitos funcionales` has no id with prefix `RF`"
        );
    }
}
