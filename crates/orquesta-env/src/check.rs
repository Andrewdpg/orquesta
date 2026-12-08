//! A command with the result expected from it, run by orquesta and not by an agent. It is the piece
//! used to check an instrument or a step without judgment: what decides is the exit code, not what
//! the agent says happened.

use crate::container::{self, Mounts, Writes};
use crate::error::{Exit, Preamble, SourceError};
use crate::origin::Origin;
use orquesta_core::paths;
use orquesta_core::{Discard, Discardable};
use orquesta_domain::check::{Check, Wait, meets, not_ran};
use std::fs;
use std::path::Path;
use std::process::Stdio;

/// Why a check was not met: the result was not the expected one, or it could not even be run.
#[derive(Debug, thiserror::Error, orquesta_macros::ErrorKind)]
#[kind(code = "env.check")]
pub enum Failure {
    #[error(
        "{prefix}check «{name}» ({label}): expected {expected} and exited {exited}; last lines:\n{tail}"
    )]
    #[es(
        "{prefix}comprobación «{name}» ({label}): se esperaba {expected} y salió {exited}; últimas líneas:\n{tail}"
    )]
    #[kind(Environment)]
    NotMet {
        prefix: Preamble,
        name: String,
        label: Box<str>,
        expected: Wait,
        exited: Exit,
        tail: Box<str>,
    },
    #[error("check «{name}» ({label}): cannot run (exited {exited}); last lines:\n{tail}")]
    #[es(
        "comprobación «{name}» ({label}): no se pudo correr (salió {exited}); últimas líneas:\n{tail}"
    )]
    #[kind(Environment)]
    CouldNotRun {
        name: String,
        label: String,
        exited: Exit,
        tail: String,
    },
    #[error("check «{name}» ({label}): cannot launch: {source}")]
    #[es("comprobación «{name}» ({label}): no se pudo lanzar: {source}")]
    #[kind(Environment)]
    CouldNotLaunch {
        name: String,
        label: String,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    #[kind(wrap)]
    Wrapped(#[from] crate::Error),
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Environment)]
    LogNotWritten {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Environment)]
    CacheNotCreated {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Environment)]
    CacheNotWritten {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Environment)]
    CacheNotRenamed {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sources ({label}): cannot launch the container: {source}")]
    #[es("fuentes ({label}): no se pudo lanzar el contenedor: {source}")]
    #[kind(Environment)]
    BatchNotLaunched {
        label: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    #[es("{path}: {source}")]
    #[kind(Environment)]
    BatchLogNotWritten {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sources ({label}): the batch container exited {exited}; last lines:\n{tail}")]
    #[es("fuentes ({label}): el contenedor del lote salió {exited}; últimas líneas:\n{tail}")]
    #[kind(Environment)]
    BatchFailed {
        label: String,
        exited: Exit,
        tail: String,
    },
}

/// Runs the check in the project's container and leaves its output in `{dir_trabajo}/{etiqueta}.log`.
/// The project is mounted read-write (compiling writes `target/`); `.orquesta` stays read-only.
pub fn run(
    root: &Path,
    job_dir: &Path,
    label: &str,
    c: &Check,
    origin: &Origin,
) -> Result<(), Failure> {
    output(root, job_dir, label, c, origin).map(drop)
}

/// `run`, and if it is met, what the command wrote to stdout: this is how a source is turned into
/// text in the project's container, without credentials, to look up a citation in it.
pub fn output(
    root: &Path,
    job_dir: &Path,
    label: &str,
    c: &Check,
    origin: &Origin,
) -> Result<String, Failure> {
    let output = container::wrap(
        root,
        false,
        "sh",
        &Mounts::with(Writes::WholeProject),
        None,
        origin,
    )?
    .args(["-c", &c.command])
    .stdin(Stdio::null())
    .output()
    .map_err(|source| Failure::CouldNotLaunch {
        name: c.name.clone(),
        label: label.to_string(),
        source,
    })?;
    let (stdout, stderr) = (
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let text = condense(&format!("{stdout}{stderr}"));
    let log = paths::check_log(job_dir, label);
    orquesta_core::file::write_atomic(&log, &text).map_err(|e| Failure::LogNotWritten {
        path: log.clone(),
        source: e.in_io(),
    })?;
    let code = output.status.code();
    let exited = Exit::from(code);
    if not_ran(code) {
        return Err(Failure::CouldNotRun {
            name: c.name.clone(),
            label: label.to_string(),
            exited,
            tail: excerpt(&stdout, &stderr),
        });
    }
    if meets(&c.wait, code) {
        return Ok(stdout.into_owned());
    }
    Err(Failure::NotMet {
        prefix: Preamble::None,
        name: c.name.clone(),
        label: label.to_string().into_boxed_str(),
        expected: c.wait.clone(),
        exited,
        tail: excerpt(&stdout, &stderr).into_boxed_str(),
    })
}

/// A source already reduced to what orquesta needs to fetch its text: the key that identifies it
/// (the URL or the path), the command that prints that text, as built by the caller, and whether its
/// text can be stored. A URL is cached; a local path is not, because the file can change between runs
/// and the check has to read what is there today. It is not `research::Source`: the finding may still
/// cite a person, and here only the sources with text to look up arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSource {
    pub key: String,
    pub command: String,
    pub cache: bool,
}

/// The text of a source, in the same order in which it entered the batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOutcome {
    pub key: String,
    pub outcome: Result<String, SourceError>,
}

/// Fetches and converts several sources in **one** `docker run` and returns their texts in the order
/// of `sources`. A command that fails does not stop the batch: its `SourceOutcome` carries the exit
/// code and the tail of what it wrote.
///
/// The cache lives with the job, in `{job_dir}/sources/<fnv of the key and the command>.txt`: if it
/// is there, it is not fetched again. Only what the source declares cacheable (a URL) is cached; a
/// local path is always read again. A network source that changes is not refreshed on its own (that
/// file, or the job, must be deleted to see it again), and a failure is not cached: it is retried.
pub fn texts(
    root: &Path,
    job_dir: &Path,
    label: &str,
    sources: &[TextSource],
    origin: &Origin,
) -> Result<Vec<SourceOutcome>, Failure> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let cache = paths::sources(job_dir);
    fs::create_dir_all(&cache).map_err(|source| Failure::CacheNotCreated {
        path: cache.clone(),
        source,
    })?;
    let mut results: Vec<Option<Result<String, SourceError>>> = vec![None; sources.len()];
    let mut pending: Vec<usize> = Vec::new();
    for (i, f) in sources.iter().enumerate() {
        if !f.cache {
            pending.push(i);
            continue;
        }
        match orquesta_core::file::read_text(cache.join(cache_name(&f.key, &f.command)))
            .require()
            .discard(Discard::SafeSide)
        {
            Some(t) => results[i] = Some(Ok(t)),
            // An unreadable or half-written file counts as not present: it is fetched again.
            None => pending.push(i),
        }
    }
    if !pending.is_empty() {
        let batch: Vec<TextSource> = pending.iter().map(|&i| sources[i].clone()).collect();
        for (i, r) in pending
            .iter()
            .zip(run_batch(root, job_dir, label, &batch, origin)?)
        {
            if let Some(t) = r.outcome.as_ref().discard(Discard::Accessory)
                && sources[*i].cache
            {
                save(&cache, &sources[*i].key, &sources[*i].command, t)?;
            }
            results[*i] = Some(r.outcome);
        }
    }
    Ok(sources
        .iter()
        .enumerate()
        .map(|(i, f)| SourceOutcome {
            key: f.key.clone(),
            // `take` cannot fail: every index was filled above, from the cache or from the batch.
            outcome: results[i].take().unwrap_or(Err(SourceError::NoReport)),
        })
        .collect())
}

