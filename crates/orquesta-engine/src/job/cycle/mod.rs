//! A job's lifecycle: one file per verb. The step builders and the pieces that several verbs share
//! live in `common`.

pub(super) mod error;

mod approve;
mod archive;
mod cap;
mod close;
pub(super) mod common;
mod fix;
mod link;
mod new;
mod open;
mod reopen;
mod resume;
mod review;
mod up_to_date;

pub use approve::approve;
pub use archive::archive;
pub(crate) use archive::archive_under;
pub(crate) use cap::{set_agent, set_max_cost, validate_max_cost};
pub use close::close;
pub(crate) use common::normalize_context;
pub use fix::fix;
pub(crate) use link::link;
pub use link::link_existing;
pub use new::{NewRequest, new};
pub use open::open;
pub use reopen::reopen;
#[cfg(test)]
pub(crate) use reopen::reopen_under_decisions;
pub(crate) use reopen::{reopen_under_decisions_in, reopen_with};
pub use resume::follow_up;
pub use review::review;
pub use up_to_date::catch_up;
