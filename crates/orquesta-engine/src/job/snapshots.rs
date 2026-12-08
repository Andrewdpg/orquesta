use super::types::Halt;
use crate::R;
use orquesta_core::JobId;
use orquesta_env::check;
use std::collections::BTreeMap;
use std::path::Path;

/// Which files changed (or are new) and which were deleted between two snapshots. The files of a
/// nested repo that could not be listed do not count as deleted: without their list there is no comparison.
pub(super) fn changes(
    previous: &BTreeMap<String, u64>,
    now: &BTreeMap<String, u64>,
    no_listables: &[String],
) -> (Vec<String>, Vec<String>) {
    let excluded = |f: &str| {
        no_listables
            .iter()
            .any(|r| f == r || f.starts_with(&format!("{}/", r.trim_end_matches('/'))))
    };
    let changed = now
        .iter()
        .filter(|(f, h)| previous.get(*f) != Some(*h) && !excluded(f))
        .map(|(f, _)| f.clone())
        .collect();
    let deleted_files = previous
        .keys()
        .filter(|f| !now.contains_key(*f) && !excluded(f))
        .cloned()
        .collect();
    (changed, deleted_files)
}

/// Content of each file that git sees (tracked or new, without the ignored ones), except orquesta's
/// own files and `exclude`. Comparing two snapshots says what a step changed, without depending on commits.
pub(super) fn snapshot(root: &Path, exclude: &[String]) -> R<BTreeMap<String, u64>> {
    snapshot_and_unlistable(root, exclude).map(|(f, _)| f)
}

/// Like `snapshot`, but it also says which nested repos could not be listed at this moment.
pub(super) fn snapshot_and_unlistable(
    root: &Path,
    exclude: &[String],
) -> R<(BTreeMap<String, u64>, Vec<String>)> {
    let (visible, no_listables) = orquesta_env::git::git_files_and_unlistable_repos(
        root,
        "know what the step changed (the mutation)",
    )?;
    let outside = |f: &str| {
        f.starts_with(orquesta_core::paths::DIR)
            || exclude.iter().any(|e| {
                f == e.trim_end_matches('/')
                    || f.starts_with(&format!("{}/", e.trim_end_matches('/')))
            })
    };
    let mut snapshot = BTreeMap::new();
    for f in visible.iter().map(String::as_str).filter(|f| !outside(f)) {
        let path = root.join(f);
        // A tracked file that is gone is a deletion: if it does not enter the current snapshot,
        // the comparison counts it as deleted. Any other error does matter: the mutation would be
        // left unable to see a real change.
        if let Some(b) = orquesta_core::file::read_bytes(&path).if_exists()? {
            snapshot.insert(f.to_string(), orquesta_core::fnv_bytes(&b));
        }
    }
    Ok((snapshot, no_listables))
}

/// Saves the difference between the snapshot from before the step and the current one. Returns the
/// notices of the repos that could not be listed, so the run counts them.
pub(super) fn save_changes(
    root: &Path,
    id: &JobId,
    step: &str,
    run: &str,
    previous: Option<&BTreeMap<String, u64>>,
    exclude: &[String],
) -> R<Vec<orquesta_core::Text>> {
    let Some(previous) = previous else {
        return Ok(Vec::new());
    };
    let (now, no_listables) = snapshot_and_unlistable(root, exclude)?;
    let (changed, deleted_files) = changes(previous, &now, &no_listables);
    let points = crate::record::after(root, id, step);
    crate::changes::write(root, id, step, run, &changed, &deleted_files, points)?;
    // What the step changed is already recorded (the person can see it); if it left the scope, the
    // step does not pass.
    let scope = super::read::load(root, id)?.scope;
    let outside: Vec<&str> = changed
        .iter()
        .chain(&deleted_files)
        .map(String::as_str)
        .filter(|f| !scope.allows_write(f))
        .collect();
    if !outside.is_empty() {
        return Err(super::error::Error::ScopeViolated {
            step: step.to_string(),
            files: outside.join(", "),
        }
        .into());
    }
    Ok(no_listables
        .iter()
        .map(|r| {
            orquesta_core::Text::new(
                format!("could not list repo `{r}`: its files do not count as changed"),
                format!("no se pudo listar el repo `{r}`: sus archivos no cuentan como cambiados"),
            )
        })
        .collect())
}

/// Saves what a step that failed or was cut did, without hiding the reason for the cut.
pub(super) fn check_result(r: Result<(), check::Failure>) -> Result<(), Halt> {
    r.map_err(|f| match f {
        check::Failure::NotMet { .. } => Halt::Stopped(crate::job::Stoppage::Check(Box::new(f))),
        f => Halt::failure(f),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_changes_separate_changed_from_deleted() {
        let previous = BTreeMap::from([
            ("a".to_string(), 1),
            ("b".to_string(), 2),
            ("c".to_string(), 3),
        ]);
        let now = BTreeMap::from([
            ("a".to_string(), 1),
            ("b".to_string(), 9),
            ("d".to_string(), 4),
        ]);
        assert_eq!(
            changes(&previous, &now, &[]),
            (
                vec!["b".to_string(), "d".to_string()],
                vec!["c".to_string()]
            )
        );
    }
}
