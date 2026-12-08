//! The record of what each step changed: a git repo the host keeps for a job, with its `GIT_DIR`
//! **outside** the tree the agent mounts, and the project as work-tree. The host commits the state
//! before and after every step; the diff of a step is the difference between its two commits.
//!
//! The agent never configures this repo (its config, hooks and objects live in the job's folder), so
//! what it writes in the tree cannot make a command run: the same rule as `integration::Snapshot`.
//! Links are stored as blobs with their target and never followed. Only what git sees is recorded
//! (what the project ignores is not).

use super::run;
use crate::R;
use orquesta_core::{Discard, Discardable};
use std::path::{Path, PathBuf};

/// The most of one file's diff that is handed out: a bigger one is cut and says so.
pub const FILE_CAP: usize = 1024 * 1024;

/// `.orquesta/` (the operator's) and the `.orquesta-*` outputs of the steps are not project content.
pub(super) fn outside() -> String {
    use orquesta_core::paths::{DIR, OUTPUT_PREFIX};
    format!("/{DIR}\n/{OUTPUT_PREFIX}*\n")
}

pub struct Shadow {
    git_dir: PathBuf,
    tree: PathBuf,
}

/// The lines a file gained and lost; `None` for a binary file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Count {
    pub file: String,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// The file did not exist at `before`.
    pub new: bool,
}

impl Shadow {
    /// The record of `tree` kept in `git_dir`, created if it is not there. `excluded` are folders of
    /// the tree (relative) that do not enter: the nested repos, which have their own record.
    pub fn open(tree: &Path, git_dir: &Path, excluded: &[String]) -> R<Self> {
        let s = Self {
            git_dir: git_dir.to_path_buf(),
            tree: tree.to_path_buf(),
        };
        if !git_dir.join("HEAD").is_file() {
            orquesta_core::io(std::fs::create_dir_all(git_dir), git_dir)?;
            s.git(&["init", "-q"])?;
        }
        let mut exclude = outside();
        for x in excluded {
            exclude.push_str(&format!("/{}/\n", x.trim_matches('/')));
        }
        orquesta_core::file::write_atomic(&s.git_dir.join("info").join("exclude"), &exclude)?;
        Ok(s)
    }

    fn git(&self, rest: &[&str]) -> R<Vec<u8>> {
        let git_dir = format!("--git-dir={}", self.git_dir.display());
        let tree = format!("--work-tree={}", self.tree.display());
        let mut a = vec![git_dir.as_str(), tree.as_str()];
        a.extend_from_slice(rest);
        run(&self.tree, &a, "record what the step changed")
    }

    /// Commits the tree as it is now and says the commit. An empty commit is fine: a step that changed
    /// nothing still has its two points.
    pub fn commit(&self, message: &str) -> R<String> {
        self.git(&["add", "-A"])?;
        self.git(&[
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
            message,
        ])?;
        let head = self.git(&["rev-parse", "HEAD"])?;
        Ok(String::from_utf8_lossy(&head).trim().to_string())
    }

    /// Lines gained and lost per file between two commits.
    pub fn counts(&self, before: &str, after: &str) -> R<Vec<Count>> {
        check(before)?;
        check(after)?;
        let out = self.git(&[
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            before,
            after,
        ])?;
        let mut counts = parse_counts(&String::from_utf8_lossy(&out));
        let created = self.git(&[
            "diff",
            "--name-only",
            "-z",
            "--diff-filter=A",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            before,
            after,
        ])?;
        let created = String::from_utf8_lossy(&created);
        let created: Vec<&str> = created.split('\0').filter(|f| !f.is_empty()).collect();
        for c in &mut counts {
            c.new = created.contains(&c.file.as_str());
        }
        Ok(counts)
    }

    /// The unified diff of one file between two commits, cut at [`FILE_CAP`] (`true` if it was cut).
    /// `file` is a literal path, never a pattern.
    pub fn file_diff(&self, before: &str, after: &str, file: &str) -> R<(String, bool)> {
        check(before)?;
        check(after)?;
        let out = self.git(&[
            "--literal-pathspecs",
            "diff",
            "--no-color",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            before,
            after,
            "--",
            file,
        ])?;
        let cut = out.len() > FILE_CAP;
        let end = if cut { FILE_CAP } else { out.len() };
        Ok((String::from_utf8_lossy(&out[..end]).into_owned(), cut))
    }
}

/// A commit id as `git rev-parse` prints it: nothing else is handed to git as a revision.
fn check(id: &str) -> R<()> {
    if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(super::new_worktree::Error::InvalidBase {
            base: id.to_string(),
            stderr: "not a full commit id".to_string(),
        }
        .into())
    }
}

