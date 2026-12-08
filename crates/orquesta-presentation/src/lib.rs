#![cfg_attr(
    test,
    expect(
        clippy::too_many_lines,
        clippy::disallowed_methods,
        reason = "the 80-line limit is for production code; a scenario test reads top to bottom; tests build the disk by hand"
    )
)]
//! The views and text that the CLI and the UI consume. It depends on the engine and the domain,
//! never on `orquesta-http` or the binary.

pub mod cli_text;
pub mod view;