/// The cache name: 64-bit FNV-1a of the key **and** of the command that converts it. Including the
/// command invalidates by itself a cache written by an earlier version of the extraction (for example,
/// before `curl --fail`), instead of serving forever the text the old command produced.
fn cache_name(key: &str, command: &str) -> String {
    format!(
        "{:016x}.txt",
        orquesta_core::fnv_bytes(format!("{key}\0{command}").as_bytes())
    )
}

/// The write goes to a temporary file and is then renamed: the areas are checked in parallel and two
/// may cite the same source at once. A reader must never see the file half-written.
fn save(cache: &Path, key: &str, command: &str, text: &str) -> Result<(), Failure> {
    let target = cache.join(cache_name(key, command));
    // The core's error names the temporary file if the write failed, and the destination if the rename failed.
    orquesta_core::file::write_atomic(&target, text).map_err(|e| match e {
        orquesta_core::Error::Io { path, source } if path == target => {
            Failure::CacheNotRenamed { path, source }
        }
        orquesta_core::Error::Io { path, source } => Failure::CacheNotWritten { path, source },
        other => Failure::CacheNotRenamed {
            path: target.clone(),
            source: other.in_io(),
        },
    })
}

/// Runs the batch in a container and leaves everything it produced in `{dir_trabajo}/{etiqueta}-sources.log`.
/// The container's `stderr` is not parsed: it is noise from docker or from the outer `sh`, not from the
/// sources. A non-zero exit of the container is a failure of the harness, not of a source.
fn run_batch(
    root: &Path,
    job_dir: &Path,
    label: &str,
    sources: &[TextSource],
    origin: &Origin,
) -> Result<Vec<SourceOutcome>, Failure> {
    let output = container::wrap(
        root,
        false,
        "sh",
        &Mounts::with(Writes::WholeProject),
        None,
        origin,
    )?
    .args(["-c", &script(sources)])
    .stdin(Stdio::null())
    .output()
    .map_err(|source| Failure::BatchNotLaunched {
        label: label.to_string(),
        source,
    })?;
    let complete = [output.stdout.as_slice(), output.stderr.as_slice()].concat();
    let log = paths::sources_log(job_dir, label);
    orquesta_core::file::write_atomic_bytes(&log, &complete).map_err(|e| {
        Failure::BatchLogNotWritten {
            path: log.clone(),
            source: e.in_io(),
        }
    })?;
    if !output.status.success() {
        let exited = output.status.code().into();
        return Err(Failure::BatchFailed {
            label: label.to_string(),
            exited,
            tail: tail(&String::from_utf8_lossy(&complete)),
        });
    }
    Ok(sources
        .iter()
        .zip(read_output(sources.len(), &output.stdout))
        .map(|(f, outcome)| SourceOutcome {
            key: f.key.clone(),
            outcome,
        })
        .collect())
}

