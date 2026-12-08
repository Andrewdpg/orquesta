//! Symlinks that leave the project (e.g. a git worktree's `node_modules -> ../repo/node_modules`).
//! Only the project is mounted in the containers, so inside them such a link points to nothing.
//!
//! - A run that can write through the link (the whole project: baselines, checks, an author without
//!   `writes`; or a `writes` folder that contains the link) fails before launching, naming the links:
//!   `pnpm install` through a dangling link fails with errors that do not name it ("File exists").
//! - Any other run (reviews, audits, research) is launched. The link's target is mounted read-only
//!   at its same path only if the person allowed it from the project page, for that link and that
//!   exact target. An agent can create new links in what it writes; without that acceptance the next
//!   launch would mount whatever they point to (`~/.ssh`), so a link nobody accepted just dangles.
//!   The acceptance lives in the app's trust registry, outside the project (see `crate::trust`).

use crate::container::{Mounts, Writes};
use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// A symlink of the project whose target is outside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "OutsideLink"))]
pub struct Outside {
    /// The link, relative to the project.
    pub link: String,
    /// Its canonical target on the host.
    pub target: String,
    /// The person allowed runs that do not write it to read that target.
    pub readable: bool,
}

/// The project's links that leave it, with whether their target may be read.
pub fn list(root: &Path) -> R<Vec<Outside>> {
    let root = canonical(root)?;
    with_acceptance(&root, find(&root))
}

fn with_acceptance(root: &Path, found: Vec<(PathBuf, PathBuf)>) -> R<Vec<Outside>> {
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let accepted = crate::trust::readable_links(root)?;
    Ok(found
        .into_iter()
        .map(|(l, t)| Outside {
            // A name that is not UTF-8 is never readable: its lossy text could match another target.
            readable: matches!((l.to_str(), t.to_str()), (Some(l), Some(t)) if accepted.get(l).map(String::as_str) == Some(t)),
            link: l.display().to_string(),
            target: t.display().to_string(),
        })
        .collect())
}

/// The mounts of a launch: an error if the run can write through a link that leaves the project;
/// otherwise `m` plus the accepted targets, read-only at their same path.
pub(crate) fn mounts(root: &Path, m: &Mounts) -> R<Mounts> {
    let found = find(root);
    let through: Vec<_> = found
        .iter()
        .filter(|(l, _)| writes_through(root, &m.writes, l))
        .collect();
    if !through.is_empty() {
        let links = through
            .iter()
            .map(|(l, t)| format!("  {} -> {}", l.display(), t.display()))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(Error::LinksOutsideProject { links });
    }
    let mut out = m.clone();
    for o in with_acceptance(root, found)? {
        if o.readable && !out.reads.iter().any(|r| *r == Path::new(&o.target)) {
            out.reads.push(PathBuf::from(o.target));
        }
    }
    Ok(out)
}

/// Whether a run with `writes` can write through `link` (relative to `root`).
fn writes_through(root: &Path, writes: &Writes, link: &Path) -> bool {
    match writes {
        Writes::WholeProject => true,
        Writes::Only(dirs) => dirs.iter().any(|d| {
            let d = d
                .strip_prefix(root)
                .discard(Discard::NotTheShape)
                .unwrap_or(d);
            link.starts_with(d)
        }),
    }
}

/// Allows runs that do not write `link` to read its current target. Only a link the scan reports,
/// and never a target that holds the project or lies inside a `.git`.
pub fn allow_reading(root: &Path, link: &str) -> R<()> {
    let root = canonical(root)?;
    let (rel, target) = reported(&root, link)?;
    let refuse = || Error::LinkNotReadable {
        link: link.to_string(),
        target: target.clone(),
    };
    if root.starts_with(&target) || target.components().any(|c| c.as_os_str() == ".git") {
        return Err(refuse());
    }
    let (Some(l), Some(t)) = (rel.to_str(), target.to_str()) else {
        return Err(refuse());
    };
    crate::trust::allow_link(&root, l, t)
}

