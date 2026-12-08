use super::super::lock::take_in_progress;
use super::super::persistence::modify;
use crate::job::Operation;
use orquesta_core::JobId;
use orquesta_core::time::now_unix;
use orquesta_domain::job::Job;

use super::super::persistence::require_job;
use crate::R;
use orquesta_env::origin::Origin;
use std::path::Path;

/// What every creation with origins records: where it starts and since when it is up to date.
/// What is already approved in the origins is taken at creation: otherwise the first change would
/// arrive as "new" instead of a diff, and an already approved origin would count as news.
pub(crate) fn link(
    root: &Path,
    id: &JobId,
    t: &mut Job,
    part_of: &[orquesta_domain::links::Origin],
) -> R<()> {
    t.part_of = part_of.to_vec();
    t.up_to_date_unix = now_unix();
    for o in &mut t.part_of {
        crate::links::take_from_origin(root, id, o, t.up_to_date_unix)?;
    }
    Ok(())
}

/// Hooks origins onto a job that already exists, as if it had started from them. The ones already
/// linked are not touched: retaking their snapshot would absorb changes it has not seen yet. With
/// `keep_base` the person asks for exactly that ("keep as is"): the already linked ones among
/// `added` take the origin's current approval as seen, so the job stops showing its base as out of
/// date without running anything.
/// `up_to_date_unix` does not move either, for the same reason as with the questions.
pub fn link_existing(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    added: &[orquesta_domain::links::Origin],
    keep_base: bool,
    origin: &Origin,
) -> R<()> {
    require_job(root, id)?;
    let _lock = take_in_progress(owner, root, id, Operation::Link, origin)?;
    modify(owner, root, id, |t| {
        let from = now_unix();
        if keep_base {
            for o in t
                .part_of
                .iter_mut()
                .filter(|x| added.iter().any(|o| x.root == o.root && x.job == o.job))
            {
                crate::links::take_from_origin(root, id, o, from)?;
            }
        }
        let added: Vec<_> = added
            .iter()
            .filter(|o| !t.part_of.iter().any(|x| x.root == o.root && x.job == o.job))
            .cloned()
            .collect();
        let all: Vec<_> = t.part_of.iter().chain(&added).cloned().collect();
        crate::links::validate_acyclic(root, id, &all)?;
        for mut o in added {
            crate::links::take_from_origin(root, id, &mut o, from)?;
            t.part_of.push(o);
        }
        Ok(())
    })?;
    Ok(())
}
