//! The space of a run that writes to the whole project (review 11, F2, step 9).
//!
//! The agent does not write the person's tree: it works on a copy that the host builds for the run
//! (`cp -a --reflink=auto`, with the ignored and the uncommitted files, so it sees the same as today)
//! and which is mounted at the project path, so the prompts and the logs do not change. Before
//! launching it, the host snapshots the copy into its own git repo, outside the mount. When it
//! finishes, what changed is validated (`Snapshot::diff`: symlinks and submodules; `.orquesta` and the
//! `.orquesta-*` outputs are not included) and applied to the person's tree. What does not pass does
//! not arrive.
//!
//! `.git` is not copied: the container mounts it read-only from the project, as always.

use crate::R;
use crate::job::types::Halt;
use orquesta_core::paths::OpenJob;
use orquesta_core::{Discard, Discardable};
use orquesta_env::container::Mounts;
use orquesta_env::git::integration::Snapshot;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) struct RunSpace {
    dir: PathBuf,
    /// One snapshot per repo of the project (`.` and the nested ones), each with its own rules for
    /// the ignored files: what the outer repo ignores in a nested one is still the nested one's content.
    snapshots: Vec<(String, Snapshot)>,
}

impl RunSpace {
    /// Builds the space of run `name` of job `t`: a copy of the project, snapshotted.
    pub(crate) fn create(t: &OpenJob, name: &str) -> R<Self> {
        let dir = t.space(name);
        fs::remove_dir_all(&dir).ignore(Discard::Cleanup); // ignored: a previous run's leftovers are redone
        let project = dir.join("project");
        orquesta_core::io(fs::create_dir_all(&project), &project)?;
        for e in orquesta_core::file::list(t.root()).require()? {
            if e.file_name() == ".git" {
                continue;
            }
            orquesta_env::git::integration::copy(&e.path(), &project)?;
        }
        // The `.git` of the nested repos are mounted read-only from the project, like the outer one:
        // they are not in the copy, and each repo has its own snapshot.
        let mut nested: Vec<String> = orquesta_env::git::repos_in(t.root())
            .into_iter()
            .filter(|r| r != ".")
            .collect();
        for repo in &nested {
            let g = project.join(repo).join(".git");
            if g.is_dir() {
                fs::remove_dir_all(&g).ignore(Discard::Cleanup); // ignored: if left, the snapshot fails and says so
            } else {
                orquesta_core::file::delete_if_exists(&g).ignore(Discard::Cleanup); // ignored: same
            }
        }
        nested.sort();
        let mut snapshots = Vec::new();
        for (n, repo) in std::iter::once(".".to_string())
            .chain(nested.iter().cloned())
            .enumerate()
        {
            let tree = if repo == "." {
                project.clone()
            } else {
                project.join(&repo)
            };
            // Each snapshot excludes the repos it has inside.
            let inside: Vec<String> = nested
                .iter()
                .filter_map(|a| {
                    let rel = if repo == "." {
                        Some(a.as_str())
                    } else {
                        a.strip_prefix(&format!("{repo}/"))
                    }?;
                    Some(rel.to_string())
                })
                .collect();
            let snapshot = Snapshot::take(&tree, &dir.join(format!("git-{n}")), &inside)?;
            snapshots.push((repo, snapshot));
        }
        Ok(Self { dir, snapshots })
    }

    /// The copy of the project that is mounted at the project path.
    pub(crate) fn project(&self) -> PathBuf {
        self.dir.join("project")
    }

    /// Validates what the agent left and applies it to the person's tree. Returns the files
    /// applied.
    pub(crate) fn integrate(&self, root: &Path) -> R<Vec<String>> {
        // `git apply` runs inside the target with `--work-tree`: a relative root would be resolved
        // twice.
        let root = &std::path::absolute(root).map_err(|source| orquesta_core::Error::Io {
            path: root.to_path_buf(),
            source,
        })?;
        // Everything is validated first: if a repo brings something that does not pass, nothing is applied.
        let diffs = self
            .snapshots
            .iter()
            .map(|(repo, snapshot)| snapshot.diff().map(|d| (repo, snapshot, d)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut files = Vec::new();
        for (repo, snapshot, diff) in diffs {
            let target = if repo == "." {
                root.to_path_buf()
            } else {
                root.join(repo)
            };
            snapshot.apply(&diff, &target)?;
            files.extend(diff.files.into_iter().map(|a| {
                if repo == "." {
                    a
                } else {
                    format!("{repo}/{a}")
                }
            }));
        }
        Ok(files)
    }
}

/// A step that writes to the whole project works in its space: what it leaves is validated and
/// applied when it finishes (review 11, step 9).
pub(super) fn for_step(
    paths: &orquesta_core::paths::OpenJob,
    name: &str,
    m: &mut Mounts,
) -> Result<Option<RunSpace>, Halt> {
    let space = (m.writes == orquesta_env::container::Writes::WholeProject)
        .then(|| RunSpace::create(paths, name))
        .transpose()
        .map_err(Halt::failure)?;
    m.space = space.as_ref().map(RunSpace::project);
    Ok(space)
}

/// Integrates the run's space, if it has one. What it managed to write stays, as when it wrote to
/// the tree: also if it was cut. If it was cut, the cut takes precedence.
pub(super) fn integrate_if<T>(
    space: Option<&RunSpace>,
    root: &Path,
    watched: Result<T, Halt>,
) -> Result<T, Halt> {
    let Some(e) = space else {
        return watched;
    };
    let integrated = e.integrate(root).map_err(Halt::failure);
    match watched {
        Ok(v) => integrated.map(|_| v),
        Err(f) => {
            integrated.ignore(Discard::Accessory); // ignored: the step already failed; that cause is the one reported
            Err(f)
        }
    }
}

impl Drop for RunSpace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).ignore(Discard::Cleanup); // ignored: what mattered was already integrated
    }
}
