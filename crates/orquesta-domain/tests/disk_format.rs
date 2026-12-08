//! Freezes the on-disk format of decisions and of the plan: a format change must be intentional.
//! There is no compatibility with old formats (a project decision, 2026-11-19): if the format
//! changes on purpose, the fixtures are updated.

use orquesta_domain::combination::RawCombination;
use orquesta_domain::decisions::Decision;

const DECISIONS: &str = include_str!("format/decisions.yaml");
const DECISIONS_EXPECTED: &str = include_str!("format/decisions.expected.yaml");
const COMBINATION: &str = include_str!("format/combination.yaml");
const COMBINATION_EXPECTED: &str = include_str!("format/combination.expected.yaml");

/// Reads the fixture and writes it back: what comes out is what the code stores today.
fn round_trip<T>(input: &str) -> String
where
    T: serde::de::DeserializeOwned + serde::Serialize,
{
    let value: T = serde_saphyr::from_str(input).expect("the input fixture must be readable");
    serde_saphyr::to_string(&value).expect("the value must be writable again")
}

fn assert_keys(written: &str, keys: &[&str]) {
    for key in keys {
        assert!(
            written.contains(key),
            "missing key `{key}` in the written YAML: if it was renamed on purpose, update the fixtures\n{written}"
        );
    }
}

fn assert_values(written: &str, values: &[&str]) {
    for value in values {
        assert!(
            written
                .lines()
                .any(|l| l.trim().trim_start_matches("- ") == *value),
            "missing line `{value}` in the written YAML\n{written}"
        );
    }
}

#[test]
fn decisions_keep_their_format_on_disk() {
    let written = round_trip::<Vec<Decision>>(DECISIONS);
    assert_eq!(
        written, DECISIONS_EXPECTED,
        "the format of decisions.yaml changed"
    );
    assert_keys(
        &written,
        &[
            "id:",
            "question:",
            "level:",
            "options:",
            "depends:",
            "is_discovered:",
            "answers:",
            "step:",
            "mark:",
            "decision:",
            "why:",
            "by:",
            "unix:",
            "fix_pending_unix:",
            "continue_pending_unix:",
            "history:",
        ],
    );
    assert_values(
        &written,
        &[
            "mark: open",
            "mark: assumption",
            "mark: answered",
            "mark: delegated",
            "mark: researched",
            "level: short",
            "level: partial",
            "level: free",
        ],
    );
}

#[test]
fn combination_keeps_its_format_on_disk() {
    let written = round_trip::<RawCombination>(COMBINATION);
    assert_eq!(
        written, COMBINATION_EXPECTED,
        "the format of combination.yaml changed"
    );
    assert_keys(
        &written,
        &[
            "steps:",
            "name:",
            "role:",
            "harness:",
            "model:",
            "session:",
            "task:",
            "depends_on:",
            "writes:",
            "produces:",
            "context:",
            "focus:",
            "decision:",
            "freezes:",
            "before:",
            "after:",
            "command:",
            "wait:",
            "code:",
            "shape:",
            "instrument:",
            "measures:",
            "experiment:",
            "mutation:",
            "divergence:",
            "map_divergence:",
            "proposes_structure:",
            "structure:",
            "deliverable:",
            "proposes_map:",
            "researches:",
            "approves:",
        ],
    );
    assert_values(
        &written,
        &[
            "harness: claude",
            "harness: opencode",
            "harness: agy",
            "session: new",
            "session: author",
            "shape: review",
            "shape: answer",
            "wait: pass",
            "wait: failure",
            "code: 2",
        ],
    );
}
