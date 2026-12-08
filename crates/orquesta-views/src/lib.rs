//! The views over the state of the jobs: the rows, what is waiting on the person, and the
//! activity of the agents. They read; they change nothing.
#![cfg_attr(
    test,
    expect(clippy::disallowed_methods, reason = "tests set up the disk by hand")
)]
pub mod activity;
pub mod pending;
pub mod rows;
