//! Writing under a folder that an agent could also write into, with the same rule as reading
//! (`super`): the host opens every folder **relative** to the one before it with `O_NOFOLLOW`, so a
//! symlink planted in any path segment is an error, never a detour out of `base`. The text goes to
//! a temporary file in the target's folder and is published with `renameat` (or `linkat`, which
//! refuses to replace): the target holds either the old text or the new, never half of it. A link
//! that sits where the target goes is replaced as a link, not written through.

use super::{Rejection, open_in, reject, segments};
use crate::R;
use crate::error::Error;
use std::ffi::{CString, OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| reject(Rejection::LeavesBase))
}

fn make_dir(dir: &fs::File, name: &OsStr) -> io::Result<()> {
    let c = c_name(name)?;
    // SAFETY: `dir` is an open descriptor that lives for the call and `c` is a valid C string.
    if unsafe { libc::mkdirat(dir.as_raw_fd(), c.as_ptr(), 0o755) } < 0 {
        let e = io::Error::last_os_error();
        // A folder that is already there is fine; a link there fails the `O_NOFOLLOW` open next.
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(e);
        }
    }
    Ok(())
}

/// The folder that holds the last path segment of `rel`, created segment by segment when missing and
/// never entered through a link, and that last name.
fn parent_creating<'a>(base: &Path, rel: &'a Path) -> io::Result<(fs::File, &'a OsStr)> {
    let segments = segments(rel)?;
    let (last, dirs) = segments
        .split_last()
        .ok_or_else(|| reject(Rejection::LeavesBase))?;
    let mut dir = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(base)?;
    for d in dirs {
        make_dir(&dir, d)?;
        dir = open_in(
            &dir,
            d,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        )?;
    }
    Ok((dir, last))
}

fn create_new(dir: &fs::File, name: &OsStr) -> io::Result<fs::File> {
    let c = c_name(name)?;
    // SAFETY: as in `open_in`; the mode is only read because of `O_CREAT`.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            c.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o644 as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by `openat` and nobody else owns it.
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}

fn unlink(dir: &fs::File, name: &CString) {
    // SAFETY: valid descriptor and C string. A temporary that cannot be removed is only a hidden file
    // the listings ignore, so the result is not looked at.
    let _ = unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) };
}

/// Moves `tmp` to `last`: replacing what is there, or, without `overwrite`, only if nothing is.
/// `false` means something was there and nothing was written.
fn publish(dir: &fs::File, tmp: &OsStr, last: &OsStr, overwrite: bool) -> io::Result<bool> {
    let (from, to) = (c_name(tmp)?, c_name(last)?);
    let fd = dir.as_raw_fd();
    // SAFETY: `dir` lives for the call and both names are valid C strings.
    let r = unsafe {
        if overwrite {
            libc::renameat(fd, from.as_ptr(), fd, to.as_ptr())
        } else {
            libc::linkat(fd, from.as_ptr(), fd, to.as_ptr(), 0)
        }
    };
    if r == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    if !overwrite && e.kind() == io::ErrorKind::AlreadyExists {
        return Ok(false);
    }
    Err(e)
}

fn write_io(base: &Path, rel: &Path, text: &str, overwrite: bool) -> io::Result<bool> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let (dir, last) = parent_creating(base, rel)?;
    let mut tmp = OsString::from(".");
    tmp.push(last);
    tmp.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = create_new(&dir, &tmp)?;
    let done = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| publish(&dir, &tmp, last, overwrite));
    // With `overwrite` the temporary was renamed away; otherwise (linked, refused, or failed) it is
    // still there. Removing a name that is gone is harmless.
    unlink(&dir, &c_name(&tmp)?);
    done
}

/// Writes `text` to `rel` under `base`, creating its folders, without following a symlink in any path
/// segment. Without `overwrite` an existing file is left alone and the answer is `false`.
pub fn write_text(base: &Path, rel: impl AsRef<Path>, text: &str, overwrite: bool) -> R<bool> {
    let rel = rel.as_ref();
    write_io(base, rel, text, overwrite).map_err(|source| Error::Io {
        path: base.join(rel),
        source,
    })
}

fn delete_io(base: &Path, rel: &Path) -> io::Result<bool> {
    let (dir, last) = super::parent(base, rel)?;
    let c = c_name(last)?;
    // SAFETY: `dir` is an open descriptor that lives for the call and `c` is a valid C string. With
    // flags 0, `unlinkat` removes a file or a link itself (never what the link points to) and refuses a folder.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), 0) } < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::NotFound {
            Ok(false)
        } else {
            Err(e)
        };
    }
    Ok(true)
}

