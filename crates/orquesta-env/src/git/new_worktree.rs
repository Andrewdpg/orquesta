//! Creating a git worktree for a module (phase A.3 of "One worktree per module").
//!
//! It runs `git worktree add` on the host, through the hardened `git` of this module, and only on the
//! person's main repo: when the project is itself a worktree, its main repo is reached through the
//! validated pointer ([`super::worktree`]), never through a path an agent could write.

use super::git;
use orquesta_core::{Discard, Discardable};
use std::path::{Path, PathBuf};

/// Why a worktree was not created.
#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "worktree")]
pub enum Error {
    #[error("`{}` is not the root of a git repo with its own `.git` folder: no worktree can be created from it", .path.display())]
    #[es("`{}` no es la raíz de un repo git con su propia carpeta `.git`: no se puede crear un worktree desde ahí", .path.display())]
    #[kind(Invalid)]
    NotARepoRoot { path: PathBuf },
    #[error("`{branch}` is not a valid branch name")]
    #[es("`{branch}` no es un nombre de rama válido")]
    #[kind(Invalid)]
    InvalidBranch { branch: String },
    #[error("`{base}` is not a commit of the repo: {stderr}")]
    #[es("`{base}` no es un commit del repo: {stderr}")]
    #[kind(Invalid)]
    InvalidBase { base: String, stderr: String },
    #[error("`{}` already exists: remove it or choose another branch name", .path.display())]
    #[es("`{}` ya existe: bórrala o elige otro nombre de rama", .path.display())]
    #[kind(Conflict)]
    FolderExists { path: PathBuf },
    #[error("the branch `{branch}` is already checked out in `{}`", .at.display())]
    #[es("la rama `{branch}` ya está activa en `{}`", .at.display())]
    #[kind(Conflict)]
    BranchCheckedOut { branch: String, at: PathBuf },
    #[error("`git worktree add` failed: {stderr}")]
    #[es("`git worktree add` falló: {stderr}")]
    #[kind(Environment)]
    Failed { stderr: String },
}

/// Runs `git` in `dir` and returns its output, whatever the exit code.
fn output(dir: &Path, args: &[&str]) -> crate::R<std::process::Output> {
    git(dir, "worktree")?
        .args(args)
        .output()
        .map_err(|source| crate::Error::GitNotRunnable {
            purpose: "worktree".to_string(),
            source,
        })
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).trim().to_string()
}

/// The folder name of a branch: what is not a letter, a digit, `-`, `_` or `.` becomes `-`
/// (`feature/x` → `feature-x`), so the worktree is a direct sibling of the main repo.
pub fn slug(branch: &str) -> String {
    let mut out = String::new();
    for c in branch.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches(|c| c == '-' || c == '.').to_string()
}

/// The main repo of `project`: itself, or the main repo of the worktree it is. It must have a `.git`
/// folder (not a file, not a link): that is the repo git is run on.
fn main_repo(project: &Path) -> crate::R<PathBuf> {
    let root = project
        .canonicalize()
        .map_err(|source| crate::Error::Canonicalize {
            path: project.to_path_buf(),
            source,
        })?;
    let main = super::worktree(&root)?.map_or(root, |w| w.main);
    let is_dir = std::fs::symlink_metadata(main.join(".git"))
        .discard(Discard::NotTheShape)
        .is_some_and(|m| m.is_dir());
    if !is_dir {
        return Err(Error::NotARepoRoot { path: main }.into());
    }
    Ok(main)
}

/// The folder of the worktree that already has `branch` checked out, if any.
fn checked_out_at(main: &Path, branch: &str) -> crate::R<Option<PathBuf>> {
    let o = output(main, &["worktree", "list", "--porcelain"])?;
    if !o.status.success() {
        return Err(Error::Failed { stderr: stderr(&o) }.into());
    }
    let wanted = format!("branch refs/heads/{branch}");
    let mut at = None;
    for line in String::from_utf8_lossy(&o.stdout).lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            at = Some(PathBuf::from(p));
        } else if line == wanted {
            return Ok(at);
        }
    }
    Ok(None)
}

/// Where the worktree of `branch` goes, with the main repo it is created from: a sibling of the main
/// repo of `project`, `<main-folder>-<slug(branch)>`. It checks the branch name; nothing is created.
pub fn destination(project: &Path, branch: &str) -> crate::R<(PathBuf, PathBuf)> {
    let main = main_repo(project)?;
    let branch = branch.trim();
    let invalid = || Error::InvalidBranch {
        branch: branch.to_string(),
    };
    // A leading `-` would be read as an option; `check-ref-format` judges the rest.
    if branch.is_empty() || branch.starts_with('-') || slug(branch).is_empty() {
        return Err(invalid().into());
    }
    if !output(&main, &["check-ref-format", "--branch", branch])?
        .status
        .success()
    {
        return Err(invalid().into());
    }
    let name = main
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dest = main
        .parent()
        .unwrap_or(&main)
        .join(format!("{name}-{}", slug(branch)));
    Ok((main, dest))
}

