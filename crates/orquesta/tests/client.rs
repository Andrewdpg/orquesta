//! 12b-3: with a live server, the CLI sends it the action through the socket and follows the operation.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests set up the disk by hand"
)]

use orquesta_core::{Discard, Discardable};
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Output};
use std::time::Duration;

/// The CLI with its own home: no other server can see this test's server.
// Why: not `common::orquesta`: that one fakes docker/claude for a project; this one drives the bare CLI against a server the test started.
fn orquesta(home: &Path, dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_orquesta"))
        .env("LANG", "en_US.UTF-8")
        .args(args)
        .current_dir(dir)
        .env("ORQUESTA_HOME", home)
        .env("HOME", dir)
        .env_remove("XDG_DATA_HOME")
        .env_remove("ORQUESTA_LOCAL")
        .output()
        .unwrap()
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        // ignored: the test's server may already have exited.
        self.0.kill().ignore(Discard::Cleanup);
        self.0.wait().ignore(Discard::Cleanup);
    }
}

fn bring_up(home: &Path, dir: &Path) -> Server {
    let child = Command::new(env!("CARGO_BIN_EXE_orquesta"))
        .env("LANG", "en_US.UTF-8")
        .args(["ui", "--no-open", "--listen", "127.0.0.1:0"])
        .current_dir(dir)
        .env("ORQUESTA_HOME", home)
        .env("HOME", dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let s = Server(child);
    let socket = home.join("run/server.sock");
    for _ in 0..100 {
        if std::os::unix::net::UnixStream::connect(&socket).is_ok() {
            return s;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the server did not open {}", socket.display());
}

fn text(o: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn with_live_server_action_goes_through_socket() {
    let home = tempfile::tempdir().unwrap();
    let p = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(
        p.path().join("comb.yaml"),
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/]}\n",
    )
    .unwrap();
    // Before starting the server, in-process: otherwise the CLI would start one in the background.
    let o = orquesta(
        home.path(),
        p.path(),
        &["--local", "propose", "md1", "@comb.yaml"],
    );
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));

    let _server = bring_up(home.path(), outside.path());
    let _background = BackgroundServer(home.path().to_path_buf());
    // From a subfolder: the CLI walks up to `.orquesta/project.yaml`, like git does.
    let sub = p.path().join("docs/sub");
    fs::create_dir_all(&sub).unwrap();
    let o = orquesta(home.path(), &sub, &["module", "md1", "auth"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(
        text(&o).contains("on the server: operation"),
        "{}",
        text(&o)
    );
    assert!(
        !sub.join(".orquesta").exists(),
        "it does not create a project in the subfolder"
    );

    let o = orquesta(home.path(), p.path(), &["pending", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v[0]["module"], "auth", "{v}");

    // Proposing and editing write the store: with the server live, the owner process does them.
    let o = orquesta(home.path(), p.path(), &["propose", "md2", "@comb.yaml"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(text(&o).contains("`md2` proposed"), "{}", text(&o));
    fs::write(
        p.path().join("comb2.yaml"),
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: OTRA, writes: [docs/]}\n",
    )
    .unwrap();
    let o = orquesta(home.path(), p.path(), &["edit", "md2", "@comb2.yaml"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    let o = orquesta(home.path(), p.path(), &["pending", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        v.as_array().unwrap().iter().any(|t| t["job"] == "md2"),
        "{v}"
    );

    // A job that does not exist: the server rejects it and the CLI exits with 1.
    let o = orquesta(home.path(), p.path(), &["approve", "noexiste"]);
    assert_eq!(o.status.code(), Some(66), "{}", text(&o));
}

/// The server the CLI started in the background: it is cut when the test ends.
struct BackgroundServer(std::path::PathBuf);

impl Drop for BackgroundServer {
    fn drop(&mut self) {
        let json = fs::read_to_string(self.0.join("server.json")).unwrap_or_default();
        if let Some(pid) = serde_json::from_str::<serde_json::Value>(&json)
            .ok()
            .and_then(|v| v["pid"].as_u64())
        {
            Command::new("kill")
                .arg(pid.to_string())
                .status()
                .ignore(Discard::Cleanup);
        }
    }
}

/// 12b-5: without a live server, the first action starts one in the background and uses it; the next
/// command finds that one.
#[test]
fn without_server_the_cli_starts_one_in_the_background() {
    let home = tempfile::tempdir().unwrap();
    let p = tempfile::tempdir().unwrap();
    let _background = BackgroundServer(home.path().to_path_buf());
    fs::write(
        p.path().join("comb.yaml"),
        "steps:\n  - {name: author, harness: claude, model: m, session: new, task: PRODUCE, writes: [docs/]}\n",
    )
    .unwrap();
    let o = orquesta(home.path(), p.path(), &["propose", "md1", "@comb.yaml"]);
    let log = fs::read_to_string(home.path().join("logs/server.log")).unwrap_or_default();
    assert_eq!(o.status.code(), Some(0), "{}\nlog: {log}", text(&o));
    assert!(text(&o).contains("server started, pid"), "{}", text(&o));
    assert!(home.path().join("logs/server.log").is_file());

    let o = orquesta(home.path(), p.path(), &["module", "md1", "auth"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(!text(&o).contains("server started"), "{}", text(&o));
    assert!(
        text(&o).contains("on the server: operation"),
        "{}",
        text(&o)
    );

    let o = orquesta(home.path(), p.path(), &["server", "--background"]);
    assert!(text(&o).contains("already running"), "{}", text(&o));

    // With `--local` and a live server, the command goes to that one and says so (a project decision, 12b-6).
    let o = orquesta(home.path(), p.path(), &["--local", "module", "md1"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(text(&o).contains("a server is running"), "{}", text(&o));
}
