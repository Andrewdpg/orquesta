//! A halted origin stops its follower from being approved.

mod common;
use common::*;

/// `o1` ran and is approved; the follower `c1` is proposed and linked to it.
fn origin_and_follower(p: &std::path::Path) {
    repo(p, ".orquesta/\n");
    ok(&orquesta(
        p,
        &[
            "new",
            "o1",
            "--harness",
            "claude",
            "--model",
            "m",
            "PRODUCE",
        ],
        false,
    ));
    ok(&orquesta(p, &["approve", "o1"], false));
    propose(p, "c1", COMBINATION);
    ok(&orquesta(p, &["link", "c1", "--part-of", "o1"], false));
}

fn set_origin_stage(p: &std::path::Path, from: &str, to: &str) {
    let dir = job_dir(p, "o1");
    let t = job_yaml(&dir);
    assert!(t.contains(from), "{t}");
    write_job_yaml(&dir, &t.replace(from, to));
}

#[test]
fn a_halted_origin_blocks_approving_the_follower_until_it_is_resolved() {
    let d = build();
    let p = d.path();
    origin_and_follower(p);
    set_origin_stage(p, "stage: approved", "stage: halted");

    let err = failure(&orquesta(p, &["approve", "c1"], false), 64);
    assert!(
        err.contains("`c1`") && err.contains("o1") && err.contains("halted"),
        "{err}"
    );
    assert!(
        job_yaml(&job_dir(p, "c1")).contains("stage: proposal"),
        "the follower stays proposed"
    );

    set_origin_stage(p, "stage: halted", "stage: approved");
    ok(&orquesta(p, &["approve", "c1"], false));
}

#[test]
fn a_direct_job_does_not_start_from_a_halted_origin() {
    let d = build();
    let p = d.path();
    origin_and_follower(p);
    set_origin_stage(p, "stage: approved", "stage: halted");

    let err = failure(
        &orquesta(
            p,
            &[
                "new",
                "c2",
                "--harness",
                "claude",
                "--model",
                "m",
                "--part-of",
                "o1",
                "--confirm-shared-tree",
                "GO",
            ],
            false,
        ),
        64,
    );
    assert!(err.contains("halted"), "{err}");
    assert!(!job_dir(p, "c2").exists(), "nothing is left behind");
}
