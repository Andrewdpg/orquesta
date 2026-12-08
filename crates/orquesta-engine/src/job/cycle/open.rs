use super::super::read::{load, require};
use super::common::author_mounts;
use crate::R;
use orquesta_core::JobId;
use orquesta_domain::verb::Verb;
use orquesta_env::harness;
use orquesta_env::origin::Origin;
use std::path::Path;
use std::process::Command;

/// The author's interactive session, to talk with them before review or after a fix.
pub fn open(root: &Path, id: &JobId, origin: &Origin) -> R<Command> {
    let t = load(root, id)?;
    require(Verb::Open, &t, id)?;
    if t.author_session.is_empty() {
        return Err(crate::job::cycle::error::Error::NoAuthorSession { id: id.to_string() }.into());
    }
    // The session lives in the container's volume, not on the host.
    Ok(harness::interactive_command(
        t.harness,
        root,
        &t.author_session,
        &author_mounts(root, id)?,
        origin,
    )?)
}
