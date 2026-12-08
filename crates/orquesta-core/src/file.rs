//! Reading and writing of the state files. Errors name the path the same way `io()` does.

use crate::error::Error;
use crate::{R, io};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Discard, Discardable};

pub mod agent;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

/// How many temporary files have been written in this process, so that two threads do not pick
/// the same name.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Which step of the write failed. Whoever needs to keep an earlier message tells the temporary
/// file apart from the target; common callers reduce it to `"{path}: {error}"`.
enum Failure {
    Temporary(PathBuf, std::io::Error),
    Target {
        temporary: PathBuf,
        target: PathBuf,
        error: std::io::Error,
    },
}

/// A unique temporary file next to the target: it carries the target's name (a temporary file left
/// behind by a cut says which file it belongs to), the pid and a counter, so two threads or two
/// processes do not share it.
fn temporary_name(target: &Path) -> PathBuf {
    let n = TEMPORARY.fetch_add(1, Ordering::Relaxed);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!(".{name}.{}-{n}.tmp", std::process::id()))
}

fn write_with_mode(target: &Path, text: &[u8], mode: Option<u32>) -> Result<(), Failure> {
    let tmp = write_temporary(target, text, mode)?;
    publish(&tmp, target)
}

/// Writes the text to a unique temporary file next to the target and fsyncs it.
/// If that fails, deletes the temporary file.
fn write_temporary(target: &Path, text: &[u8], mode: Option<u32>) -> Result<PathBuf, Failure> {
    let tmp = temporary_name(target);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if let Some(mode) = mode {
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options
        .open(&tmp)
        .map_err(|e| Failure::Temporary(tmp.clone(), e))?;
    if let Err(e) = file.write_all(text).and_then(|()| file.sync_all()) {
        // ignored: the temporary file is discarded before returning the real error
        fs::remove_file(&tmp).ignore(Discard::Cleanup);
        return Err(Failure::Temporary(tmp, e));
    }
    drop(file);
    Ok(tmp)
}

/// Renames the temporary file over the target and fsyncs the directory.
/// If the rename fails, deletes the temporary file.
fn publish(tmp: &Path, target: &Path) -> Result<(), Failure> {
    fs::rename(tmp, target).map_err(|e| {
        // ignored: the temporary file is discarded; the returned error is the rename's
        fs::remove_file(tmp).ignore(Discard::Cleanup);
        Failure::Target {
            temporary: tmp.to_path_buf(),
            target: target.to_path_buf(),
            error: e,
        }
    })?;
    // The rename sets the new name, but the directory's contents must also reach the disk: if the
    // process is cut off right after, the file has to be there. If this fsync fails,
    // the file **is already published**: returning an error would make it look as if it was not
    // written (A13).
    #[cfg(unix)]
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        // ignored: the rename is already done; only the durability guarantee on a cut is lost
        fs::File::open(parent)
            .and_then(|d| d.sync_all())
            .ignore(Discard::Accessory);
    }
    Ok(())
}

fn to_error(failure: Failure) -> Error {
    match failure {
        Failure::Temporary(path, source) => Error::Io { path, source },
        Failure::Target { target, error, .. } => Error::Io {
            path: target,
            source: error,
        },
    }
}

/// Deletes the temporary files of a write that never got published.
fn delete_temporaries(plan: &[(&Path, Option<PathBuf>)]) {
    for (_, tmp) in plan {
        if let Some(tmp) = tmp {
            // ignored: the temporary files are discarded before returning the real error
            fs::remove_file(tmp).ignore(Discard::Cleanup);
        }
    }
}