/// The script that runs the batch: each command with `sh -c`, its output to files, and a header with
/// the index, the code and the exact lengths of stdout and stderr. Without `set -e`: a source that
/// fails does not cut the rest. It adds no waits of its own: the batch takes as long as the sum of the
/// commands, each with its own timeout (`curl --max-time`, for example).
fn script(sources: &[TextSource]) -> String {
    let mut g = String::from("d=$(mktemp -d) || exit 1\ntrap 'rm -rf \"$d\"' EXIT\n");
    for (i, f) in sources.iter().enumerate() {
        g.push_str(&format!(
            "sh -c {} >\"$d/{i}.out\" 2>\"$d/{i}.err\"; c=$?\n\
             printf '\\036\\036ORQUESTA-SOURCE {i} %s %s %s\\036\\036\\n' \"$c\" \"$(wc -c <\"$d/{i}.out\")\" \"$(wc -c <\"$d/{i}.err\")\"\n\
             cat \"$d/{i}.out\" \"$d/{i}.err\"\n",
            quotes(&f.command)
        ));
    }
    g.push_str("exit 0\n");
    g
}

/// The header marker. `\x1e` (RS) does not appear in normal text and, besides, the length of each body
/// is in the header: a text that copies the marker inside cannot run past the edge of its source. That
/// is the difference from splitting only by lines.
const MARK: &[u8] = b"\x1e\x1eORQUESTA-SOURCE ";
const END: &[u8] = b"\x1e\x1e\n";

