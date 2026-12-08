//! Git utilities that are not part of the cycle: which files the project sees for the mutation, the
//! baselines and the assumption marks.

pub mod integration;
pub mod new_worktree;
pub mod shadow;

use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The git repos the snapshot sees: the project and the nested ones up to 3 levels deep, relative to
/// the root (`.` for the project). Dependencies and anything that does not belong to the project are
/// skipped.
pub fn repos_in(root: &Path) -> Vec<String> {
    fn find(d: &Path, level: u8, root: &Path, out: &mut Vec<String>) {
        // A folder that the host cannot list is not read by the agent either (it runs as the same
        // user): there is no `.git` to protect or to list there.
        let Some(Some(entries)) = orquesta_core::file::list(d)
            .if_exists()
            .discard(Discard::Accessory)
        else {
            return;
        };
        for e in entries {
            let name = e.file_name();
            let p = e.path();
            if name == ".git" {
                let rel = d
                    .strip_prefix(root)
                    .discard(Discard::NotTheShape)
                    .unwrap_or(d);
                out.push(if rel.as_os_str().is_empty() {
                    ".".to_string()
                } else {
                    rel.to_string_lossy().into_owned()
                });
            } else if level < 3
                // Why: `file_type` does not follow links; the agent can plant `x -> /home/u/other`
                // and the host would then mount and run git in a repo outside the project.
                && e.file_type().discard(Discard::Accessory).is_some_and(|t| t.is_dir())
                && !["node_modules", "target", orquesta_core::paths::DIR]
                    .iter()
                    .any(|x| name == *x)
            {
                find(&p, level + 1, root, out);
            }
        }
    }
    let mut out = Vec::new();
    find(root, 0, root, &mut out);
    out.sort();
    out.dedup();
    out
}

/// The deepest repo in `repos_in` that contains `file`; `.` if none.
pub fn repo_of<'a>(repos_in: &'a [String], file: &str) -> &'a str {
    repos_in
        .iter()
        .filter(|r| r.as_str() == "." || file == r.as_str() || file.starts_with(&format!("{}/", r)))
        .max_by_key(|r| r.len())
        .map(String::as_str)
        .unwrap_or(".")
}

/// The git dirs a container mounts read-only for the project and its nested repos: each `.git` and,
/// for a worktree, the main repo's git dir. One inside another is left out: docker rejects a repeated
/// mount point, and a nested repo that is a worktree of the project already sees its gitdir inside
/// the project's `.git`.
pub fn git_mounts(root: &Path) -> R<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for repo in repos_in(root) {
        let g = if repo == "." {
            root.join(".git")
        } else {
            root.join(repo).join(".git")
        };
        dirs.extend(mounted_git_dirs(&g)?);
    }
    dirs.sort();
    dirs.dedup();
    let all = dirs.clone();
    dirs.retain(|d| !all.iter().any(|o| o != d && d.starts_with(o)));
    Ok(dirs)
}

/// What a container needs read-only, at the same absolute path, for git to work in the repo whose
/// `.git` is `dot_git`: the `.git` itself and, when it is a worktree's `gitdir:` file, the main repo's
/// git dir (it holds the worktree's own gitdir under `worktrees/<name>`). The pointer is checked once
/// here, so a broken `.git` is a clear error before the run and not something each agent rediscovers.
/// The agent can write a nested `.git` file: what it points to is only accepted if it is a worktree
/// that git registered at that very path (its `gitdir` leads back), and never through a symlink.
pub fn mounted_git_dirs(dot_git: &Path) -> R<Vec<PathBuf>> {
    let md = std::fs::symlink_metadata(dot_git).map_err(|source| Error::Metadata {
        path: dot_git.to_path_buf(),
        source,
    })?;
    if md.file_type().is_symlink() {
        return Err(Error::Symlink {
            p: dot_git.to_path_buf(),
            current: dot_git.to_path_buf(),
        });
    }
    if md.is_dir() {
        return Ok(vec![dot_git.to_path_buf()]);
    }
    let mut dirs = vec![dot_git.to_path_buf()];
    dirs.extend(worktree_common_dir(dot_git)?.map(|(common, _)| common));
    Ok(dirs)
}

