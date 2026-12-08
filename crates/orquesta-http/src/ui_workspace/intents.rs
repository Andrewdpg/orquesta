//! The intents of a project: the list the home page draws its chips from.

use crate::error::Error;
use orquesta_presentation::view;

use super::Answer;
use super::projects::project;

/// Every intent template of project `pid`, the invalid ones with their reason. It reads only.
pub(super) fn list(pid: &str, locale: orquesta_core::Locale) -> Answer {
    let root = match project(pid) {
        Ok(r) => r,
        Err(r) => return r,
    };
    match view::intents::of(&root, locale) {
        Ok(v) => Answer::json(v),
        Err(e) => Answer::from(Error::from(e)),
    }
}