/// Replaces `link` with a real folder: it deletes the link itself, never its target, and leaves an
/// empty folder in its place if the target was a folder (the environment fills it, e.g.
/// `pnpm install`). Only a link the scan reports.
pub fn replace(root: &Path, link: &str) -> R<()> {
    let root = canonical(root)?;
    let (rel, target) = reported(&root, link)?;
    // No folder on the way is a link (an agent could have swapped one since the scan): deleting
    // would otherwise follow it out of the project.
    let parent = rel.parent().unwrap_or(Path::new(""));
    let p =
        crate::container::without_links(&root, parent)?.join(rel.file_name().unwrap_or_default());
    let is_link = std::fs::symlink_metadata(&p)
        .map_err(|source| orquesta_core::Error::Io {
            path: p.clone(),
            source,
        })?
        .file_type()
        .is_symlink();
    if !is_link {
        return Err(Error::LinkNotReported {
            link: link.to_string(),
        });
    }
    orquesta_core::file::delete_if_exists(&p)?;
    if target.is_dir() {
        orquesta_core::io(std::fs::create_dir(&p), &p)?;
    }
    Ok(())
}

/// The link and its target, if the scan reports `link`.
fn reported(root: &Path, link: &str) -> R<(PathBuf, PathBuf)> {
    find(root)
        .into_iter()
        .find(|(l, _)| l == Path::new(link))
        .ok_or_else(|| Error::LinkNotReported {
            link: link.to_string(),
        })
}

fn canonical(root: &Path) -> R<PathBuf> {
    root.canonicalize().map_err(|source| Error::Canonicalize {
        path: root.to_path_buf(),
        source,
    })
}