/// Splits a batch's output by index, tolerating any text inside a source: the lengths in the header
/// decide. A source without a header, out of range, or with a truncated body returns an error; never a
/// panic and never an invented text.
fn read_output(count: usize, bytes: &[u8]) -> Vec<Result<String, SourceError>> {
    let mut outputs: Vec<Option<Result<String, SourceError>>> = vec![None; count];
    let mut rest = bytes;
    while let Some(pos) = find(rest, MARK) {
        rest = &rest[pos + MARK.len()..];
        // Without a terminator it is not known where the body starts: what follows is not a frame.
        let Some(end) = find(rest, END) else { break };
        let header = fields(&rest[..end]);
        rest = &rest[end + END.len()..];
        let Some((i, code, out_len, err_len)) = header else {
            continue;
        };
        let Some(total_len) = out_len.checked_add(err_len) else {
            break;
        };
        if total_len > rest.len() {
            // The container was cut off in the middle of this source's body: it did not report.
            break;
        }
        let (out, err) = rest.split_at(out_len);
        let err = &err[..err_len];
        rest = &rest[total_len..];
        if i >= count || outputs[i].is_some() {
            // Out of the batch or repeated: the first one to arrive wins.
            continue;
        }
        let out = String::from_utf8_lossy(out).into_owned();
        outputs[i] = Some(if code == 0 {
            Ok(out)
        } else {
            Err(failure(code, &out, &String::from_utf8_lossy(err)))
        });
    }
    outputs
        .into_iter()
        .map(|s| s.unwrap_or(Err(SourceError::NoReport)))
        .collect()
}

/// `index, code, stdout length, stderr length`. A header with anything else is not a header.
fn fields(b: &[u8]) -> Option<(usize, i32, usize, usize)> {
    let text = std::str::from_utf8(b).discard(Discard::NotTheShape)?;
    let mut it = text.split_whitespace();
    let i: usize = it.next()?.parse().discard(Discard::NotTheShape)?;
    let code: i32 = it.next()?.parse().discard(Discard::NotTheShape)?;
    let out_len: usize = it.next()?.parse().discard(Discard::NotTheShape)?;
    let err_len: usize = it.next()?.parse().discard(Discard::NotTheShape)?;
    if it.next().is_some() {
        return None;
    }
    Some((i, code, out_len, err_len))
}

/// What must be shown of a source that failed: the code and the tail of stderr (or of stdout, if the
/// command wrote nothing to stderr), which is where the reason usually is.
fn failure(code: i32, stdout: &str, stderr: &str) -> SourceError {
    let text = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    SourceError::Exited {
        code,
        tail: tail(text),
    }
}

/// What a person reads of a failed check: the last 20 lines that name an error or a failure (not a
/// warning), from stdout first, where test runners print their summary, then from stderr; the last
/// 20 lines if none does. The plain tail of stdout followed by stderr is not enough: a library that
/// logs to stderr (a PDF one in a Maven test run) buries the summary the runner printed.
fn excerpt(stdout: &str, stderr: &str) -> String {
    let failing = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| {
                let low = l.to_lowercase();
                ["error", "fail", "panic", "exception"]
                    .iter()
                    .any(|w| low.contains(w))
                    && !low.contains("warn")
                    && !low.trim_start_matches("[error]").trim().is_empty()
            })
            .map(str::to_string)
            .collect()
    };
    let mut lines = failing(stdout);
    if lines.is_empty() {
        lines = failing(stderr);
    }
    if lines.is_empty() {
        return tail(&format!("{stdout}{stderr}"));
    }
    lines[lines.len().saturating_sub(20)..].join("\n")
}

/// Lines a log keeps at its end.
const LOG_TAIL: usize = 200;
/// Summary lines (surefire, Vitest) a log keeps from the part it drops.
const LOG_SUMMARY: usize = 100;

/// What a check's log keeps: its last `LOG_TAIL` lines, plus the runner's summary lines from what
/// came before (`Tests run:` of surefire, `Test Files`/`Tests` of Vitest), so a 27 MB Maven log does
/// not stay on disk for a verdict that fits in a screen. Short logs are kept whole.
fn condense(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= LOG_TAIL {
        return text.to_string();
    }
    let cut = lines.len() - LOG_TAIL;
    let summary = lines[..cut].iter().filter(|l| {
        let t = l
            .trim_start_matches("[ERROR]")
            .trim_start_matches("[INFO]")
            .trim();
        t.starts_with("Tests run:") || t.starts_with("Test Files") || t.starts_with("Tests ")
    });
    let mut out = format!("… {cut} lines omitted; summary lines among them:\n");
    for l in summary.take(LOG_SUMMARY) {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("… end of the omitted part\n");
    out.push_str(&lines[cut..].join("\n"));
    out.push('\n');
    out
}

/// The last 20 lines, which is where a command leaves the reason.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(20)..].join("\n")
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|v| v == needle)
}

