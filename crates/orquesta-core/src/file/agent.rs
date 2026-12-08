//! What an agent could write: files under a folder that the container mounts writable, or under the
//! project. The host never opens them by path: it opens them **relative** to a trusted folder
//! (`base`, which the host created), path segment by path segment with `openat(O_NOFOLLOW)`. A
//! symlink in any path segment is an error (`ELOOP`/`ENOTDIR`), not a detour; a FIFO or a device
//! does not block (`O_NONBLOCK`) and is rejected for not being a regular file; whatever exceeds the
//! cap is not read in full. As the descriptor that is read is the same one that was checked, there
//! is no window between checking and using.

mod write;
pub use write::{delete_file, write_text};

use super::FileRead;
use crate::R;
use crate::error::Error;
use std::ffi::{CString, OsStr};
use std::fs;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path};

/// The default cap on what the host reads from an agent: what goes into a prompt, a view or a
/// request. A larger file is an error, not text silently truncated.
pub const CAP: u64 = 8 * 1024 * 1024;

/// Why reading something from the agent was rejected. It goes inside the `io::Error` so that the
/// caller decides by the reason and not by the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// A symlink in some path segment.
    Link,
    /// A directory, a FIFO, a device: not a regular file.
    NotRegular,
    /// An absolute path, one with `..`, empty, or with a null byte.
    LeavesBase,
    /// Larger than the requested cap.
    ExceedsCap,
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Rejection::Link => "is a symbolic link (an agent may have planted it)",
            Rejection::NotRegular => "is not a regular file",
            Rejection::LeavesBase => "the path leaves the folder",
            Rejection::ExceedsCap => "exceeds the size cap",
        })
    }
}

impl std::error::Error for Rejection {}

fn reject(r: Rejection) -> io::Error {
    let kind = match r {
        Rejection::ExceedsCap => io::ErrorKind::InvalidData,
        _ => io::ErrorKind::InvalidInput,
    };
    io::Error::new(kind, r)
}

/// The reason for an error from this module, if it was a rejection and not a common I/O failure.
pub fn rejection(e: &io::Error) -> Option<Rejection> {
    if e.raw_os_error() == Some(libc::ELOOP) {
        return Some(Rejection::Link);
    }
    e.get_ref()?.downcast_ref::<Rejection>().copied()
}

/// Opens `name` inside `dir` without following a symlink in the last path segment.
fn open_in(dir: &fs::File, name: &OsStr, flags: libc::c_int) -> io::Result<fs::File> {
    let c = CString::new(name.as_bytes()).map_err(|_| reject(Rejection::LeavesBase))?;
    // SAFETY: `dir` is an open descriptor that lives for the duration of the call and `c` is a
    // valid C string; `openat` retains neither of them.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), c.as_ptr(), flags | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a descriptor just returned by `openat` that nobody else owns.
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}

/// The path segments of `rel`: only normal names. An absolute path or one with `..` leaves the base.
fn segments(rel: &Path) -> io::Result<Vec<&OsStr>> {
    let mut v = Vec::new();
    for c in rel.components() {
        match c {
            Component::Normal(n) => v.push(n),
            Component::CurDir => {}
            _ => return Err(reject(Rejection::LeavesBase)),
        }
    }
    Ok(v)
}

/// The folder that contains the last path segment of `rel` under `base` (opened without following
/// symlinks in any intermediate path segment) and the name of that last path segment.
fn parent<'a>(base: &Path, rel: &'a Path) -> io::Result<(fs::File, &'a OsStr)> {
    let segments = segments(rel)?;
    let (last, dirs) = segments
        .split_last()
        .ok_or_else(|| reject(Rejection::LeavesBase))?;
    let mut dir = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(base)?;
    for d in dirs {
        dir = open_in(
            &dir,
            d,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        )?;
    }
    Ok((dir, last))
}

fn require_regular(f: fs::File) -> io::Result<fs::File> {
    if f.metadata()?.is_file() {
        Ok(f)
    } else {
        Err(reject(Rejection::NotRegular))
    }
}