/// Every symlink in `root` (up to 3 levels, without entering `.git` or a folder the project's
/// `.gitignore` / `.git/info/exclude` ignores: a `.venv` is not project content) whose target exists on the host but outside `root`, relative to it, with its canonical target.
/// A link that already dangles on the host is not reported: it is broken everywhere, not only in
/// the container.
fn find(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    fn walk(
        dir: &Path,
        level: usize,
        root: &Path,
        ignored: &ignore::gitignore::Gitignore,
        out: &mut Vec<(PathBuf, PathBuf)>,
    ) {
        // What the host cannot list, the container (same user) cannot either: nothing to report there.
        let Some(Some(entries)) = orquesta_core::file::list(dir)
            .if_exists()
            .discard(Discard::Accessory)
        else {
            return;
        };
        for e in entries {
            let p = e.path();
            let Some(ft) = e.file_type().discard(Discard::Accessory) else {
                continue;
            };
            if ft.is_symlink() {
                // A target that does not resolve dangles on the host too: not this check's business.
                if let Some(t) = p.canonicalize().discard(Discard::Accessory)
                    && !t.starts_with(root)
                    && let Some(rel) = p.strip_prefix(root).discard(Discard::NotTheShape)
                {
                    out.push((rel.to_path_buf(), t));
                }
            } else if ft.is_dir()
                && level < 3
                && e.file_name() != ".git"
                && !ignored.matched(&p, true).is_ignore()
            {
                walk(&p, level + 1, root, ignored, out);
            }
        }
    }
    // A link is reported even if ignored (`node_modules -> ..` is usually ignored and is the case
    // this module exists for); what an ignore rule stops is entering the folder.
    // ponytail: root-level rules only; nested .gitignore files are not read.
    let mut b = ignore::gitignore::GitignoreBuilder::new(root);
    for f in [root.join(".gitignore"), root.join(".git/info/exclude")] {
        // A missing or unreadable file means no rules from it.
        drop(b.add(f));
    }
    let ignored = b
        .build()
        .discard(Discard::Accessory)
        .unwrap_or_else(ignore::gitignore::Gitignore::empty);
    let mut out = Vec::new();
    walk(root, 0, root, &ignored, &mut out);
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    /// A project `p` with `node_modules -> ../other/node_modules` and an app home of its own.
    fn worktree() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        orquesta_core::state::set_thread_home(Some(d.path().join("home")));
        let outside_dir = d.path().join("other/node_modules");
        fs::create_dir_all(&outside_dir).unwrap();
        fs::create_dir_all(d.path().join("p/src/deep")).unwrap();
        let root = d.path().join("p").canonicalize().unwrap();
        symlink("../other/node_modules", root.join("node_modules")).unwrap();
        (d, root, outside_dir.canonicalize().unwrap())
    }

    fn read_only() -> Mounts {
        Mounts::with(Writes::Only(vec![PathBuf::from(".orquesta-review/x")]))
    }

    #[test]
    fn ignored_folders_are_not_entered_but_an_ignored_link_is_reported() {
        let (_d, root, target) = worktree();
        fs::write(root.join(".gitignore"), ".venv\nnode_modules\n").unwrap();
        fs::create_dir_all(root.join(".venv/bin")).unwrap();
        symlink(&target, root.join(".venv/bin/python")).unwrap();
        assert_eq!(find(&root), vec![(PathBuf::from("node_modules"), target)]);
    }

    #[test]
    fn links_leaving_project_are_reported_inner_and_dangling_ones_are_not() {
        let (_d, root, target) = worktree();
        symlink("deep", root.join("src/inner")).unwrap();
        symlink("/nowhere/at/all", root.join("dangling")).unwrap();
        assert_eq!(
            find(&root),
            vec![(PathBuf::from("node_modules"), target.clone())]
        );
        let l = list(&root).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].link.as_str(), l[0].readable), ("node_modules", false));
        assert_eq!(l[0].target, target.display().to_string());
    }

    #[test]
    fn writers_fail_naming_the_link_and_readers_launch() {
        let (_d, root, _) = worktree();
        for w in [Writes::WholeProject, Writes::Only(vec![root.clone()])] {
            match mounts(&root, &Mounts::with(w)) {
                Err(e) => assert!(e.to_string().contains("node_modules ->"), "{e}"),
                Ok(_) => panic!("a run that writes through the link must not launch"),
            }
        }
        // Writing elsewhere, or not at all, launches; the target is not mounted without acceptance.
        let m = mounts(
            &root,
            &Mounts::with(Writes::Only(vec![PathBuf::from("src")])),
        )
        .unwrap();
        assert!(m.reads.is_empty());
        assert!(mounts(&root, &read_only()).unwrap().reads.is_empty());
    }

    #[test]
    fn only_the_accepted_link_and_target_are_mounted() {
        let (d, root, target) = worktree();
        allow_reading(&root, "node_modules").unwrap();
        assert!(list(&root).unwrap()[0].readable);
        assert_eq!(
            mounts(&root, &read_only()).unwrap().reads,
            vec![target.clone()]
        );
        // Writers still fail: read-only access to the target does not make writing through it work.
        assert!(mounts(&root, &Mounts::with(Writes::WholeProject)).is_err());
        // A new link (as an agent could create) to somewhere else is not mounted.
        let secret = d.path().join("secret");
        fs::create_dir(&secret).unwrap();
        symlink(&secret, root.join("src/peek")).unwrap();
        assert_eq!(mounts(&root, &read_only()).unwrap().reads, vec![target]);
        // Nor the accepted link once it points elsewhere.
        fs::remove_file(root.join("node_modules")).unwrap();
        symlink(&secret, root.join("node_modules")).unwrap();
        assert!(mounts(&root, &read_only()).unwrap().reads.is_empty());
    }

    #[test]
    fn targets_holding_the_project_or_inside_git_are_not_allowed() {
        let (d, root, _) = worktree();
        symlink("..", root.join("up")).unwrap();
        fs::create_dir_all(d.path().join("repo/.git/objects")).unwrap();
        symlink(d.path().join("repo/.git/objects"), root.join("objs")).unwrap();
        for l in ["up", "objs"] {
            assert!(
                matches!(allow_reading(&root, l), Err(Error::LinkNotReadable { .. })),
                "{l}"
            );
        }
        assert!(matches!(
            allow_reading(&root, "src"),
            Err(Error::LinkNotReported { .. })
        ));
    }

    #[test]
    fn replacing_deletes_only_the_link_and_leaves_a_folder() {
        let (_d, root, target) = worktree();
        fs::write(target.join("kept"), "x").unwrap();
        replace(&root, "node_modules").unwrap();
        let md = fs::symlink_metadata(root.join("node_modules")).unwrap();
        assert!(md.is_dir() && !md.file_type().is_symlink());
        assert!(target.join("kept").exists(), "the target must survive");
        assert!(find(&root).is_empty());
        // What the scan does not report is not touched.
        assert!(matches!(
            replace(&root, "src"),
            Err(Error::LinkNotReported { .. })
        ));
        assert!(matches!(
            replace(&root, "../other"),
            Err(Error::LinkNotReported { .. })
        ));
        assert!(root.join("src/deep").is_dir());
    }
}
