use super::inherited::load_inherited;
use crate::R;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_core::paths::{Project, YAML_QUESTIONS};
use orquesta_domain::decisions::{Decision, Level, Mark, Question, questions_from_text};
use std::path::Path;

pub fn read_questions(step_dir: &Path) -> R<Vec<Question>> {
    let p = step_dir.join(YAML_QUESTIONS);
    // The agent writes it in its mounted folder: without following symlinks.
    let Some(text) = agent::read_text(step_dir, YAML_QUESTIONS, agent::CAP).if_exists()? else {
        return Ok(Vec::new());
    };
    Ok(questions_from_text(&text, &p)?)
}

pub fn load(root: &Path, id: &JobId) -> R<Vec<Decision>> {
    Ok(crate::store::read(&Project::new(root).job(id))?.decisions)
}

/// Tests only: saves while taking the data lock.
#[cfg(test)]
pub(crate) fn save(owner: &orquesta_core::Owner, root: &Path, id: &JobId, d: &[Decision]) -> R<()> {
    crate::job::persistence::with_section(owner, root, id, |s| Ok(s.save_decisions(d)?))
}

/// The questions of `id` as its rules see them: its own and all those of its transitive origins
/// (`<trabajo>/Q-n`), each with the level that `id` declared (`Free` if it declared none), and the
/// owning job's mark and decision. If the owning job has it open and `id` chose an assumption, that
/// assumption is shown. Read only: what it writes still uses `load`.
pub fn current(root: &Path, id: &JobId) -> R<Vec<Decision>> {
    let mut out = load(root, id)?;
    let declared = load_inherited(root, id)?;
    for (r, o) in crate::links::origins(root, id)? {
        for mut d in load(&r, &crate::job::verify_id(&o)?)? {
            let hid = format!("{o}/{}", d.id);
            let h = declared.iter().find(|h| h.id == hid);
            d.level = h.map_or(Level::Free, |h| h.level);
            d.step = h.map_or_else(String::new, |h| h.step.clone());
            if let Some(h) = h {
                d.depends = h.depends.clone();
                if let (Mark::Open, Some(s)) = (&d.mark, &h.assumption) {
                    d.mark = Mark::Assumption;
                    d.decision = Some(s.clone());
                }
            }
            d.id = hid;
            out.push(d);
        }
    }
    Ok(out)
}