/// Single quotes for the inner `sh`: nothing is expanded and a quote in the command is escaped.
fn quotes(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(key: &str, command: &str) -> TextSource {
        TextSource {
            key: key.into(),
            command: command.into(),
            cache: true,
        }
    }

    /// A frame like the one the script writes, assembled by hand: if the format changes, these tests
    /// have to change with it on purpose and not as a side effect.
    fn frame(i: usize, code: i32, stdout: &str, stderr: &str) -> Vec<u8> {
        let mut v = format!(
            "\x1e\x1eORQUESTA-SOURCE {i} {code} {} {}\x1e\x1e\n",
            stdout.len(),
            stderr.len()
        )
        .into_bytes();
        v.extend_from_slice(stdout.as_bytes());
        v.extend_from_slice(stderr.as_bytes());
        v
    }

    #[test]
    fn empty_batch_builds_no_commands_and_returns_nothing() {
        assert_eq!(
            read_output(0, b""),
            Vec::<Result<String, SourceError>>::new()
        );
        let g = script(&[]);
        assert!(!g.contains("sh -c") && g.ends_with("exit 0\n"), "{g}");
        // Without sources the disk is not touched and no container is looked for: not even the root has to exist.
        assert!(
            texts(
                Path::new("/does-not-exist"),
                Path::new("/does-not-exist"),
                "x",
                &[],
                &Origin::cli()
            )
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn cache_changes_if_producing_command_changes() {
        // A different extraction (e.g. adding `--fail`) cannot reuse the text of the previous one.
        assert_ne!(
            cache_name("https://x", "curl without fail"),
            cache_name("https://x", "curl --fail")
        );
        assert_eq!(
            cache_name("https://x", "curl --fail"),
            cache_name("https://x", "curl --fail")
        );
        assert_ne!(
            cache_name("https://x", "curl"),
            cache_name("https://y", "curl")
        );
    }

    #[test]
    fn script_runs_each_command_with_sh_and_escapes_quotes() {
        let g = script(&[source("a", "echo 'one'"), source("b", "printf 'two\\n'")]);
        // Inner single quotes escaped for the `sh -c` that runs each source.
        assert!(
            g.contains("sh -c 'echo '\\''one'\\''' >\"$d/0.out\" 2>\"$d/0.err\"; c=$?"),
            "{g}"
        );
        assert!(
            g.contains("sh -c 'printf '\\''two\\n'\\''' >\"$d/1.out\" 2>\"$d/1.err\""),
            "{g}"
        );
        assert!(
            g.contains("ORQUESTA-SOURCE 0 %s %s %s") && g.contains("ORQUESTA-SOURCE 1 %s %s %s"),
            "{g}"
        );
        // Without `set -e`: a source that fails does not cut the batch.
        assert!(!g.contains("set -e"), "{g}");
    }

    #[test]
    fn source_ok_returns_stdout_with_line_breaks() {
        let text = "one\ntwo\n\nfour\n";
        assert_eq!(
            read_output(1, &frame(0, 0, text, "a notice that is not the text")),
            vec![Ok(text.to_string())]
        );
    }

    #[test]
    fn condense_keeps_the_tail_and_the_summaries_of_what_it_drops() {
        let mut lines = vec!["[INFO] Tests run: 5, Failures: 0".to_string()];
        lines.extend((0..LOG_TAIL * 2).map(|n| format!("noise {n}")));
        let out = condense(&lines.join("\n"));
        assert!(out.contains("Tests run: 5"), "{out}");
        assert!(
            out.contains("noise 399") && !out.contains("noise 10\n"),
            "{out}"
        );
        assert!(out.lines().count() < LOG_TAIL + 10);
        let short = "a\nb\n";
        assert_eq!(condense(short), short);
    }

    #[test]
    fn excerpt_keeps_runner_failures_over_stderr_noise_and_warnings() {
        let stdout = "[INFO] ok\n[ERROR]   FooTest.bar:12 expected 1\n[ERROR] \n[ERROR] Tests run: 9, Failures: 1\n[INFO] BUILD FAILURE\n";
        let stderr =
            "lib WARNING:: Couldn't draw SVG => SomeException\nlib INFO:: Prepare to fly.\n";
        assert_eq!(
            excerpt(stdout, stderr),
            "[ERROR]   FooTest.bar:12 expected 1\n[ERROR] Tests run: 9, Failures: 1\n[INFO] BUILD FAILURE"
        );
        // Without failure lines on stdout, stderr's; without any, the plain tail.
        assert_eq!(
            excerpt("fine\n", "Error: × installing\n"),
            "Error: × installing"
        );
        assert_eq!(excerpt("a\n", "b\n"), "a\nb");
    }

    #[test]
    fn failing_source_carries_code_and_stderr_tail() {
        let err = (1..=25)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let r = read_output(1, &frame(0, 3, "stdout that is not the reason", &err));
        let e = r[0].as_ref().unwrap_err();
        assert!(
            orquesta_core::Message::message(e, orquesta_core::Locale::En).contains("exited 3"),
            "{e}"
        );
        // Only the tail: the first lines of a long dump do not help.
        assert!(
            e.to_string().contains("line 25") && !e.to_string().contains("line 1\n"),
            "{e}"
        );
    }

    #[test]
    fn mix_keeps_order_and_each_source_text() {
        let mut bytes = frame(0, 0, "first\n", "");
        bytes.extend(frame(1, 1, "", "could not download"));
        bytes.extend(frame(2, 0, "third", ""));
        assert_eq!(
            read_output(3, &bytes),
            vec![
                Ok("first\n".into()),
                Err(SourceError::Exited {
                    code: 1,
                    tail: "could not download".into()
                }),
                Ok("third".into())
            ]
        );
    }

    #[test]
    fn source_not_reporting_is_error_and_no_panic() {
        let mut bytes = frame(0, 0, "one", "");
        bytes.extend(frame(2, 0, "three", ""));
        let r = read_output(3, &bytes);
        assert_eq!(r[0], Ok("one".into()));
        assert_eq!(r[1], Err(SourceError::NoReport));
        assert_eq!(r[2], Ok("three".into()));

        // A truncated body (the container died halfway) does not break either: that source did not report.
        let mut truncated = frame(0, 0, "texto largo", "");
        truncated.truncate(truncated.len() - 3);
        assert!(read_output(1, &truncated)[0].is_err());
    }

    #[test]
    fn text_can_carry_marker_inside_without_running_edge() {
        // The copy is a complete header: splitting only by lines would cut here. The length decides.
        let inside = "before\n\x1e\x1eORQUESTA-SOURCE 1 0 3 4\x1e\x1e\nafter";
        assert_eq!(
            read_output(1, &frame(0, 0, inside, "")),
            vec![Ok(inside.to_string())]
        );
        // And a marker without a valid header is text, not a frame.
        let loose = "text \x1e\x1eORQUESTA-SOURCE inside\nmore text";
        assert_eq!(
            read_output(1, &frame(0, 0, loose, "")),
            vec![Ok(loose.to_string())]
        );
    }

    #[test]
    fn repeated_or_out_of_batch_index_does_not_clobber_first() {
        let mut bytes = frame(0, 0, "first", "");
        bytes.extend(frame(0, 0, "second", ""));
        bytes.extend(frame(9, 0, "ghost", ""));
        assert_eq!(read_output(1, &bytes), vec![Ok("first".into())]);
    }

    #[test]
    fn script_and_parsing_agree_on_marker_inside_text() {
        // Without docker: the script runs with the host's `sh` and the parser reads it. It tests the whole
        // format (quotes, lengths, marker) and that a source that copies the marker does not run past its edge.
        let inside = "line\n\x1e\x1eORQUESTA-SOURCE 9 0 0 0\x1e\x1e\nother";
        let g = script(&[
            source("a", &format!("printf '%s' '{inside}'")),
            source("b", "echo fails >&2; exit 7"),
        ]);
        let output = std::process::Command::new("sh")
            .args(["-c", &g])
            .output()
            .unwrap();
        let r = read_output(2, &output.stdout);
        assert_eq!(r[0], Ok(inside.into()));
        assert!(
            matches!(r[1], Err(SourceError::Exited { code: 7, .. })),
            "{:?}",
            r[1]
        );
    }
}