/// Writes several files in two phases. `None` deletes the file (a file that does not exist is not
/// an error). Phase 1 writes all the temporary files next to their target; if any fails, it
/// deletes the ones already written and returns the error without having touched any target.
/// Phase 2 only does renames and deletes the `None`s: it is as close to atomic as POSIX allows
/// without a journal.
pub fn write_several(changes: &[(PathBuf, Option<String>)]) -> R<()> {
    let mut plan: Vec<(&Path, Option<PathBuf>)> = Vec::with_capacity(changes.len());
    for (target, text) in changes {
        match text
            .as_deref()
            .map(|t| write_temporary(target, t.as_bytes(), None))
            .transpose()
        {
            Ok(tmp) => plan.push((target, tmp)),
            Err(failure) => {
                delete_temporaries(&plan);
                return Err(to_error(failure));
            }
        }
    }
    for (i, (target, tmp)) in plan.iter().enumerate() {
        let outcome = match tmp {
            Some(tmp) => publish(tmp, target).map_err(to_error),
            None => match fs::remove_file(target) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(source) => Err(Error::Io {
                    path: target.to_path_buf(),
                    source,
                }),
            },
        };
        if let Err(e) = outcome {
            delete_temporaries(&plan[i..]);
            return Err(e);
        }
    }
    Ok(())
}

/// Writes a state file via a unique temporary file in the same directory, then renames it: either
/// the old text or the new one remains, never a half-written one. The temporary file carries the
/// pid and an atomic counter, so two threads or two processes writing the same target do not share
/// the file.
pub fn write_atomic(target: &Path, text: &str) -> R<()> {
    write_with_mode(target, text.as_bytes(), None).map_err(to_error)
}

/// Like `write_atomic`, but the file is left with owner-only permissions (`0600`): it is for
/// credentials, which must not be readable by other users. It names the temporary file both if the
/// write fails and if the rename fails, as the earlier credential saving did.
pub fn write_private(target: &Path, text: &str) -> R<()> {
    write_with_mode(target, text.as_bytes(), Some(0o600)).map_err(|f| match f {
        Failure::Temporary(path, source) => Error::Io { path, source },
        Failure::Target {
            temporary, error, ..
        } => Error::Io {
            path: temporary,
            source: error,
        },
    })
}

/// A disk read not yet resolved. It has no `ok()`: whoever reads decides, by name, what it means
/// for the file to be missing. [`FileRead::if_exists`] turns it into `None` and propagates any
/// other error; [`FileRead::require`] treats it as an error. A file that is there but cannot be read
/// (permissions, a directory in its place, a broken YAML) is never confused with one that is
/// missing.
#[must_use = "a read is resolved with `.if_exists()?` or `.require()?`"]
pub struct FileRead<T> {
    path: PathBuf,
    state: Result<T, ReadFailure>,
}

enum ReadFailure {
    Absent(std::io::Error),
    Other(Error),
}

impl<T> FileRead<T> {
    fn from_io(path: &Path, r: std::io::Result<T>) -> Self {
        let state = r.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ReadFailure::Absent(e)
            } else {
                ReadFailure::Other(Error::Io {
                    path: path.to_path_buf(),
                    source: e,
                })
            }
        });
        Self {
            path: path.to_path_buf(),
            state,
        }
    }

    /// Interprets what was read; an interpretation error is one of those that are not swallowed.
    fn and_then<U>(self, f: impl FnOnce(T, &Path) -> Result<U, Error>) -> FileRead<U> {
        let state = match self.state {
            Ok(v) => f(v, &self.path).map_err(ReadFailure::Other),
            Err(e) => Err(e),
        };
        FileRead {
            path: self.path,
            state,
        }
    }

    /// What was read, or `None` if the file is missing. Any other error is propagated.
    pub fn if_exists(self) -> R<Option<T>> {
        match self.state {
            Ok(v) => Ok(Some(v)),
            Err(ReadFailure::Absent(_)) => Ok(None),
            Err(ReadFailure::Other(e)) => Err(e),
        }
    }

    /// What was read; the file being missing is also an error (`Error::Io` with `NotFound`, which the
    /// core classifies as internal: if the person named the path, the caller answers with its
    /// `NoExiste`).
    pub fn require(self) -> R<T> {
        let path = self.path;
        self.state.map_err(|e| match e {
            ReadFailure::Absent(source) => Error::Io { path, source },
            ReadFailure::Other(e) => e,
        })
    }

    /// For display only: what was read, or `None` if it is missing **or could not be read**.
    /// It is the only way to lose the error, and it has a name so that it is visible: a path
    /// that decides something uses `if_exists` or `require`.
    pub fn for_view(self) -> Option<T> {
        self.state.discard(Discard::View)
    }

    /// Like [`FileRead::require`], but the caller builds the I/O error (also the "missing" one)
    /// to keep its message. An interpretation error is returned as it is.
    pub fn require_with(self, f: impl FnOnce(std::io::Error) -> Error) -> R<T> {
        self.state.map_err(|e| match e {
            ReadFailure::Absent(source) => f(source),
            ReadFailure::Other(Error::Io { source, .. }) => f(source),
            ReadFailure::Other(e) => e,
        })
    }
}