/// Deletes the file `rel` under `base` without following a symlink in any folder of the path. A link
/// in the last segment is removed as a link. `false` if there was nothing to delete.
pub fn delete_file(base: &Path, rel: impl AsRef<Path>) -> R<bool> {
    let rel = rel.as_ref();
    delete_io(base, rel).map_err(|source| Error::Io {
        path: base.join(rel),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn dirs() -> (tempfile::TempDir, tempfile::TempDir) {
        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap())
    }

    fn fails<T>(r: R<T>) -> bool {
        use crate::{Discard, Discardable};
        r.discard(Discard::NotTheShape).is_none()
    }

    fn left_over(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn creates_the_folders_and_writes_the_file() {
        let (b, _) = dirs();
        assert!(write_text(b.path(), ".orquesta/intents/a.yaml", "x: 1\n", false).unwrap());
        let d = b.path().join(".orquesta/intents");
        assert_eq!(fs::read_to_string(d.join("a.yaml")).unwrap(), "x: 1\n");
        assert_eq!(left_over(&d), ["a.yaml"], "no temporary file is left");
    }

    #[test]
    fn without_overwrite_an_existing_file_is_left_alone() {
        let (b, _) = dirs();
        write_text(b.path(), "a.yaml", "old", false).unwrap();
        assert!(!write_text(b.path(), "a.yaml", "new", false).unwrap());
        assert_eq!(fs::read_to_string(b.path().join("a.yaml")).unwrap(), "old");
        assert!(write_text(b.path(), "a.yaml", "new", true).unwrap());
        assert_eq!(fs::read_to_string(b.path().join("a.yaml")).unwrap(), "new");
        assert_eq!(left_over(b.path()), ["a.yaml"]);
    }

    #[test]
    fn a_link_where_the_file_goes_is_replaced_not_written_through() {
        let (b, outside) = dirs();
        let secret = outside.path().join("secret");
        fs::write(&secret, "KEY").unwrap();
        symlink(&secret, b.path().join("a.yaml")).unwrap();
        for overwrite in [false, true] {
            write_text(b.path(), "a.yaml", "mine", overwrite).unwrap();
            assert_eq!(fs::read_to_string(&secret).unwrap(), "KEY");
        }
        assert_eq!(fs::read_to_string(b.path().join("a.yaml")).unwrap(), "mine");
    }

    #[test]
    fn a_link_in_a_folder_segment_is_an_error_and_writes_nothing_outside() {
        let (b, outside) = dirs();
        fs::create_dir(b.path().join(".orquesta")).unwrap();
        symlink(outside.path(), b.path().join(".orquesta/intents")).unwrap();
        assert!(fails(write_text(
            b.path(),
            ".orquesta/intents/a.yaml",
            "x",
            true
        )));
        assert!(left_over(outside.path()).is_empty());
        symlink(outside.path(), b.path().join("top")).unwrap();
        assert!(fails(write_text(b.path(), "top/a.yaml", "x", true)));
        assert!(left_over(outside.path()).is_empty());
    }

    #[test]
    fn a_path_that_leaves_the_base_is_an_error() {
        let (b, outside) = dirs();
        let up = format!(
            "../{}/a",
            outside.path().file_name().unwrap().to_string_lossy()
        );
        assert!(fails(write_text(b.path(), up, "x", true)));
        assert!(fails(write_text(
            b.path(),
            outside.path().join("a"),
            "x",
            true
        )));
        assert!(left_over(outside.path()).is_empty());
    }

    #[test]
    fn deletes_a_file_and_says_false_when_there_is_none() {
        let (b, _) = dirs();
        write_text(b.path(), "a/b.yaml", "x", false).unwrap();
        assert!(delete_file(b.path(), "a/b.yaml").unwrap());
        assert!(!b.path().join("a/b.yaml").exists());
        assert!(!delete_file(b.path(), "a/b.yaml").unwrap());
    }

    #[test]
    fn delete_does_not_go_through_a_link_in_the_path_nor_follow_the_last_one() {
        let (b, outside) = dirs();
        fs::write(outside.path().join("f"), "keep").unwrap();
        symlink(outside.path(), b.path().join("d")).unwrap();
        assert!(fails(delete_file(b.path(), "d/f")));
        assert!(outside.path().join("f").exists());
        symlink(outside.path().join("f"), b.path().join("l")).unwrap();
        assert!(delete_file(b.path(), "l").unwrap());
        assert!(
            outside.path().join("f").exists(),
            "the target of the link stays"
        );
    }

    #[test]
    fn delete_refuses_a_folder() {
        let (b, _) = dirs();
        fs::create_dir(b.path().join("d")).unwrap();
        assert!(fails(delete_file(b.path(), "d")));
    }
}
