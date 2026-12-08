//! Blocks of question ids reserved per step: parallel steps read the same "next free id" from their
//! prompts, so each one gets its own range and cites ids the UI will show.

use crate::R;
use orquesta_core::JobId;
use orquesta_domain::decisions::id_number;
use std::collections::BTreeMap;
use std::path::Path;

/// Ids reserved for each step that can ask questions. Unused ones stay as gaps in the numbering.
pub(crate) const ID_BLOCK: u32 = 10;

/// The first free number after every decision and every reserved block.
pub(super) fn first_free(
    taken: impl Iterator<Item = u32>,
    reserved: &BTreeMap<String, u32>,
) -> u32 {
    let blocks = reserved.values().map(|first| first + ID_BLOCK - 1);
    taken.chain(blocks).max().unwrap_or(0) + 1
}

/// Reserves the step's block of ids if it has none yet (idempotent: a rerun keeps its ids).
pub(crate) fn reserve_block(
    owner: &orquesta_core::Owner,
    root: &Path,
    id: &JobId,
    step: &str,
) -> R<()> {
    crate::job::persistence::with_section(owner, root, id, |s| {
        s.with_state(|st| {
            if !st.reserved_ids.contains_key(step) {
                let taken = st.decisions.iter().filter_map(|d| id_number(&d.id));
                let first = first_free(taken, &st.reserved_ids);
                st.reserved_ids.insert(step.to_string(), first);
            }
        });
        Ok(())
    })
}

/// The step's reserved ids, first and last, if it has a block.
pub(crate) fn block_of(root: &Path, id: &JobId, step: &str) -> R<Option<(u32, u32)>> {
    let st = crate::store::read(&orquesta_core::paths::Project::new(root).job(id))?;
    Ok(st
        .reserved_ids
        .get(step)
        .map(|first| (*first, first + ID_BLOCK - 1)))
}