/// Creates the worktree of `branch` at its [`destination`]. A branch that does not exist is created
/// from `base` (the main repo's `HEAD` without it); an existing one is checked out as it is, and
/// `base` does not apply. Returns the new worktree's folder.
pub fn add(project: &Path, branch: &str, base: Option<&str>) -> crate::R<PathBuf> {
    let (main, dest) = destination(project, branch)?;
    let branch = branch.trim();
    if std::fs::symlink_metadata(&dest)
        .discard(Discard::NotTheShape)
        .is_some()
    {
        return Err(Error::FolderExists { path: dest }.into());
    }
    if let Some(at) = checked_out_at(&main, branch)? {
        return Err(Error::BranchCheckedOut {
            branch: branch.to_string(),
            at,
        }
        .into());
    }
    let reference = format!("refs/heads/{branch}");
    let exists = output(&main, &["show-ref", "--verify", "--quiet", &reference])?
        .status
        .success();
    let dest_text = dest.to_string_lossy().into_owned();
    let o = if exists {
        output(&main, &["worktree", "add", "--quiet", &dest_text, branch])?
    } else {
        let sha = commit_of(&main, base.map(str::trim).filter(|b| !b.is_empty()))?;
        output(
            &main,
            &["worktree", "add", "--quiet", "-b", branch, &dest_text, &sha],
        )?
    };
    if !o.status.success() {
        return Err(Error::Failed { stderr: stderr(&o) }.into());
    }
    Ok(dest)
}

/// The commit `base` names (`HEAD` without it), resolved before it reaches `worktree add`.
fn commit_of(main: &Path, base: Option<&str>) -> crate::R<String> {
    let base = base.unwrap_or("HEAD");
    let spec = format!("{base}^{{commit}}");
    let o = output(
        main,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ],
    )?;
    if !o.status.success() {
        return Err(Error::InvalidBase {
            base: base.to_string(),
            stderr: stderr(&o),
        }
        .into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn g(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.email=a@b", "-c", "user.name=a"])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// A repo `<base>/app` with one commit.
    fn repo(base: &Path) -> PathBuf {
        let main = base.join("app");
        std::fs::create_dir_all(&main).unwrap();
        g(&main, &["init", "-q", "-b", "main"]);
        g(&main, &["commit", "-q", "--allow-empty", "-m", "one"]);
        main
    }

    #[test]
    fn slug_keeps_case_and_flattens_slashes() {
        assert_eq!(slug("ACME-26"), "ACME-26");
        assert_eq!(slug("feature/support centers"), "feature-support-centers");
        assert_eq!(slug("//"), "");
    }

    #[test]
    fn creates_a_sibling_worktree_on_a_new_or_existing_branch() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let main = repo(&base);
        let first = g(&main, &["rev-parse", "HEAD"]);
        g(&main, &["commit", "-q", "--allow-empty", "-m", "two"]);
        let wt = add(&main, "feat/a", Some(&first)).unwrap();
        assert_eq!(wt, base.join("app-feat-a"));
        assert_eq!(g(&wt, &["rev-parse", "HEAD"]), first, "branched from base");
        let w = super::super::worktree(&wt).unwrap().unwrap();
        assert_eq!(
            (w.main, w.branch.as_deref()),
            (main.clone(), Some("feat/a"))
        );
        // From a worktree, the next one is still a sibling of the main repo.
        g(&main, &["branch", "old"]);
        let other = add(&wt, "old", None).unwrap();
        assert_eq!(other, base.join("app-old"));
        assert_eq!(g(&other, &["rev-parse", "--abbrev-ref", "HEAD"]), "old");
    }

    #[test]
    fn typed_errors_for_folder_branch_and_base() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let main = repo(&base);
        let err = |r: crate::R<PathBuf>| match r {
            Err(crate::Error::Worktree(e)) => e,
            other => panic!("{other:?}"),
        };
        std::fs::create_dir(base.join("app-x")).unwrap();
        assert!(matches!(
            err(add(&main, "x", None)),
            Error::FolderExists { .. }
        ));
        assert!(matches!(
            err(add(&main, "main", None)),
            Error::BranchCheckedOut { at, .. } if at == main
        ));
        assert!(matches!(
            err(add(&main, "-x", None)),
            Error::InvalidBranch { .. }
        ));
        assert!(matches!(
            err(add(&main, "a..b", None)),
            Error::InvalidBranch { .. }
        ));
        assert!(matches!(
            err(add(&main, "y", Some("nope"))),
            Error::InvalidBase { .. }
        ));
        assert!(!base.join("app-y").exists());
        let plain = base.join("plain");
        std::fs::create_dir(&plain).unwrap();
        assert!(matches!(
            err(add(&plain, "z", None)),
            Error::NotARepoRoot { .. }
        ));
    }
}
