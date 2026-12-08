use super::{current_author_session, reapprove_progress};
use crate::job::persistence::Section;
use orquesta_domain::combination::Combination;
use orquesta_domain::job::Job;

/// Re-approving is not starting over: the progress keeps what was done with the same declaration,
/// the cursor stays at the first missing step, and the author's session only continues if its step
/// does not run again. There is no need to read the previous approved one: each finished node stores
/// its fingerprint.
pub(super) fn compute_reapproval(s: &Section, c: &Combination, t: &mut Job) {
    let current = reapprove_progress(s, c);
    t.ready();
    if !current_author_session(c, &current) {
        t.author_session.clear();
    }
}
