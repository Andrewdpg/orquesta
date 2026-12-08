//! The job cycle: create, review, fix, follow up, approve and run.

use crate::cli::Open;
use crate::error::{Output, R};
use orquesta_engine::job::{self};

use orquesta_core::{Discard, Discardable};
use orquesta_engine::cases;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;

pub fn open(root: &Path, a: Open) -> R<Output> {
    let id = job::verify_id(&a.job)?;
    let state = cases::Open { job: id }
        .execute(root, &orquesta_env::origin::Origin::cli())?
        .status();
    Ok(Output::with_code(state.discard(Discard::Accessory).map_or(
        1,
        |s| {
            // Why: a process killed by a signal has no code; the shell convention is 128 + signal.
            s.code()
                .or_else(|| s.signal().map(|n| 128 + n))
                .unwrap_or(1)
        },
    )))
}
