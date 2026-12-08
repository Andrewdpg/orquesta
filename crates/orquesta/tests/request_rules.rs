//! The rules of a request are validated by the case, so the CLI rejects the same thing as the UI and
//! with the same text. Before, an empty reason in `reject` passed the CLI and only the UI halted it.

mod common;
use common::*;

#[test]
fn reject_without_reason_fails_with_the_ui_text() {
    let d = build();
    let o = orquesta(d.path(), &["reject", "t1", "   "], false);
    assert!(
        !o.status.success(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("to reject, a reason is needed"),
        "stderr: {err}"
    );
}

/// Parity with the UI: the case rejects an empty task, with the same error that HTTP receives
/// (`actions::tests::invalid_task_fails_with_case_error`).
#[test]
fn empty_task_fails_with_case_error() {
    let d = build();
    let o = orquesta(
        d.path(),
        &[
            "new",
            "t-vacia",
            "--harness",
            "claude",
            "--model",
            "m",
            "   ",
        ],
        false,
    );
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    let case_error = orquesta_engine::cases::Error::EmptyTask.message(orquesta_core::Locale::En);
    assert!(err.contains(&case_error), "stderr: {err}");
}