/// The regular file `rel` under `base`, opened without following symlinks in any path segment.
fn open(base: &Path, rel: &Path) -> io::Result<fs::File> {
    let (dir, last) = parent(base, rel)?;
    require_regular(open_in(
        &dir,
        last,
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK,
    )?)
}

/// The target of a symlink as text, without following it (the same as git stores as content).
fn read_link(dir: &fs::File, name: &OsStr) -> io::Result<Vec<u8>> {
    let c = CString::new(name.as_bytes()).map_err(|_| reject(Rejection::LeavesBase))?;
    let mut buf = vec![0u8; 4096];
    // SAFETY: `dir` lives for the duration of the call, `c` is a valid C string and `buf` has the
    // length passed to it.
    let n = unsafe {
        libc::readlinkat(
            dir.as_raw_fd(),
            c.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(n as usize);
    Ok(buf)
}

fn read_open(mut f: fs::File, cap: u64) -> io::Result<Vec<u8>> {
    let mut v = Vec::new();
    f.by_ref().take(cap + 1).read_to_end(&mut v)?;
    if v.len() as u64 > cap {
        return Err(reject(Rejection::ExceedsCap));
    }
    Ok(v)
}

fn bytes_io(base: &Path, rel: &Path, cap: u64) -> io::Result<Vec<u8>> {
    read_open(open(base, rel)?, cap)
}

/// The bytes of `rel` under `base`. One that is missing is resolved with `if_exists`; a symlink,
/// something that is not a regular file, or a file that exceeds `cap` is an error.
pub fn read_bytes(base: &Path, rel: impl AsRef<Path>, cap: u64) -> FileRead<Vec<u8>> {
    let rel = rel.as_ref();
    FileRead::from_io(&base.join(rel), bytes_io(base, rel, cap))
}

/// The text of `rel` under `base` (UTF-8 required), with the same rules as [`read_bytes`].
pub fn read_text(base: &Path, rel: impl AsRef<Path>, cap: u64) -> FileRead<String> {
    let rel = rel.as_ref();
    let r = bytes_io(base, rel, cap).and_then(|b| {
        String::from_utf8(b).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    });
    FileRead::from_io(&base.join(rel), r)
}

/// Like git: the bytes of a regular file, or the target of a symlink as text, without following it.
/// It is for walking what git lists (fingerprints, marks): a versioned symlink is not an error, but
/// neither is it a door to what it points to.
pub fn read_as_git(base: &Path, rel: impl AsRef<Path>, cap: u64) -> FileRead<Vec<u8>> {
    let rel = rel.as_ref();
    let r = parent(base, rel).and_then(|(dir, last)| {
        match open_in(
            &dir,
            last,
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        ) {
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => read_link(&dir, last),
            Err(e) => Err(e),
            Ok(f) => read_open(require_regular(f)?, cap),
        }
    });
    FileRead::from_io(&base.join(rel), r)
}

/// Whether `rel` under `base` is a regular file reached without passing through any symlink. What is
/// missing, a symlink, or something that is not a regular file gives `false`; any other I/O failure
/// is an error.
pub fn is_file(base: &Path, rel: impl AsRef<Path>) -> R<bool> {
    let rel = rel.as_ref();
    match open(base, rel) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound || rejection(&e).is_some() => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotADirectory => Ok(false),
        Err(source) => Err(Error::Io {
            path: base.join(rel),
            source,
        }),
    }
}

/// Like [`read_text`], for a path the host gave the agent: relative to the project, or absolute in
/// the host's state (a folder the host created). In the second case the base is the folder that
/// contains it, and only the last path segment is read without following symlinks.
pub fn read_text_of(root: &Path, path: &str, cap: u64) -> FileRead<String> {
    let r = Path::new(path);
    match (r.is_absolute(), r.parent(), r.file_name()) {
        (true, Some(parent), Some(name)) => read_text(parent, name, cap),
        _ => read_text(root, r, cap),
    }
}

/// A YAML of `rel` under `base`; a malformed one names the path.
pub fn read_yaml<T: serde::de::DeserializeOwned>(
    base: &Path,
    rel: impl AsRef<Path>,
    cap: u64,
) -> FileRead<T> {
    read_text(base, rel, cap).and_then(|text, path| {
        serde_saphyr::from_str(&text).map_err(|source| Error::Yaml {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
    })
}

/// Copies the content of `rel` under `base` to `to` (the host's atomic write). The source is read
/// without following symlinks: what is copied is what the agent left, never a file from outside.
pub fn copy(base: &Path, rel: impl AsRef<Path>, to: &Path, cap: u64) -> R<()> {
    let bytes = read_bytes(base, rel, cap).require()?;
    super::write_atomic_bytes(to, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn es_error<T>(r: R<T>) -> bool {
        use crate::{Discard, Discardable};
        r.discard(Discard::NotTheShape).is_none()
    }

    fn base() -> (tempfile::TempDir, tempfile::TempDir) {
        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap())
    }

    #[test]
    fn reads_a_regular_file_at_any_depth() {
        let (b, _) = base();
        fs::create_dir_all(b.path().join("a/b")).unwrap();
        fs::write(b.path().join("a/b/x.md"), "hola").unwrap();
        assert_eq!(
            read_text(b.path(), "a/b/x.md", CAP).require().unwrap(),
            "hola"
        );
        assert_eq!(read_text(b.path(), "no.md", CAP).if_exists().unwrap(), None);
    }

    #[test]
    fn a_link_in_the_last_segment_is_an_error_and_does_not_read_outside() {
        let (b, outside) = base();
        fs::write(outside.path().join("secreto"), "CLAVE").unwrap();
        symlink(outside.path().join("secreto"), b.path().join("x.md")).unwrap();
        assert!(es_error(read_text(b.path(), "x.md", CAP).if_exists()));
    }

    #[test]
    fn a_link_in_a_middle_segment_is_an_error() {
        let (b, outside) = base();
        fs::write(outside.path().join("x.md"), "CLAVE").unwrap();
        symlink(outside.path(), b.path().join("docs")).unwrap();
        assert!(es_error(read_text(b.path(), "docs/x.md", CAP).if_exists()));
    }

    #[test]
    fn a_fifo_does_not_block_and_is_an_error() {
        let (b, _) = base();
        let p = CString::new(b.path().join("f").as_os_str().as_bytes()).unwrap();
        // SAFETY: `p` is a valid C string for the duration of the call.
        assert_eq!(unsafe { libc::mkfifo(p.as_ptr(), 0o600) }, 0);
        assert!(es_error(read_text(b.path(), "f", CAP).if_exists()));
    }

    #[test]
    fn escaping_paths_and_large_files_are_errors() {
        let (b, _) = base();
        fs::write(b.path().join("g"), vec![b'x'; 11]).unwrap();
        assert!(es_error(read_bytes(b.path(), "g", 10).if_exists()));
        assert!(es_error(read_bytes(b.path(), "../g", CAP).if_exists()));
        assert!(es_error(
            read_bytes(b.path(), "/etc/passwd", CAP).if_exists()
        ));
    }

    #[test]
    fn like_git_a_link_gives_its_target_not_its_content() {
        let (b, outside) = base();
        fs::write(outside.path().join("secreto"), "CLAVE").unwrap();
        symlink(outside.path().join("secreto"), b.path().join("l")).unwrap();
        let v = read_as_git(b.path(), "l", CAP).require().unwrap();
        assert_eq!(v, outside.path().join("secreto").as_os_str().as_bytes());
    }

    #[test]
    fn copy_does_not_follow_a_link() {
        let (b, outside) = base();
        fs::write(outside.path().join("secreto"), "CLAVE").unwrap();
        symlink(outside.path().join("secreto"), b.path().join("s.md")).unwrap();
        let target = outside.path().join("copia");
        assert!(es_error(copy(b.path(), "s.md", &target, CAP)));
        assert!(!target.exists());
    }
}
