//! `orquesta edit`: the plan lives in the app's state, not in a project file, so it is edited with a
//! command (review 11, step 5).
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

mod common;
use common::*;
use std::fs;

const PLAN: &str = "steps:\n  - {name: author, harness: claude, model: m, session: new, task: OLD_TASK, writes: [docs/]}\n  - {name: audit, harness: claude, model: m, session: new, task: revisar, shape: review, writes: [.orquesta-review/revisar/]}\n";

#[test]
fn editing_with_the_editor_changes_draft_and_leaves_proposal_to_approve() {
    let d = build();
    let p = d.path();
    propose(p, "e1", PLAN);
    let o = orquesta_vars(
        p,
        &["edit", "e1"],
        &[("VISUAL", ""), ("EDITOR", "sed -i s/OLD_TASK/NEW_TASK/")],
    );
    ok(&o);
    let dir = job_dir(p, "e1");
    assert!(plan_yaml(&dir, "combination.yaml").contains("NEW_TASK"));
    assert!(plan_yaml(&dir, "combination.proposed.yaml").contains("NEW_TASK"));
    assert!(job_yaml(&dir).contains("stage: proposal"));
}

#[test]
fn editing_with_file_replaces_plan_and_no_changes_touches_nothing() {
    let d = build();
    let p = d.path();
    propose(p, "e2", PLAN);
    let dir = job_dir(p, "e2");
    let before = fs::read(dir.join("state.json")).unwrap();
    // `true` does not touch the file: there are no changes to save.
    ok(&orquesta_vars(
        p,
        &["edit", "e2"],
        &[("VISUAL", ""), ("EDITOR", "true")],
    ));
    assert_eq!(fs::read(dir.join("state.json")).unwrap(), before);

    fs::write(p.join("otro.yaml"), PLAN.replace("OLD_TASK", "FROM_FILE")).unwrap();
    ok(&orquesta(p, &["edit", "e2", "@otro.yaml"], false));
    assert!(plan_yaml(&dir, "combination.yaml").contains("FROM_FILE"));
}
