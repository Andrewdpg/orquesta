//! The space of a run that writes to the whole project (review 11, step 9): the agent works on a
//! copy, and only what passes validation reaches the person's tree.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;

/// Review 11, step 9 (red before): with the folder missing at mount time, an author with the whole
/// project wrote another step's output (here, a research) into the person's tree.
#[test]
fn author_does_not_write_another_step_output_even_if_missing() {
    let d = build();
    let p = d.path();
    ok(&orquesta(
        p,
        &[
            "new",
            "e1",
            "--harness",
            "claude",
            "--model",
            "m",
            "WRITE_FOREIGN_OUTPUT and PRODUCE",
        ],
        false,
    ));
    assert!(p.join("docs/x.md").is_file(), "its own output arrives");
    assert!(
        !p.join(".orquesta-research").exists(),
        "another step's output does not arrive"
    );
}

/// A symlink pointing outside the project makes the step fail and does not reach the person's tree.
#[test]
fn a_link_to_outside_does_not_arrive_and_the_step_fails() {
    let d = build();
    let p = d.path();
    let o = orquesta(
        p,
        &[
            "new",
            "e2",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE and ENLACE_AFUERA",
        ],
        false,
    );
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("outside the project"), "{err}");
    assert!(std::fs::symlink_metadata(p.join("x")).is_err());
    assert!(
        !p.join("docs/x.md").exists(),
        "nothing from the step arrives"
    );
}