/// A project root that is a linked git worktree: where its main repo is and what it has checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// The main repo's root: the folder that holds the common `.git` (or the bare repo itself).
    pub main: PathBuf,
    /// The branch checked out in the worktree; `None` when its HEAD is detached.
    pub branch: Option<String>,
}

/// `Some` when `root`'s `.git` is the `gitdir:` file of a worktree that git registered there. A
/// `.git` directory, none, a symlink or a submodule's pointer is not a worktree.
pub fn worktree(root: &Path) -> R<Option<Worktree>> {
    let dot_git = root.join(".git");
    if !std::fs::symlink_metadata(&dot_git)
        .discard(Discard::NotTheShape)
        .is_some_and(|m| m.is_file())
    {
        return Ok(None);
    }
    let Some((common, gitdir)) = worktree_common_dir(&dot_git)? else {
        return Ok(None);
    };
    let main = match common.parent() {
        Some(p) if common.file_name() == Some(".git".as_ref()) => p.to_path_buf(),
        _ => common,
    };
    let head = orquesta_core::file::read_text(gitdir.join("HEAD")).if_exists()?;
    let branch = head
        .as_deref()
        .and_then(|h| h.trim().strip_prefix("ref: refs/heads/"))
        .map(String::from);
    Ok(Some(Worktree { main, branch }))
}

/// The main repo's git dir of the worktree whose `.git` file is `dot_git`, validated. `None` when the
/// gitdir it points to is not a worktree's (a submodule's, under the superproject's `.git`): nothing
/// else is mounted for it, as before. Also returns the worktree's own gitdir (`<common>/worktrees/<name>`).
fn worktree_common_dir(dot_git: &Path) -> R<Option<(PathBuf, PathBuf)>> {
    let malformed = || Error::GitdirMalformed {
        git: dot_git.to_path_buf(),
    };
    let text = orquesta_core::file::read_text(dot_git).require()?;
    let written = text.strip_prefix("gitdir:").ok_or_else(malformed)?.trim();
    if written.is_empty() || written.contains('\n') {
        return Err(malformed());
    }
    let base = dot_git.parent().ok_or_else(malformed)?;
    let gitdir = real(base, written, || Error::GitdirMissing {
        git: dot_git.to_path_buf(),
        gitdir: base.join(written),
    })?;
    let not_linked = || Error::GitdirNotLinked {
        git: dot_git.to_path_buf(),
        gitdir: gitdir.clone(),
    };
    // ponytail: a submodule's gitdir is visible only if it lies inside something already mounted
    // (the project or a worktree's common dir); mount it too if submodules elsewhere show up.
    if orquesta_core::file::read_text(gitdir.join("commondir"))
        .if_exists()?
        .is_none()
    {
        return Ok(None);
    }
    let pointer = |name: &str| -> R<PathBuf> {
        let text = orquesta_core::file::read_text(gitdir.join(name))
            .if_exists()?
            .ok_or_else(not_linked)?;
        real(&gitdir, text.trim(), not_linked)
    };
    let common = pointer("commondir")?;
    let back = pointer("gitdir")?;
    let here = dot_git
        .canonicalize()
        .map_err(|source| Error::Canonicalize {
            path: dot_git.to_path_buf(),
            source,
        })?;
    if back != here || gitdir.parent() != Some(common.join("worktrees").as_path()) {
        return Err(not_linked());
    }
    Ok(Some((common, gitdir)))
}