/// Reads a text file.
pub fn read_text(path: impl AsRef<Path>) -> FileRead<String> {
    let path = path.as_ref();
    FileRead::from_io(path, fs::read_to_string(path))
}

/// The entries of a directory. One that is missing is resolved with `if_exists`; one that exists
/// and cannot be listed, or an entry that cannot be read, is an error and never an empty listing.
/// It is the only way to list: `fs::read_dir` is in `disallowed-methods` (review 9, A3), because
/// `read_dir(d).into_iter().flatten()` lost both errors without naming them.
pub fn list(dir: impl AsRef<Path>) -> FileRead<Vec<fs::DirEntry>> {
    let dir = dir.as_ref();
    FileRead::from_io(
        dir,
        fs::read_dir(dir).and_then(|rd| rd.collect::<std::io::Result<Vec<_>>>()),
    )
}

/// Reads the bytes of a file, without assuming UTF-8.
pub fn read_bytes(path: impl AsRef<Path>) -> FileRead<Vec<u8>> {
    let path = path.as_ref();
    FileRead::from_io(path, fs::read(path))
}

/// Reads and parses a YAML; a malformed one names the path.
pub fn read_yaml<T: DeserializeOwned>(path: &Path) -> FileRead<T> {
    read_text(path).and_then(|text, path| {
        serde_saphyr::from_str(&text).map_err(|source| Error::Yaml {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
    })
}

/// Reads and parses a JSON; a malformed one names the path.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> FileRead<T> {
    read_text(path).and_then(|text, path| {
        serde_json::from_str(&text).map_err(|source| Error::Json {
            path: path.to_path_buf(),
            source,
        })
    })
}

/// Saves a YAML, letting the caller put its message on the serialization error. The write error
/// still names the path.
pub fn save_yaml_with<T: Serialize>(
    path: &Path,
    value: &T,
    context: impl FnOnce(serde_saphyr::SerializeError) -> Error,
) -> R<()> {
    let text = serde_saphyr::to_string(value).map_err(context)?;
    write_atomic(path, &text)
}

/// Like `save_yaml_with`, but also lets the caller name the I/O error. The write is still the
/// only atomic one and deletes the temporary file if the rename fails. The closure receives the
/// temporary file when the write fails and the target when the rename fails.
pub fn save_yaml_with_write<T: Serialize>(
    path: &Path,
    value: &T,
    serializacion: impl FnOnce(serde_saphyr::SerializeError) -> Error,
    write: impl FnOnce(&Path, std::io::Error) -> Error,
) -> R<()> {
    let text = serde_saphyr::to_string(value).map_err(serializacion)?;
    write_with_mode(path, text.as_bytes(), None).map_err(|f| match f {
        Failure::Temporary(path, error) => write(&path, error),
        Failure::Target { target, error, .. } => write(&target, error),
    })
}

/// Like `write_atomic`, for bytes that need not be UTF-8 (the output of a process).
pub fn write_atomic_bytes(target: &Path, bytes: &[u8]) -> R<()> {
    write_with_mode(target, bytes, None).map_err(to_error)
}

/// Copies a file with a temporary file and a rename: the target keeps either the old or the new
/// content, never half-written. The content is not interpreted, and the source's permissions are
/// kept. An error when reading names the source.
pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> R<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    let tmp = temporary_name(to);
    if let Err(source) = fs::copy(from, &tmp) {
        // ignored: the temporary file is discarded before returning the real error
        fs::remove_file(&tmp).ignore(Discard::Cleanup);
        return Err(Error::Io {
            path: from.to_path_buf(),
            source,
        });
    }
    // As in `write_temporary`: the content reaches the disk before the rename (A13).
    if let Err(source) = fs::File::open(&tmp).and_then(|f| f.sync_all()) {
        // ignored: the temporary file is discarded before returning the real error
        fs::remove_file(&tmp).ignore(Discard::Cleanup);
        return Err(Error::Io { path: tmp, source });
    }
    publish(&tmp, to).map_err(to_error)
}