/// `added\tremoved\tpath\0…` (`-` and `-` for a binary file).
fn parse_counts(text: &str) -> Vec<Count> {
    text.split('\0')
        .filter_map(|entry| {
            let mut f = entry.splitn(3, '\t');
            let (added, removed, file) = (f.next()?, f.next()?, f.next()?);
            Some(Count {
                file: file.to_string(),
                added: added.parse().discard(Discard::NotTheShape),
                removed: removed.parse().discard(Discard::NotTheShape),
                new: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn open() -> (tempfile::TempDir, tempfile::TempDir, Shadow) {
        let tree = tempfile::tempdir().unwrap();
        let git = tempfile::tempdir().unwrap();
        let s = Shadow::open(tree.path(), &git.path().join("g"), &[]).unwrap();
        (tree, git, s)
    }

    #[test]
    fn a_step_diff_counts_lines_per_file_and_shows_the_hunk() {
        let (tree, _g, s) = open();
        fs::write(tree.path().join("a.txt"), "one\ntwo\n").unwrap();
        let before = s.commit("before").unwrap();
        fs::write(tree.path().join("a.txt"), "one\nTWO\nthree\n").unwrap();
        fs::write(tree.path().join("new.txt"), "x\n").unwrap();
        fs::write(tree.path().join("bin"), [0u8, 159, 146, 150]).unwrap();
        let after = s.commit("after").unwrap();
        let mut c = s.counts(&before, &after).unwrap();
        c.sort_by(|a, b| a.file.cmp(&b.file));
        let got: Vec<_> = c
            .iter()
            .map(|c| (c.file.as_str(), c.added, c.removed, c.new))
            .collect();
        assert_eq!(
            got,
            [
                ("a.txt", Some(2), Some(1), false),
                ("bin", None, None, true),
                ("new.txt", Some(1), Some(0), true)
            ]
        );
        let (d, cut) = s.file_diff(&before, &after, "a.txt").unwrap();
        assert!(
            !cut && d.contains("-two") && d.contains("+TWO") && d.contains("+three"),
            "{d}"
        );
    }

    #[test]
    fn a_step_that_changed_nothing_has_an_empty_diff() {
        let (tree, _g, s) = open();
        fs::write(tree.path().join("a"), "1\n").unwrap();
        let before = s.commit("b").unwrap();
        let after = s.commit("a").unwrap();
        assert_ne!(before, after);
        assert!(s.counts(&before, &after).unwrap().is_empty());
    }

    #[test]
    fn what_the_agent_writes_in_the_tree_runs_nothing_and_a_link_is_not_followed() {
        let (tree, _g, s) = open();
        let marker = tree.path().join("RAN");
        let before = s.commit("b").unwrap();
        // A repo of the agent's own, with a hook and a filter that would write the marker.
        let nested = tree.path().join(".git");
        fs::create_dir_all(nested.join("hooks")).unwrap();
        fs::write(
            nested.join("config"),
            format!(
                "[core]\n\tfsmonitor = touch {m}\n[filter \"x\"]\n\tclean = touch {m}\n",
                m = marker.display()
            ),
        )
        .unwrap();
        fs::write(tree.path().join(".gitattributes"), "* filter=x\n").unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret"), "SECRET\n").unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret"), tree.path().join("l")).unwrap();
        let after = s.commit("a").unwrap();
        assert!(!marker.exists(), "nothing of the agent's repo ran");
        let (d, _) = s.file_diff(&before, &after, "l").unwrap();
        assert!(
            d.contains(&outside.path().join("secret").display().to_string()),
            "{d}"
        );
        assert!(
            !d.contains("SECRET"),
            "the link is a blob with its target: {d}"
        );
    }

    #[test]
    fn only_a_commit_id_reaches_git_as_a_revision_and_the_path_is_literal() {
        let (tree, _g, s) = open();
        let a = s.commit("a").unwrap();
        for bad in ["--output=/tmp/x", "HEAD", "", &"g".repeat(40)] {
            assert!(s.counts(bad, &a).is_err(), "{bad}");
            assert!(s.file_diff(&a, bad, "x").is_err(), "{bad}");
        }
        fs::write(tree.path().join("a.txt"), "1\n").unwrap();
        fs::write(tree.path().join("b.txt"), "1\n").unwrap();
        let b = s.commit("b").unwrap();
        let (d, _) = s.file_diff(&a, &b, "*.txt").unwrap();
        assert!(d.is_empty(), "a pattern matches nothing: {d}");
    }

    #[test]
    fn excluded_folders_and_orquesta_outputs_do_not_enter() {
        let tree = tempfile::tempdir().unwrap();
        let git = tempfile::tempdir().unwrap();
        let s = Shadow::open(tree.path(), &git.path().join("g"), &["sub".to_string()]).unwrap();
        let before = s.commit("b").unwrap();
        fs::create_dir_all(tree.path().join("sub")).unwrap();
        fs::create_dir_all(tree.path().join(".orquesta-review")).unwrap();
        fs::write(tree.path().join("sub/x"), "1\n").unwrap();
        fs::write(tree.path().join(".orquesta-review/r"), "1\n").unwrap();
        fs::write(tree.path().join("kept"), "1\n").unwrap();
        let after = s.commit("a").unwrap();
        let files: Vec<_> = s
            .counts(&before, &after)
            .unwrap()
            .into_iter()
            .map(|c| c.file)
            .collect();
        assert_eq!(files, ["kept"]);
    }
}
