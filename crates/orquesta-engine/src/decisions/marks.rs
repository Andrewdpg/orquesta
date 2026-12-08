use super::persistence::load;
use crate::R;
use orquesta_core::JobId;
use orquesta_core::file::agent;
use orquesta_domain::decisions::{Mark, mark_ids};
use std::collections::BTreeMap;
use std::path::Path;

pub fn marks(root: &Path, job: &str) -> R<BTreeMap<String, Vec<(String, usize)>>> {
    marks_by(root, job, |t| (t == job).then(String::new))
}

/// The marks of the files of `id` with the key their rules see them by: `Q-n` for the own ones and
/// `<owner>/Q-n` for the inherited ones. An inherited one is marked in the files of `id` with the
/// owner's id, so it is searched for here and not in the owner's project.
pub fn current_marks(root: &Path, id: &str) -> R<BTreeMap<String, Vec<(String, usize)>>> {
    let owners: Vec<String> = crate::links::origins(root, id)?
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    marks_by(root, id, |t| {
        if t == id {
            Some(String::new())
        } else {
            owners.iter().any(|d| d == t).then(|| format!("{t}/"))
        }
    })
}

/// `prefix` says whether a job's mark counts and what goes before its `Q-n` in the key.
fn marks_by(
    root: &Path,
    job: &str,
    prefix: impl Fn(&str) -> Option<String>,
) -> R<BTreeMap<String, Vec<(String, usize)>>> {
    let files = orquesta_env::git::git_files(
        root,
        &format!("look up the assumption marks of job `{job}`"),
    )?;
    let mut out = BTreeMap::new();
    for file in files {
        let Some(bytes) = agent::read_as_git(root, &file, agent::CAP).if_exists()? else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            for id in mark_ids(line, &prefix) {
                let mark = (file.clone(), i + 1);
                let v = out.entry(id).or_insert_with(Vec::new);
                if !v.contains(&mark) {
                    v.push(mark);
                }
            }
        }
    }
    Ok(out)
}

/// Marks `ASSUMPTION(<job>/Q-n)` whose decision does not exist or that the person did not choose
/// as an assumption. One line per mark: `Q-3 in notes/x.md:12 (open)`.
pub fn marks_without_assumption(root: &Path, job: &JobId) -> R<Vec<String>> {
    let ds = load(root, job)?;
    let mut out = Vec::new();
    for (pid, locations) in marks(root, job)? {
        let state = match ds.iter().find(|d| d.id == pid) {
            Some(d) if d.mark == Mark::Assumption => continue,
            Some(d) => d.mark.name(),
            None => "no decision",
        };
        for (a, l) in locations {
            out.push(format!("{pid} in {a}:{l} ({state})"));
        }
    }
    Ok(out)
}