/// `written`, resolved against `base`, as an existing path with no symlink on it: git inside the
/// container resolves it the same way, and only the canonical path is mounted.
fn real(base: &Path, written: &str, missing: impl FnOnce() -> Error) -> R<PathBuf> {
    let mut lexical = PathBuf::new();
    for c in base.join(written).components() {
        match c {
            std::path::Component::ParentDir => {
                lexical.pop();
            }
            std::path::Component::CurDir => {}
            c => lexical.push(c),
        }
    }
    match lexical.canonicalize() {
        Ok(c) if c == lexical => Ok(c),
        Ok(c) => Err(Error::Symlink {
            p: lexical,
            current: c,
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(missing()),
        Err(source) => Err(Error::Canonicalize {
            path: lexical,
            source,
        }),
    }
}

/// What every `git` of the host carries: without `core.fsmonitor` and without hooks.
const HARDENED: [&str; 4] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
];

/// The only `git` of the host. The project is mounted read-write in the containers, so an agent can
/// create a nested repo with its own `.git/config` (or a file that config includes) and its hooks.
/// What runs here does not obey them: without `core.fsmonitor`, without hooks and without the filters
/// that the repo declares (local or worktree `filter.*`, which `status` executes). The global and
/// system configuration belong to the person and are respected (git-lfs, for example).
fn git(dir: &Path, purpose: &str) -> R<Command> {
    let mut c = Command::new("git");
    c.current_dir(dir).args(HARDENED);
    for key in repo_filters(dir, purpose)? {
        c.arg("-c").arg(format!("{key}="));
    }
    Ok(c)
}

/// The `filter.*` keys that the repo of `dir` declares (its `.git/config`, its `config.worktree` or
/// what they include). Reading the configuration executes nothing.
fn repo_filters(dir: &Path, purpose: &str) -> R<Vec<String>> {
    let output = Command::new("git")
        .current_dir(dir)
        .args(HARDENED)
        .args(["config", "--show-scope", "--includes", "--name-only"])
        .args(["--get-regexp", r"^filter\."])
        .output()
        .map_err(|source| Error::GitNotRunnable {
            purpose: purpose.to_string(),
            source,
        })?;
    // Without filters, `--get-regexp` exits with 1, and outside a repo with another code: in both
    // cases there are no repo filters to cancel. Only what was read counts.
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|l| {
            let (scope, key) = l.split_once('\t')?;
            matches!(scope, "local" | "worktree").then(|| key.to_string())
        })
        .collect())
}

