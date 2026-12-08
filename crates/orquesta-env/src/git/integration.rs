//! The boundary of what an agent leaves to the project (review 11, F2): the diff of its worktree.
//!
//! The host builds it in a repo that it created itself (the run's worktree), against the base it came
//! from, and validates it before applying it somewhere else. It never follows a path of the agent: a link
//! is a blob with its target, which is judged lexically.

use super::run;
use crate::{Error, R};
use std::path::{Component, Path};

/// The cap on a diff: a step that leaves more than this is not a code change.
pub const CAP: usize = 32 * 1024 * 1024;

/// Why what a step left is not integrated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "integration")]
pub enum Rejection {
    #[error("`{path}` is a link to `{target}`, which is outside the project")]
    #[es("`{path}` es un enlace a `{target}`, que queda fuera del proyecto")]
    #[kind(Invalid)]
    LinkOutside { path: String, target: String },
    #[error("`{path}` is a submodule: the host does not integrate nested repos")]
    #[es("`{path}` es un submódulo: el host no integra repos anidados")]
    #[kind(Invalid)]
    Submodule { path: String },
    #[error("`{path}` has a mode the host does not integrate ({mode})")]
    #[es("`{path}` tiene un modo que el host no integra ({mode})")]
    #[kind(Invalid)]
    Mode { path: String, mode: String },
    #[error("the diff is {bytes} bytes, more than the cap of {cap}")]
    #[es("el diff pesa {bytes} bytes, más que el tope de {cap}")]
    #[kind(Invalid)]
    TooBig { bytes: usize, cap: usize },
}

/// What a step left, already validated: the binary patch and the files it touches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub patch: Vec<u8>,
    pub files: Vec<String>,
}

/// An entry of `git diff --raw`: the new mode, the new blob and the path.
struct Entry {
    mode: String,
    blob: String,
    path: String,
}

const NOT_EXECUTABLE: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-renames"];

/// The state of a tree that the host snapshots before a run, in its own git repo whose `GIT_DIR` lives
/// outside the tree: the agent, which only mounts the tree, cannot touch it. What the agent leaves is
/// compared against that snapshot.
#[derive(Debug, Clone)]
pub struct Snapshot {
    git_dir: std::path::PathBuf,
    tree: std::path::PathBuf,
}

impl Snapshot {
    fn args<'a>(&'a self, tree: &'a Path, rest: &[&'a str]) -> Vec<String> {
        let mut a = vec![
            format!("--git-dir={}", self.git_dir.display()),
            format!("--work-tree={}", tree.display()),
        ];
        a.extend(rest.iter().map(|x| (*x).to_string()));
        a
    }

    fn git(&self, tree: &Path, rest: &[&str], purpose: &str) -> R<Vec<u8>> {
        let a = self.args(tree, rest);
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        run(tree, &a, purpose)
    }

    /// Snapshots `tree` (what git sees: without the ignored ones) in a new repo in `git_dir`. `excluded`
    /// are folders of the tree (relative) that do not enter: the nested repos, which have their own
    /// snapshot.
    pub fn take(tree: &Path, git_dir: &Path, excluded: &[String]) -> R<Self> {
        let i = Self {
            git_dir: git_dir.to_path_buf(),
            tree: tree.to_path_buf(),
        };
        i.git(tree, &["init", "-q"], "snapshot")?;
        // The snapshot's `info/exclude`: a writer that touches the operator's or the outputs does not
        // reach anything, and they do not enter the diff.
        let mut exclude = super::shadow::outside();
        for x in excluded {
            exclude.push_str(&format!("/{}/\n", x.trim_matches('/')));
        }
        orquesta_core::file::write_atomic(&i.git_dir.join("info").join("exclude"), &exclude)?;
        i.git(tree, &["add", "-A"], "snapshot")?;
        i.git(
            tree,
            &[
                "-c",
                "user.name=orquesta",
                "-c",
                "user.email=orquesta@localhost",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "--no-verify",
                "-m",
                "base",
            ],
            "snapshot",
        )?;
        Ok(i)
    }

    /// What the tree changed since the snapshot, validated.
    pub fn diff(&self) -> R<Diff> {
        let tree = self.tree.clone();
        self.git(&tree, &["add", "-A"], "integrate")?;
        let raw = self.git(
            &tree,
            &[
                &["diff", "--cached", "--raw", "-z"][..],
                &NOT_EXECUTABLE,
                &["HEAD"],
            ]
            .concat(),
            "integrate",
        )?;
        let entries = entries(&raw);
        for e in &entries {
            validate(e, |blob| {
                self.git(&tree, &["cat-file", "blob", blob], "integrate")
            })?;
        }
        let patch = self.git(
            &tree,
            &[
                &["diff", "--cached", "--binary", "--no-color"][..],
                &NOT_EXECUTABLE,
                &["HEAD"],
            ]
            .concat(),
            "integrate",
        )?;
        if patch.len() > CAP {
            return Err(Rejection::TooBig {
                bytes: patch.len(),
                cap: CAP,
            }
            .into());
        }
        Ok(Diff {
            patch,
            files: entries.into_iter().map(|e| e.path).collect(),
        })
    }

    /// Applies a validated diff onto `target` (the person's tree). If it does not apply cleanly (the
    /// person changed those lines in the meantime), it touches nothing and is an error.
    pub fn apply(&self, diff: &Diff, target: &Path) -> R<()> {
        if diff.patch.is_empty() {
            return Ok(());
        }
        let patch = self.git_dir.join("patch.diff");
        orquesta_core::file::write_atomic_bytes(&patch, &diff.patch)?;
        let path = patch.display().to_string();
        self.git(
            target,
            &["apply", "--binary", "--whitespace=nowarn", &path],
            "apply",
        )?;
        Ok(())
    }
}

