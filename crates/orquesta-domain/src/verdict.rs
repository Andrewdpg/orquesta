//! `orquesta verdict <ruta>`: the check that turns a judge's ruling into a gate that blocks. Exits
//! with 0 if the verdict is `approved`; with 1 if it is `rechazado`, if it is missing, or if it is
//! malformed. The reasons go to the output, to return them to the author.

use orquesta_core::Locale;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Condition {
    Approved,
    Rejected,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Verdict {
    verdict: Condition,
    #[serde(default)]
    reasons: Vec<String>,
}

/// Returns (exit code, text to show).
pub fn evaluate(text: Option<&str>, locale: Locale) -> (i32, String) {
    let Some(text) = text else {
        return (
            1,
            locale.pick(
                "there is no verdict: the judge did not write its file".into(),
                "no hay veredicto: el juez no escribió su archivo".into(),
            ),
        );
    };
    match serde_saphyr::from_str::<Verdict>(text) {
        Ok(Verdict {
            verdict: Condition::Approved,
            ..
        }) => (0, locale.pick("approved", "aprobado").into()),
        Ok(Verdict {
            verdict: Condition::Rejected,
            reasons,
        }) => {
            let list = if reasons.is_empty() {
                locale.pick("  (no reasons)", "  (sin motivos)").to_string()
            } else {
                reasons
                    .iter()
                    .map(|m| format!("  - {m}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            (
                1,
                format!("{}\n{list}", locale.pick("rejected:", "rechazado:")),
            )
        }
        Err(e) => (
            1,
            format!(
                "{}: {}",
                locale.pick("malformed verdict", "veredicto mal formado"),
                e.to_string().lines().next().unwrap_or("")
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_passes_and_rejected_fails_with_reasons() {
        assert_eq!(evaluate(Some("verdict: approved\n"), Locale::En).0, 0);
        let (c, t) = evaluate(
            Some("verdict: rejected\nreasons:\n  - RF-3 is not in the brief\n"),
            Locale::En,
        );
        assert_eq!(c, 1);
        assert!(t.contains("RF-3 is not in the brief"));
    }

    #[test]
    fn missing_or_malformed_fails_closed() {
        assert_eq!(evaluate(None, Locale::En).0, 1);
        assert_eq!(evaluate(Some("verdict: maybe\n"), Locale::En).0, 1);
        assert_eq!(evaluate(Some("approved: yes\n"), Locale::En).0, 1);
    }
}