/// Deletes a file. A file that does not exist is not an error: returns whether there was
/// something to delete.
pub fn delete_if_exists(path: impl AsRef<Path>) -> R<bool> {
    let path = path.as_ref();
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Deletes a file or a folder with everything in it (a link is deleted, not followed). Nothing there
/// is not an error.
pub fn delete_tree_if_exists(path: impl AsRef<Path>) -> R<()> {
    let path = path.as_ref();
    let result = match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) => Err(e),
    };
    match result {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::Io {
            path: path.to_path_buf(),
            source: e,
        }),
        _ => Ok(()),
    }
}

/// Renames a file. The error names the source.
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> R<()> {
    let from = from.as_ref();
    io(fs::rename(from, to), from)
}

/// The canonical path (absolute, symlinks resolved). The error names the path.
pub fn canonical(path: impl AsRef<Path>) -> R<PathBuf> {
    let path = path.as_ref();
    io(fs::canonicalize(path), path)
}

/// Appends a line to the end of a registry (`.jsonl`), and creates it if it does not exist. A
/// registry only grows: a cut in the middle leaves at most the last line incomplete, which the
/// reader discards.
pub fn attach_line(path: &Path, line: &str) -> R<()> {
    let mut f = io(
        fs::OpenOptions::new().create(true).append(true).open(path),
        path,
    )?;
    // A single write with its `\n`: with `O_APPEND`, two writers do not interleave within a
    // line. `writeln!` makes two `write` calls (the line and the newline), and they did get mixed.
    let mut full = String::with_capacity(line.len() + 1);
    full.push_str(line);
    full.push('\n');
    io(f.write_all(full.as_bytes()), path)
}

/// Opens, or creates without truncating, the file the `flock` is taken on. It is never replaced by
/// rename: the lock lives in the inode, and another process has to see the same one.
pub fn open_lock(path: &Path) -> R<fs::File> {
    io(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path),
        path,
    )
}