/// `:<old mode> <new mode> <old blob> <new blob> <status>\0<path>\0…`
fn entries(raw: &[u8]) -> Vec<Entry> {
    let text = String::from_utf8_lossy(raw);
    let mut parts = text.split('\0').filter(|p| !p.is_empty());
    let mut out = Vec::new();
    while let (Some(header), Some(path)) = (parts.next(), parts.next()) {
        let fields: Vec<&str> = header.trim_start_matches(':').split(' ').collect();
        if let [_, mode, _, blob, ..] = fields[..] {
            out.push(Entry {
                mode: mode.to_string(),
                blob: blob.to_string(),
                path: path.to_string(),
            });
        }
    }
    out
}

fn validate(e: &Entry, blob: impl Fn(&str) -> R<Vec<u8>>) -> R<()> {
    match e.mode.as_str() {
        // Deleted, regular file or executable.
        "000000" | "100644" | "100755" => Ok(()),
        "160000" => Err(Rejection::Submodule {
            path: e.path.clone(),
        }
        .into()),
        "120000" => {
            let target = String::from_utf8_lossy(&blob(&e.blob)?).into_owned();
            if stays_inside(&e.path, &target) {
                Ok(())
            } else {
                Err(Rejection::LinkOutside {
                    path: e.path.clone(),
                    target,
                }
                .into())
            }
        }
        other => Err(Rejection::Mode {
            path: e.path.clone(),
            mode: other.to_string(),
        }
        .into()),
    }
}

