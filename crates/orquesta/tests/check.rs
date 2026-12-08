//! The check runs in the container: here with a fake `docker` that runs what comes after the image.
//! A separate test binary, because it changes the process's own `PATH`.
#![expect(clippy::disallowed_methods, reason = "tests set up the disk by hand")]

use orquesta_domain::check::{Check, Wait};
use orquesta_env::check::{self, Failure, TextSource};
use orquesta_env::origin::Origin;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

const FAKE_DOCKER: &str = r#"#!/bin/sh
printf '%s ' "$@" >> "$DOCKER_LOG"; echo >> "$DOCKER_LOG"
[ "$1" = image ] && exit 0
while [ $# -gt 0 ]; do
  case "$1" in orquesta-agents|orquesta-project-*) shift; break ;; esac
  shift
done
exec "$@"
"#;

/// The tests in this binary share `PATH`, `DOCKER_LOG` and the process's credentials: they run one
/// at a time, or one overwrites the other's environment while it runs.
static ENVIRONMENT: Mutex<()> = Mutex::new(());

fn prepare(d: &tempfile::TempDir) {
    let bin = d.path().join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("docker"), FAKE_DOCKER).unwrap();
    fs::set_permissions(bin.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    unsafe {
        std::env::set_var(
            "PATH",
            format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
        );
        std::env::set_var("CLAUDE_CODE_OAUTH_TOKEN", "x");
        std::env::set_var("OPENROUTER_API_KEY", "x");
        std::env::set_var("DOCKER_LOG", d.path().join("docker.log"));
    }
}

fn turn() -> std::sync::MutexGuard<'static, ()> {
    ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// How many `docker run` calls have been made: the fake `docker` records one line per invocation.
fn runs(d: &tempfile::TempDir) -> usize {
    let log = fs::read_to_string(d.path().join("docker.log")).unwrap_or_default();
    log.lines().filter(|l| l.starts_with("run ")).count()
}

#[test]
fn a_check_that_does_not_meet_brings_the_command_and_the_output() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);

    let c = Check {
        name: "x".into(),
        command: "echo hello; exit 3".into(),
        wait: Wait::Pass,
    };
    let e = check::run(d.path(), d.path(), "01-x", &c, &Origin::cli()).unwrap_err();
    assert!(matches!(e, Failure::NotMet { .. }));
    let e = e.message(orquesta_core::Locale::En);
    assert!(
        e.contains("expected pass") && e.contains("exited 3") && e.contains("hello"),
        "{e}"
    );
    assert!(d.path().join("01-x.log").exists());

    let ok = Check {
        wait: Wait::Code(3),
        ..c
    };
    assert!(check::run(d.path(), d.path(), "02-x", &ok, &Origin::cli()).is_ok());
    // What could not even be launched is an error, not a gate.
    let missing = d.path().join("does-not-exist");
    assert!(matches!(
        check::run(&missing, d.path(), "03-x", &ok, &Origin::cli()),
        Err(e) if !matches!(e, Failure::NotMet { .. })
    ));
    // A check runs what an agent wrote: it does not receive credentials.
    let docker = fs::read_to_string(d.path().join("docker.log")).unwrap();
    assert!(
        !docker.contains("CLAUDE_CODE_OAUTH_TOKEN") && !docker.contains("OPENROUTER_API_KEY"),
        "{docker}"
    );
}

#[test]
fn a_command_that_does_not_exist_is_an_error_with_any_wait() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);
    for wait in [Wait::Pass, Wait::Failure] {
        let c = Check {
            name: "x".into(),
            command: "exit 127".into(),
            wait,
        };
        assert!(matches!(
            check::run(d.path(), d.path(), "01-x", &c, &Origin::cli()),
            Err(e) if !matches!(e, Failure::NotMet { .. })
        ));
    }
}

#[test]
fn a_batch_of_sources_runs_in_a_container_and_then_uses_the_cache() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);

    let sources = vec![
        TextSource {
            key: "https://one.example/a".into(),
            command: "printf 'one: hello\\n'".into(),
            cache: true,
        },
        TextSource {
            key: "docs/dos.md".into(),
            command: "printf 'no network\\n' >&2; exit 3".into(),
            cache: false,
        },
        TextSource {
            key: "https://three.example/b".into(),
            command: "printf 'three\\nwith two lines\\n'".into(),
            cache: true,
        },
    ];
    let r = check::texts(d.path(), d.path(), "area-01", &sources, &Origin::cli()).unwrap();
    assert_eq!(r.len(), 3);
    assert_eq!(r[0].key, sources[0].key);
    assert_eq!(r[0].outcome.as_deref(), Ok("one: hello\n"));
    // The one that fails does not break the batch: its error carries the code and what it wrote.
    let e = r[1].outcome.as_ref().unwrap_err();
    let es = orquesta_core::Message::message(e, orquesta_core::Locale::En);
    assert!(es.contains("exited 3") && es.contains("no network"), "{es}");
    assert_eq!(r[2].outcome.as_deref(), Ok("three\nwith two lines\n"));
    // ONE container for the three sources, not one per citation.
    assert_eq!(runs(&d), 1);
    assert!(d.path().join("area-01-sources.log").exists());

    // The cache keeps only what succeeded: two files, and the failing source's is not there.
    let mut cache: Vec<String> = fs::read_dir(d.path().join("sources"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    cache.sort();
    assert_eq!(cache.len(), 2, "{cache:?}");

    // Second call with the ones that succeeded: the text comes from the cache, and no container starts.
    let ok = vec![sources[0].clone(), sources[2].clone()];
    let other = check::texts(d.path(), d.path(), "area-01", &ok, &Origin::cli()).unwrap();
    assert_eq!(
        other,
        vec![
            check::SourceOutcome {
                key: ok[0].key.clone(),
                outcome: Ok("one: hello\n".into())
            },
            check::SourceOutcome {
                key: ok[1].key.clone(),
                outcome: Ok("three\nwith two lines\n".into())
            },
        ]
    );
    assert_eq!(runs(&d), 1, "the cache must avoid the second docker run");

    // A failure is not cached: if it is needed again, it is retried (with a batch of one).
    let alone = check::texts(
        d.path(),
        d.path(),
        "area-01",
        &sources[1..2],
        &Origin::cli(),
    )
    .unwrap();
    assert!(alone[0].outcome.is_err());
    assert_eq!(runs(&d), 2);
}

#[test]
fn a_local_path_is_not_cached_because_the_file_can_change() {
    let _turn = turn();
    let d = tempfile::tempdir().unwrap();
    prepare(&d);

    let f = TextSource {
        key: "docs/x.md".into(),
        command: "printf 'today\\n'".into(),
        cache: false,
    };
    let a = check::texts(
        d.path(),
        d.path(),
        "local-01",
        std::slice::from_ref(&f),
        &Origin::cli(),
    )
    .unwrap();
    assert_eq!(a[0].outcome.as_deref(), Ok("today\n"));
    let b = check::texts(
        d.path(),
        d.path(),
        "local-02",
        std::slice::from_ref(&f),
        &Origin::cli(),
    )
    .unwrap();
    assert_eq!(b[0].outcome.as_deref(), Ok("today\n"));
    // Two reads, two containers: a local path cannot keep the old text.
    assert_eq!(runs(&d), 2);
    assert!(
        fs::read_dir(d.path().join("sources"))
            .unwrap()
            .next()
            .is_none(),
        "the path was not cached"
    );
}