/// Opens an existing file for reading (for example, to look at a `flock` without creating it). A
/// file that does not exist gives `None`; any other error is reported with the path.
pub fn open_if_exists(path: &Path) -> R<Option<fs::File>> {
    match fs::File::open(path) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// `n` bytes from `/dev/urandom`. The error names the path.
pub fn random_bytes(n: usize) -> R<Vec<u8>> {
    use std::io::Read;
    let path = Path::new("/dev/urandom");
    let mut f = io(fs::File::open(path), path)?;
    let mut bytes = vec![0u8; n];
    io(f.read_exact(&mut bytes), path)?;
    Ok(bytes)
}

/// Takes an exclusive `flock` on a folder and waits if another one holds it. It is used for state
/// that is replaced by rename (the manifest, the preparation): a lock on the file would be lost
/// with the old inode, and the folder keeps its own. It creates nothing on disk. While the `File`
/// lives, the lock stays held; the kernel releases it if the process dies.
/// Takes the flock of `f` (opened from `path`) without waiting, shared or exclusive. `false` if
/// another one holds it.
pub fn try_flock(f: &fs::File, path: &Path, shared: bool) -> R<bool> {
    let r = if shared {
        f.try_lock_shared()
    } else {
        f.try_lock()
    };
    match r {
        Ok(()) => Ok(true),
        Err(fs::TryLockError::WouldBlock) => Ok(false),
        Err(fs::TryLockError::Error(source)) => Err(crate::Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Like [`dir_lock`], without waiting: `None` if another one holds it.
pub fn try_dir_lock(dir: &Path) -> R<Option<fs::File>> {
    let f = io(fs::File::open(dir), dir)?;
    Ok(try_flock(&f, dir, false)?.then_some(f))
}

pub fn dir_lock(dir: &Path) -> R<fs::File> {
    let f = io(fs::File::open(dir), dir)?;
    io(f.lock(), dir)?;
    Ok(f)
}

/// Creates, or truncates, the file where a process dumps its output while it runs. It is not
/// confirmed state: it is a log that grows, so it does not go through a temporary file and rename.
pub fn create_output(path: &Path) -> R<fs::File> {
    // `create_new`: a run log is history (cost, session, result). If the name already exists
    // (the numbering could not list the folder, for example), it is an error and not a truncated
    // file (review 11, C2.6).
    io(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path),
        path,
    )
}

/// Opens, or creates, a log that outlives several processes (the background server's one): each
/// one writes at the end, without truncating what the earlier ones wrote.
pub fn attach_output(path: &Path) -> R<fs::File> {
    io(
        fs::OpenOptions::new().create(true).append(true).open(path),
        path,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review 11, C2.6: creating the output of a run with a name that already exists does not truncate it.
    #[test]
    fn create_output_does_not_overwrite_an_existing_log() {
        let d = temporary("output");
        let p = d.join("01-author.jsonl");
        fs::write(&p, "history").unwrap();
        assert!(create_output(&p).discard(Discard::NotTheShape).is_none());
        assert_eq!(fs::read_to_string(&p).unwrap(), "history");
    }

    #[test]
    fn delete_and_read_bytes_tell_apart_what_does_not_exist() {
        let d = temporary("bytes");
        let p = d.join("x.bin");
        assert_eq!(read_bytes(&p).if_exists().unwrap(), None);
        assert!(
            read_bytes(&p)
                .require()
                .discard(Discard::NotTheShape)
                .is_none()
        );
        assert!(!delete_if_exists(&p).unwrap());
        write_atomic(&p, "a").unwrap();
        assert_eq!(read_bytes(&p).if_exists().unwrap(), Some(b"a".to_vec()));
        assert!(delete_if_exists(&p).unwrap());
        assert!(!p.exists());
        // A directory is not "missing": it is an error that gets reported.
        assert!(
            read_bytes(&d)
                .if_exists()
                .discard(Discard::NotTheShape)
                .is_none()
        );
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn copy_replaces_without_leaving_temporaries_and_names_the_missing_source() {
        let d = temporary("copy");
        let (a, b) = (d.join("a"), d.join("b"));
        write_atomic_bytes(&a, &[0xff, 0x00]).unwrap();
        write_atomic(&b, "old").unwrap();
        copy(&a, &b).unwrap();
        assert_eq!(fs::read(&b).unwrap(), vec![0xff, 0x00]);
        let e = copy(d.join("no"), &b).unwrap_err();
        // Since 8r (A9) the core does not know whether the person named the path: a missing file is internal.
        assert_eq!(e.kind(), crate::Kind::Internal);
        let mut names: Vec<String> = fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["a", "b"], "temporary files were left");
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn attach_line_creates_and_appends() {
        let d = temporary("append");
        let p = d.join("r.jsonl");
        attach_line(&p, "one").unwrap();
        attach_line(&p, "two").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "one\ntwo\n");
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn lines_attached_at_once_do_not_interleave() {
        let d = temporary("append-concurrent");
        let p = d.join("r.jsonl");
        let threads: Vec<_> = (0..8)
            .map(|h| {
                let p = p.clone();
                std::thread::spawn(move || {
                    for i in 0..3000 {
                        attach_line(&p, &format!("{{\"h\":{h},\"i\":{i}}}")).unwrap();
                    }
                })
            })
            .collect();
        for h in threads {
            h.join().unwrap();
        }
        let text = fs::read_to_string(&p).unwrap();
        let bad = text
            .lines()
            .filter(|l| {
                serde_json::from_str::<serde_json::Value>(l)
                    .discard(Discard::NotTheShape)
                    .is_none()
            })
            .count();
        assert_eq!(text.lines().count(), 8 * 3000);
        assert_eq!(bad, 0, "mixed lines: {bad}");
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn the_temporary_says_which_file_it_belongs_to() {
        let t = temporary_name(Path::new("/x/job.yaml"));
        let name = t.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(".job.yaml."), "{name}");
        assert!(name.ends_with(".tmp"), "{name}");
    }

    #[test]
    fn opening_the_lock_does_not_truncate() {
        let d = temporary("lock");
        let p = d.join("c.lock");
        fs::write(&p, "who").unwrap();
        drop(open_lock(&p).unwrap());
        assert_eq!(fs::read_to_string(&p).unwrap(), "who");
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    fn temporary(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("orquesta-core-{}-{name}", std::process::id()));
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_missing_file_gives_none_only_in_the_if_exists_variant() {
        let d = temporary("does-not-exist");
        let p = d.join("no.yaml");
        assert!(
            read_yaml::<serde_json::Value>(&p)
                .if_exists()
                .unwrap()
                .is_none()
        );
        assert!(
            read_yaml::<serde_json::Value>(&p)
                .require()
                .discard(Discard::NotTheShape)
                .is_none()
        );
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn save_yaml_with_writes_and_can_be_read_back() {
        let d = temporary("save");
        let p = d.join("x.yaml");
        let v = serde_json::json!({"a": 1});
        save_yaml_with(&p, &v, |source| Error::yaml_context("guardar", source)).unwrap();
        assert_eq!(read_yaml::<serde_json::Value>(&p).require().unwrap(), v);
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn two_threads_writing_the_same_target_neither_fail_nor_leave_temporaries() {
        let d = temporary("threads");
        let p = d.join("x.yaml");
        let one = {
            let p = p.clone();
            std::thread::spawn(move || {
                for _ in 0..100 {
                    write_atomic(&p, "one").unwrap();
                }
            })
        };
        let other = {
            let p = p.clone();
            std::thread::spawn(move || {
                for _ in 0..100 {
                    write_atomic(&p, "other").unwrap();
                }
            })
        };
        one.join().unwrap();
        other.join().unwrap();
        let text = fs::read_to_string(&p).unwrap();
        assert!(text == "one" || text == "other", "{text}");
        let mut names: Vec<String> = fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["x.yaml"], "temporary files were left");
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }

    #[test]
    fn write_many_touches_none_if_one_target_cannot_be_written() {
        let d = temporary("several-fail");
        let first = d.join("a.yaml");
        fs::write(&first, "old").unwrap();
        fs::write(d.join("file"), "I am not a directory").unwrap();
        let changes = vec![
            (first.clone(), Some("nuevo".to_string())),
            (d.join("file").join("b.yaml"), Some("x".to_string())),
        ];
        assert!(
            write_several(&changes)
                .discard(Discard::NotTheShape)
                .is_none()
        );
        assert_eq!(fs::read_to_string(&first).unwrap(), "old");
        let mut names: Vec<String> = fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["a.yaml", "file"], "temporary files were left");
        fs::remove_dir_all(&d).ignore(Discard::Cleanup);
    }
}