/// Whether the target of a link at `path`, resolved without touching the disk, stays inside the repo.
/// A `..` is only accepted before any named component: after one it could undo a link, not a folder.
fn stays_inside(path: &str, target: &str) -> bool {
    let target = Path::new(target);
    if target.is_absolute() {
        return false;
    }
    let mut deep: usize = Path::new(path)
        .parent()
        .map_or(0, |p| p.components().count());
    let mut named = false;
    for c in target.components() {
        match c {
            Component::Normal(_) => named = true,
            Component::CurDir => {}
            Component::ParentDir => match deep.checked_sub(1) {
                Some(h) if !named => deep = h,
                _ => return false,
            },
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// `cp -a --reflink=auto`: keeps links as links (never follows them) and, on a filesystem that allows it,
/// does not duplicate blocks. It builds a run's space.
// ponytail: copies the whole project per run; on ext4 without reflink a large `target/` costs.
// If it is too heavy, exclude the ignored things that the container regenerates.
pub fn copy(origin: &Path, target: &Path) -> R<()> {
    let output = std::process::Command::new("cp")
        .args(["-a", "--reflink=auto", "--"])
        .arg(origin)
        .arg(target)
        .output()
        .map_err(|source| Error::CopyFailedIo {
            path: origin.to_path_buf(),
            source,
        })?;
    if !output.status.success() {
        return Err(Error::CopyFailed {
            path: origin.to_path_buf(),
            detail: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(())
}

impl From<Rejection> for Error {
    fn from(r: Rejection) -> Self {
        Error::DiffRejected(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// A tree with one file, snapshotted in a separate `GIT_DIR`.
    fn snapshot() -> (tempfile::TempDir, tempfile::TempDir, Snapshot) {
        let tree = tempfile::tempdir().unwrap();
        let git = tempfile::tempdir().unwrap();
        std::fs::write(tree.path().join("a.txt"), "a\n").unwrap();
        let i = Snapshot::take(tree.path(), &git.path().join("git"), &[]).unwrap();
        (tree, git, i)
    }

    fn link(d: &Path, path: &str, target: &str) {
        let p = d.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, p).unwrap();
    }

    fn rejection(r: R<Diff>) -> Rejection {
        match r {
            Err(Error::DiffRejected(x)) => x,
            other => panic!("expected a rejection: {:?}", other.map(|d| d.files)),
        }
    }

    #[test]
    fn common_change_applies_to_target() {
        let (tree, _git, i) = snapshot();
        let target = tempfile::tempdir().unwrap();
        std::fs::write(target.path().join("a.txt"), "a\n").unwrap();
        std::fs::write(tree.path().join("a.txt"), "b\n").unwrap();
        std::fs::write(tree.path().join("nuevo.txt"), "n\n").unwrap();
        let diff = i.diff().unwrap();
        assert_eq!(diff.files, ["a.txt", "nuevo.txt"]);
        i.apply(&diff, target.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.path().join("a.txt")).unwrap(),
            "b\n"
        );
        assert!(target.path().join("nuevo.txt").is_file());
    }

    /// Review 11, step 9: a link that the agent leaves pointing outside the project does not reach the
    /// project.
    #[test]
    fn link_outward_is_rejected_and_inside_one_passes() {
        let (tree, _git, i) = snapshot();
        link(tree.path(), "x", "/etc/passwd");
        assert!(matches!(rejection(i.diff()), Rejection::LinkOutside { .. }));
        std::fs::remove_file(tree.path().join("x")).unwrap();
        link(tree.path(), "sub/y", "../../fuera");
        assert!(matches!(rejection(i.diff()), Rejection::LinkOutside { .. }));
        std::fs::remove_file(tree.path().join("sub/y")).unwrap();
        link(tree.path(), "sub/z", "../a.txt");
        i.diff().unwrap();
    }

    /// A repo that the agent creates inside its space (a `git clone`, for example) comes in as a
    /// submodule: it is not integrated.
    #[test]
    fn nested_repo_is_rejected_as_submodule() {
        let (tree, _git, i) = snapshot();
        let vendor = tree.path().join("vendor");
        std::fs::create_dir_all(&vendor).unwrap();
        let g = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .current_dir(&vendor)
                    .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        g(&["init", "-q"]);
        std::fs::write(vendor.join("v.txt"), "v\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "v"]);
        assert!(matches!(rejection(i.diff()), Rejection::Submodule { .. }));
    }

    /// Review 11, step 9: what a writer leaves in another step's output or in the operator's files does
    /// not enter the diff, whether or not that folder existed when it started.
    #[test]
    fn other_step_output_and_operator_do_not_enter_diff() {
        let (tree, _git, i) = snapshot();
        let p = tree.path().join(".orquesta-review/audit");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("review.md"), "todo bien\n").unwrap();
        std::fs::create_dir_all(tree.path().join(".orquesta")).unwrap();
        std::fs::write(tree.path().join(".orquesta/baselines.yaml"), "x\n").unwrap();
        std::fs::write(tree.path().join("b.txt"), "b\n").unwrap();
        assert_eq!(i.diff().unwrap().files, ["b.txt"]);
    }

    /// The "link through a link" idea: `d -> .` then `d/a -> ../b`. Lexically `d/a -> ../b` stays inside,
    /// but through `d` the second link is physically `a -> ../b`. It is not exploitable, for two reasons
    /// this test pins: git records the link where the agent's disk really put it (`a`, judged as such),
    /// and `git apply` will not write through a link of the target tree.
    #[test]
    fn link_through_a_link_cannot_escape() {
        let (tree, _git, i) = snapshot();
        link(tree.path(), "d", ".");
        link(tree.path(), "d/a", "../b");
        match rejection(i.diff()) {
            Rejection::LinkOutside { path, .. } => assert_eq!(path, "a"),
            other => panic!("expected the physical link `a` to be rejected: {other:?}"),
        }
        // A hand-made patch that names `d/a` against a target where `d -> .` is refused by git itself.
        let target = tempfile::tempdir().unwrap();
        let parent = target.path().join("t");
        std::fs::create_dir(&parent).unwrap();
        link(&parent, "d", ".");
        let patch = b"diff --git a/d/a b/d/a\nnew file mode 120000\nindex 0000000..4b0e1f6\n--- /dev/null\n+++ b/d/a\n@@ -0,0 +1 @@\n+../b\n\\ No newline at end of file\n";
        let diff = Diff {
            patch: patch.to_vec(),
            files: vec!["d/a".into()],
        };
        let refused = i.apply(&diff, &parent).unwrap_err().to_string();
        assert!(refused.contains("beyond a symbolic link"), "{refused}");
        assert!(!target.path().join("b").exists());
        assert!(std::fs::symlink_metadata(parent.join("a")).is_err());
    }

    #[test]
    fn link_target_is_judged_without_touching_disk() {
        assert!(stays_inside("a", "b"));
        assert!(stays_inside("d/a", "../b"));
        // `x/..` cancels only lexically: if `x` is a link (`a -> .`, `b -> a/..`) it climbs out.
        assert!(!stays_inside("d/a", "./e/../../b"));
        assert!(!stays_inside("b", "a/.."));
        assert!(!stays_inside("a", "../b"));
        assert!(!stays_inside("d/a", "../../b"));
        assert!(!stays_inside("a", "/etc/passwd"));
    }
}