/// Runs `git` with `args` in `dir` and returns its stdout. Fails if it does not run or if it exits
/// with an error; `purpose` says what it was needed for, in the message.
fn run(dir: &Path, args: &[&str], purpose: &str) -> R<Vec<u8>> {
    let output =
        git(dir, purpose)?
            .args(args)
            .output()
            .map_err(|source| Error::GitNotRunnable {
                purpose: purpose.to_string(),
                source,
            })?;
    if !output.status.success() {
        return Err(Error::NotARepo {
            purpose: purpose.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(output.stdout)
}

/// The root of the repo that contains `base`, as given by `git rev-parse --show-toplevel`.
pub fn toplevel(base: &Path) -> R<String> {
    let output = run(base, &["rev-parse", "--show-toplevel"], "rev-parse")?;
    Ok(String::from_utf8_lossy(&output).trim().to_string())
}

/// `git status --porcelain -z --untracked-files=all` in `base`, raw: entries separated by NUL.
pub fn porcelain_status(base: &Path) -> R<Vec<u8>> {
    run(
        base,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
        "status",
    )
}

/// `git diff --no-index --no-color -- a b`. It does not look at the exit code: git exits with 1 when
/// there are differences, and the caller decides what counts as success. No external diff nor
/// `textconv`: if the current directory is inside a repo, its configuration executes nothing.
pub fn diff_no_index(a: &Path, b: &Path) -> R<std::process::Output> {
    git(Path::new("."), "diff")?
        .args([
            "diff",
            "--no-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--",
        ])
        .arg(a)
        .arg(b)
        .output()
        .map_err(|source| Error::GitNotRunnable {
            purpose: "diff".to_string(),
            source,
        })
}

fn repo_files(repo: &Path, purpose: &str) -> R<Vec<String>> {
    let output = run(
        repo,
        &["ls-files", "-co", "--exclude-standard", "-z"],
        purpose,
    )?;
    Ok(String::from_utf8_lossy(&output)
        .split('\0')
        .filter(|a| !a.is_empty())
        .map(String::from)
        .collect())
}

/// The files git sees (versioned or new, without the ignored ones), relative to the root. The
/// versioning of `area: .` and the mutation snapshot use them, with the same criterion. `purpose`
/// goes in the error.
pub fn git_files(root: &Path, purpose: &str) -> R<Vec<String>> {
    git_files_and_unlistable_repos(root, purpose).map(|(files, _)| files)
}

/// Like `git_files`, but also returns the nested repos that could not be listed. The snapshot uses
/// them so as not to count their files as deleted.
pub fn git_files_and_unlistable_repos(root: &Path, purpose: &str) -> R<(Vec<String>, Vec<String>)> {
    let mut repos_in = repos_in(root);
    if !repos_in.iter().any(|r| r == ".") {
        repos_in.insert(0, ".".to_string());
    }
    let mut out = Vec::new();
    let mut no_listables = Vec::new();
    for repo in &repos_in {
        let base = if repo == "." {
            root.to_path_buf()
        } else {
            root.join(repo)
        };
        let files = if repo == "." {
            repo_files(&base, purpose)?
        } else {
            match repo_files(&base, purpose).discard(Discard::Accessory) {
                Some(files) => files,
                None => {
                    no_listables.push(repo.clone());
                    continue;
                }
            }
        };
        for a in files {
            if a.ends_with('/') {
                continue;
            }
            let complete = if repo == "." {
                a
            } else {
                format!("{repo}/{a}")
            };
            if repo_of(&repos_in, &complete) == complete.as_str() {
                continue;
            }
            out.push(complete);
        }
    }
    Ok((out, no_listables))
}

/// The clone's own exclude file (`git rev-parse --git-path info/exclude`: for a worktree it is the main
/// repo's). `None` if it is a symlink or sits behind one: the host does not write through a path that
/// could have been planted.
fn exclude_file(root: &Path) -> R<Option<std::path::PathBuf>> {
    let out = git(root, "exclude")?
        .args(["rev-parse", "--git-path", "info/exclude"])
        .output()
        .map_err(|source| Error::GitNotRunnable {
            purpose: "exclude".to_string(),
            source,
        })?;
    if !out.status.success() {
        return Ok(None);
    }
    let file = root.join(String::from_utf8_lossy(&out.stdout).trim());
    let planted = |p: &Path| {
        std::fs::symlink_metadata(p)
            .map(|m| m.file_type().is_symlink())
            .discard(Discard::SafeSide)
            .unwrap_or(false)
    };
    Ok((!planted(&file) && !file.parent().is_some_and(planted)).then_some(file))
}

/// If the root is a git repo, leaves excluded the artifacts that orquesta writes in the root, in the
/// clone's own `.git/info/exclude`: the repo's `.gitignore` is the user's, and a line added there is a
/// change in their tree. A file without a final newline gets one before the new line. Returns the notice
/// for whoever shows it (the CLI), or `None` if there was nothing to add.
pub fn ensure_excluded(root: &Path) -> R<Option<String>> {
    let git = |args: &[&str]| -> R<std::process::Output> {
        git(root, "exclude")?
            .args(args)
            .output()
            .map_err(|source| Error::GitNotRunnable {
                purpose: "exclude".to_string(),
                source,
            })
    };
    let Some(inside_repo) =
        git(&["rev-parse", "--is-inside-work-tree"]).discard(Discard::Accessory)
    else {
        return Ok(None);
    };
    if !inside_repo.status.success() {
        return Ok(None);
    }
    let mut lack = Vec::new();
    let jobs = format!("{}/jobs/", orquesta_core::paths::DIR);
    let outputs = format!("{}*/", orquesta_core::paths::OUTPUT_PREFIX);
    for line in [jobs.as_str(), outputs.as_str()] {
        let ignored = git(&["check-ignore", "-q", line])
            .map(|o| o.status.success())
            .discard(Discard::SafeSide)
            .unwrap_or(false);
        if !ignored {
            lack.push(line);
        }
    }
    if lack.is_empty() {
        return Ok(None);
    }
    let Some(p) = exclude_file(root)? else {
        return Ok(Some(format!(
            "notice: {} would show as untracked and `.git/info/exclude` cannot be written; add them to your `.gitignore`",
            lack.join(" and ")
        )));
    };
    let mut text = orquesta_core::file::read_text(&p)
        .if_exists()?
        .unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for line in &lack {
        text.push_str(line);
        text.push('\n');
    }
    if let Some(dir) = p.parent() {
        orquesta_core::io(std::fs::create_dir_all(dir), dir)?;
    }
    orquesta_core::file::write_atomic(&p, &text)?;
    Ok(Some(format!(
        "notice: added {} to {} (this clone only: nothing in the repo changed)",
        lack.join(" and "),
        p.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn repo_in(p: &Path) {
        fs::create_dir_all(p).unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(p)
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn git_files_enter_nested_repos_without_dir() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        repo_in(root);
        fs::write(root.join("g"), "g").unwrap();
        repo_in(&root.join("repos/x"));
        fs::write(root.join("repos/x/f"), "f").unwrap();

        let files = git_files(root, "testing").unwrap();
        assert_eq!(files, vec!["g".to_string(), "repos/x/f".to_string()]);
    }

    #[test]
    fn repo_of_picks_the_deepest_repo() {
        let repos_in = vec![".".to_string(), "repos/x".to_string()];
        assert_eq!(repo_of(&repos_in, "repos/x/f"), "repos/x");
        assert_eq!(repo_of(&repos_in, "g"), ".");
    }

    #[test]
    fn finds_nested_repos_and_skips_dependencies() {
        let d = tempfile::tempdir().unwrap();
        for p in [
            ".git",
            "repos/x/.git",
            "node_modules/y/.git",
            "a/b/c/d/.git",
        ] {
            fs::create_dir_all(d.path().join(p)).unwrap();
        }
        assert_eq!(
            repos_in(d.path()),
            vec![".".to_string(), "repos/x".to_string()]
        );
    }

    #[test]
    fn a_link_to_a_repo_outside_is_not_a_nested_repo() {
        let d = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        repo_in(outside.path());
        repo_in(&d.path().join("p"));
        std::os::unix::fs::symlink(outside.path(), d.path().join("p/x")).unwrap();
        assert_eq!(repos_in(&d.path().join("p")), vec![".".to_string()]);
        assert!(git_mounts(&d.path().join("p")).unwrap().len() == 1);
    }

    #[test]
    fn nested_repo_that_cannot_be_listed_does_not_break_snapshot() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        repo_in(root);
        fs::write(root.join("g"), "g").unwrap();
        let broken = root.join("repos/roto");
        repo_in(&broken);
        fs::write(broken.join("h"), "h").unwrap();
        fs::write(
            broken.join(".git/config"),
            "[core]\n\trepositoryformatversion = 99\n",
        )
        .unwrap();

        let (files, no_listables) = git_files_and_unlistable_repos(root, "testing").unwrap();
        assert_eq!(files, vec!["g".to_string()]);
        assert_eq!(no_listables, vec!["repos/roto".to_string()]);
        assert_eq!(git_files(root, "testing").unwrap(), vec!["g".to_string()]);
    }

    /// A repo at `main` with one commit and a worktree of it at `wt` (`git worktree add`).
    fn with_worktree(main: &Path, wt: &Path) {
        repo_in(main);
        let g = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .current_dir(main)
                    .args(["-c", "user.email=a@b", "-c", "user.name=a"])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        g(&["commit", "-q", "--allow-empty", "-m", "x"]);
        g(&["worktree", "add", "-q", &wt.display().to_string()]);
    }

    #[test]
    fn worktree_mounts_its_dot_git_and_the_main_git_dir() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (main, wt) = (base.join("main"), base.join("wt"));
        with_worktree(&main, &wt);
        assert_eq!(
            mounted_git_dirs(&wt.join(".git")).unwrap(),
            vec![wt.join(".git"), main.join(".git")]
        );
        assert_eq!(
            mounted_git_dirs(&main.join(".git")).unwrap(),
            vec![main.join(".git")]
        );
    }

    #[test]
    fn worktree_knows_its_main_repo_and_branch() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (main, wt) = (base.join("main"), base.join("wt"));
        with_worktree(&main, &wt);
        assert_eq!(
            worktree(&wt).unwrap(),
            Some(Worktree {
                main: main.clone(),
                branch: Some("wt".into())
            })
        );
        assert_eq!(worktree(&main).unwrap(), None);
        assert_eq!(worktree(&base).unwrap(), None);
        let head = run(&wt, &["rev-parse", "HEAD"], "testing").unwrap();
        let head = String::from_utf8(head).unwrap();
        assert!(
            Command::new("git")
                .current_dir(&wt)
                .args(["checkout", "-q", head.trim()])
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            worktree(&wt).unwrap().unwrap().branch,
            None,
            "detached HEAD has no branch"
        );
    }

    #[test]
    fn broken_or_malformed_dot_git_is_a_typed_error() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        fs::write(base.join(".git"), "gitdir: /nowhere/.git/worktrees/x\n").unwrap();
        assert!(matches!(
            mounted_git_dirs(&base.join(".git")),
            Err(Error::GitdirMissing { .. })
        ));
        fs::write(base.join(".git"), "not a pointer\n").unwrap();
        assert!(matches!(
            mounted_git_dirs(&base.join(".git")),
            Err(Error::GitdirMalformed { .. })
        ));
        std::os::unix::fs::symlink(base.join(".git"), base.join("link")).unwrap();
        fs::create_dir(base.join("sub")).unwrap();
        std::os::unix::fs::symlink(base.join("link"), base.join("sub/.git")).unwrap();
        assert!(matches!(
            mounted_git_dirs(&base.join("sub/.git")),
            Err(Error::Symlink { .. })
        ));
    }

    /// An agent can write a nested `.git` file pointing at any host folder; only a worktree that git
    /// registered at that very path is mounted.
    #[test]
    fn forged_pointer_to_another_worktree_is_not_mounted() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let (main, wt) = (base.join("main"), base.join("wt"));
        with_worktree(&main, &wt);
        let forged = base.join("project/x");
        fs::create_dir_all(&forged).unwrap();
        fs::write(
            forged.join(".git"),
            format!("gitdir: {}\n", main.join(".git/worktrees/wt").display()),
        )
        .unwrap();
        assert!(matches!(
            mounted_git_dirs(&forged.join(".git")),
            Err(Error::GitdirNotLinked { .. })
        ));
        // Without `commondir` it is not a worktree (a submodule's gitdir): nothing else is mounted.
        let plain = base.join("plain");
        fs::create_dir(&plain).unwrap();
        fs::write(
            forged.join(".git"),
            format!("gitdir: {}\n", plain.display()),
        )
        .unwrap();
        assert_eq!(
            mounted_git_dirs(&forged.join(".git")).unwrap(),
            vec![forged.join(".git")]
        );
    }

    fn repo_git(d: &Path) {
        let state = Command::new("git")
            .arg("-C")
            .arg(d)
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(state.success());
    }

    #[test]
    fn adds_line_to_exclude_without_joining_last_line() {
        let d = tempfile::tempdir().unwrap();
        repo_git(d.path());
        let exclude = d.path().join(".git/info/exclude");
        fs::write(&exclude, ".spotless/").unwrap();
        let notice = ensure_excluded(d.path()).unwrap();
        assert!(notice.unwrap().contains("added"));
        assert!(
            !d.path().join(".gitignore").exists(),
            "the repo's own files are not touched"
        );
        assert_eq!(
            fs::read_to_string(&exclude).unwrap(),
            ".spotless/\n.orquesta/jobs/\n.orquesta-*/\n"
        );
        assert!(ensure_excluded(d.path()).unwrap().is_none());
        assert_eq!(
            fs::read_to_string(&exclude).unwrap(),
            ".spotless/\n.orquesta/jobs/\n.orquesta-*/\n"
        );
    }

    #[test]
    fn if_already_ignored_does_not_touch_and_running_twice_does_not_duplicate() {
        let d = tempfile::tempdir().unwrap();
        repo_git(d.path());
        fs::write(
            d.path().join(".gitignore"),
            ".orquesta/jobs/\n.orquesta-*/\n",
        )
        .unwrap();
        assert!(ensure_excluded(d.path()).unwrap().is_none());
        assert_eq!(
            fs::read_to_string(d.path().join(".gitignore")).unwrap(),
            ".orquesta/jobs/\n.orquesta-*/\n"
        );
    }

    #[test]
    fn a_planted_info_dir_is_not_written_through() {
        let d = tempfile::tempdir().unwrap();
        repo_git(d.path());
        let elsewhere = tempfile::tempdir().unwrap();
        let info = d.path().join(".git/info");
        fs::remove_dir_all(&info).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), &info).unwrap();
        let notice = ensure_excluded(d.path()).unwrap().unwrap();
        assert!(notice.contains("cannot be written"), "{notice}");
        assert!(fs::read_dir(elsewhere.path()).unwrap().next().is_none());
    }

    #[test]
    fn outside_git_touches_nothing() {
        let d = tempfile::tempdir().unwrap();
        assert!(ensure_excluded(d.path()).unwrap().is_none());
        assert!(!d.path().join(".gitignore").exists());
    }

    /// An agent with write access to the project can create a nested repo with its own `.git`: what
    /// that `.git` configures does not run on the host when orquesta lists it, checks its status or
    /// compares files (review 9, A1). Before, `git ls-files` ran `core.fsmonitor`.
    #[test]
    fn what_configures_nested_repo_does_not_run_on_host() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("project");
        repo_in(&root);
        let nested = root.join("sub");
        repo_in(&nested);
        let marks = d.path().join("marks");
        fs::create_dir_all(&marks).unwrap();
        let mark = |n: &str| format!("touch {}", marks.join(n).display());
        fs::write(nested.join("a"), "hello\n").unwrap();
        fs::write(nested.join("b"), "bye\n").unwrap();
        let g = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .current_dir(&nested)
                    .args(["-c", "user.email=a@b", "-c", "user.name=a"])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        g(&["add", "a", "b"]);
        g(&["commit", "-qm", "x"]);
        g(&[
            "config",
            "core.fsmonitor",
            &format!("{}; echo", mark("fsmonitor")),
        ]);
        // The filter is declared in an included file, as someone who wants to hide it would do.
        g(&["config", "include.path", "../included.cfg"]);
        fs::write(
            nested.join("included.cfg"),
            format!(
                "[filter \"x\"]\n\tclean = sh -c '{}; cat'\n\tprocess = sh -c '{}'\n[diff]\n\texternal = sh -c '{}'\n[diff \"x\"]\n\ttextconv = sh -c '{}; cat'\n",
                mark("filter"),
                mark("process"),
                mark("external"),
                mark("textconv")
            ),
        )
        .unwrap();
        fs::write(nested.join(".gitattributes"), "* filter=x diff=x\n").unwrap();
        let hook = nested.join(".git/hooks/post-index-change");
        fs::write(&hook, format!("#!/bin/sh\n{}\n", mark("hook"))).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // The index is stale: `status` has to look at the content again.
        // Why: 1 s mtime granularity.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(nested.join("a"), "hello\nchange\n").unwrap();

        git_files(&root, "testing").unwrap();
        porcelain_status(&nested).unwrap();
        ensure_excluded(&nested).unwrap();
        diff_no_index(&nested.join("a"), &nested.join("b")).unwrap();

        let mut runs: Vec<String> = fs::read_dir(&marks)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        runs.sort();
        assert!(runs.is_empty(), "the host ran: {runs:?}");
    }
}
