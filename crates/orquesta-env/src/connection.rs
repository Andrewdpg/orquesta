//! Connect a harness: the login runs in a container without the project, and what it produces stays in
//! the installation's store ([`crate::credentials`]). The same flow serves the CLI and the UI:
//! the provider's CLI is launched behind a pty (`script`), the login link is awaited, the person
//! pastes the code and orquesta writes it into the process input.
//!
//! The process output may carry the token (Claude prints it at the end): it never leaves here. Outwards
//! only the link and the [`State`] travel.

use crate::credentials;
use crate::{Error, R};
use orquesta_core::{Discard, Discardable, take};
use orquesta_domain::harness::Harness;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How a harness is connected.
pub enum Login {
    /// The provider's CLI prints a link and waits for a code on the standard input.
    Oauth(Oauth),
    /// One API key per provider; orquesta writes it to the store's `auth.json` (`path`).
    ApiKey {
        providers: &'static [&'static str],
        path: PathBuf,
    },
}

/// How to extract from the output a token that the CLI prints, and where to store it.
pub type PrintedToken = (fn(&str) -> Option<String>, PathBuf);

pub struct Oauth {
    /// The shell line that runs inside the container.
    pub command: &'static str,
    /// `(host, container, read_only)`.
    pub mounts: Vec<(PathBuf, &'static str, bool)>,
    /// If the CLI prints the token instead of storing it: how to extract it from the output and where to store it.
    pub token: Option<PrintedToken>,
}

/// What is visible of a connection in progress. It never carries the process output.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Starting,
    Waiting { link: String },
    Connected,
    Failure { reason: String },
}

/// Cap on the output kept in memory: the login's is a few KB.
const OUTPUT_CAP: usize = 1 << 20;

/// The login's `docker run`. The fixed name per harness prevents two logins of the same harness at once.
pub fn command(harness: Harness, o: &Oauth) -> R<Command> {
    crate::container::ensure_image()?;
    let store = credentials::store()?;
    credentials::create_dir(&store)?;
    for (host, _, _) in &o.mounts {
        if !host.exists() {
            credentials::create_dir(host)?;
        }
    }
    let md = std::fs::metadata(&store).map_err(|source| Error::Metadata {
        path: store.clone(),
        source,
    })?;
    let name = container_name(harness);
    // A previous login that was left hanging (the UI restarted) must not block this one.
    Command::new("docker")
        .args(["rm", "-f", &name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ignore(Discard::Cleanup); // ignored: if there was no container, there is nothing to remove
    let mut c = Command::new("docker");
    c.args(["run", "--rm", "-i", "--init", "--name", &name]);
    as_owner_with_scratch_home(&mut c, &md);
    for (host, inside, ro) in &o.mounts {
        let suffix = if *ro { ":ro" } else { "" };
        c.args(["-v", &format!("{}:{inside}{suffix}", host.display())]);
    }
    // Wide columns: a TUI does not split the link or the token across two lines.
    let line = format!("stty cols 4000 rows 50; {}", o.command);
    c.args([
        crate::container::IMAGE,
        "script",
        "-qfec",
        &line,
        "/dev/null",
    ]);
    Ok(c)
}

pub fn container_name(harness: Harness) -> String {
    format!("orquesta-conexion-{}", harness.name())
}

pub struct Connection {
    child: Child,
    input: Option<ChildStdin>,
    output: Arc<Mutex<Vec<u8>>>,
    /// The threads copying stdout and stderr: the last bytes (the token) arrive as the process ends.
    readers: Vec<std::thread::JoinHandle<()>>,
    token: Option<PrintedToken>,
    end: Option<State>,
    /// The login's container: killing the docker client does not stop it.
    container: Option<String>,
}

impl Connection {
    pub fn start_login(
        mut c: Command,
        token: Option<PrintedToken>,
        container: Option<String>,
    ) -> R<Self> {
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| Error::CouldNotExecute {
                program: c.get_program().to_string_lossy().into_owned(),
                source,
            })?;
        let output = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        for source in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let target = Arc::clone(&output);
            readers.push(std::thread::spawn(move || copy(source, &target)));
        }
        Ok(Self {
            input: child.stdin.take(),
            child,
            output,
            readers,
            token,
            end: None,
            container,
        })
    }

    fn text(&self) -> String {
        let b = take(&self.output);
        String::from_utf8_lossy(&b).into_owned()
    }

    /// Writes the code as if the person typed it and pressed Enter.
    pub fn code(&mut self, code: &str) -> R<()> {
        let code = code.trim();
        if code.is_empty() || code.contains(['\n', '\r']) {
            return Err(Error::InvalidLoginCode);
        }
        let e = self.input.as_mut().ok_or(Error::LoginWithoutInput)?;
        // `\r` is Enter both for a TUI in raw mode and for a line in cooked mode. It goes apart:
        // Claude's TUI takes a long write (a real `code#state` is ~130 chars) as a paste, and an
        // Enter inside the paste does not submit, so the login hung until the timeout.
        e.write_all(code.as_bytes())
            .and_then(|()| e.flush())
            .and_then(|()| {
                std::thread::sleep(Duration::from_millis(500));
                e.write_all(b"\r")
            })
            .and_then(|()| e.flush())
            .map_err(|source| Error::LoginRejectsCode { source })
    }

    pub fn state(&mut self) -> State {
        if let Some(end) = &self.end {
            return end.clone();
        }
        let finished = match self.child.try_wait() {
            Ok(t) => t,
            Err(e) => {
                return self.finish(State::Failure {
                    reason: e.to_string(),
                });
            }
        };
        let Some(st) = finished else {
            let text = self.text();
            // A TUI that failed and offers to retry never exits on its own: say why now, not at the timeout.
            if let Some(reason) = retry_error(&text) {
                self.cancel();
                return self.finish(State::Failure { reason });
            }
            return match link(&text) {
                Some(link) => State::Waiting { link },
                None => State::Starting,
            };
        };
        // The pipes close with the process: read to the end before looking for the token.
        for r in self.readers.drain(..) {
            r.join().ignore(Discard::Cleanup); // ignored: a reader that panicked only loses output
        }
        if !st.success() {
            // The reason is the exit code, not the output: the output may hold something not to be shown.
            return self.finish(State::Failure {
                reason: format!("login exited with {st}"),
            });
        }
        let end = match self.token.take() {
            None => State::Connected,
            Some((extract, path)) => match extract(&screen(&self.text())) {
                None => State::Failure {
                    reason: "login exited without delivering a token".into(),
                },
                Some(t) => match credentials::save(&path, &t) {
                    Ok(()) => State::Connected,
                    Err(e) => State::Failure {
                        reason: e.to_string(),
                    },
                },
            },
        };
        self.finish(end)
    }

    fn finish(&mut self, end: State) -> State {
        // The output may hold the token: keep no more than necessary.
        take(&self.output).clear();
        self.end = Some(end.clone());
        end
    }

    /// Waits until the state stops being `Starting` or `max` elapses.
    pub fn wait_change(&mut self, max: Duration) -> State {
        let deadline = Instant::now() + max;
        loop {
            let e = self.state();
            if !matches!(e, State::Starting) || Instant::now() >= deadline {
                return e;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits for the process to end, up to `max`.
    pub fn wait_end(&mut self, max: Duration) -> State {
        let deadline = Instant::now() + max;
        loop {
            let e = self.state();
            if matches!(e, State::Connected | State::Failure { .. }) {
                return e;
            }
            if Instant::now() >= deadline {
                self.cancel();
                return self.finish(State::Failure {
                    reason: "login did not finish in time".into(),
                });
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    pub fn cancel(&mut self) {
        if let Some(n) = &self.container {
            Command::new("docker")
                .args(["rm", "-f", n])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .ignore(Discard::Cleanup); // ignored: if it already finished, there is no container
        }
        self.child.kill().ignore(Discard::Cleanup); // ignored: if it already finished, there is nothing to kill
        self.child.wait().ignore(Discard::Cleanup); // ignored: only reaps the process
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.end.is_none() {
            self.cancel();
        }
    }
}

fn copy(mut source: Box<dyn Read + Send>, target: &Mutex<Vec<u8>>) {
    let mut buf = [0u8; 4096];
    while let Some(n) = source.read(&mut buf).discard(Discard::Accessory) {
        if n == 0 {
            break;
        }
        let mut d = take(target);
        if d.len() + n <= OUTPUT_CAP {
            d.extend_from_slice(&buf[..n]);
        }
    }
}

/// The first `https://` link in the output, cut where the URL ends (space, quotes or
/// the control characters of a terminal hyperlink).
pub fn link(text: &str) -> Option<String> {
    let from = text.find("https://")?;
    let url: String = text[from..]
        .chars()
        .take_while(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '`'))
        .collect();
    Some(url)
}

/// A login TUI that failed shows its error and waits for "Press Enter to retry" without exiting:
/// the reason is the error it shows. The code is masked and the token does not exist yet.
fn retry_error(text: &str) -> Option<String> {
    const RETRY: &str = "Press Enter to retry";
    let screen = screen(text);
    let lines: Vec<&str> = screen
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let i = lines.iter().rposition(|l| l.contains(RETRY))?;
    let same_line = lines[i].split(RETRY).next()?.trim();
    let error = if same_line.is_empty() {
        lines[..i].last()?
    } else {
        same_line
    };
    Some(format!("{error}; paste the whole code of the latest link"))
}

/// Rows of the pty the login runs in (`stty rows` in [`command`]).
const SCREEN_ROWS: usize = 50;

fn row(rows: &mut Vec<Vec<char>>, r: usize) -> &mut Vec<char> {
    if rows.len() <= r {
        rows.resize(r + 1, Vec::new());
    }
    &mut rows[r]
}

/// One `ESC [ params end` sequence of [`screen`]: cursor moves and erases; the rest (colors,
/// modes) does not change the text.
fn csi(rows: &mut Vec<Vec<char>>, (r, c): (&mut usize, &mut usize), params: &str, end: char) {
    let arg = |i: usize| {
        params
            .split(';')
            .nth(i)
            .and_then(|p| p.parse::<usize>().discard(Discard::NotTheShape))
    };
    // Moves count at least 1; `ESC[0A` moves one, like a terminal.
    let n = |i: usize| arg(i).unwrap_or(1).max(1);
    match end {
        'A' => *r = r.saturating_sub(n(0)),
        'B' => *r += n(0),
        'C' => *c += n(0),
        'D' => *c = c.saturating_sub(n(0)),
        'G' => *c = n(0) - 1,
        'H' | 'f' => {
            *r = rows.len().saturating_sub(SCREEN_ROWS) + n(0) - 1;
            *c = n(1) - 1;
        }
        'K' => {
            let line = row(rows, *r);
            match arg(0).unwrap_or(0) {
                0 => line.truncate(*c),
                1 => line.iter_mut().take(*c + 1).for_each(|x| *x = ' '),
                _ => line.clear(),
            }
        }
        'J' => match arg(0).unwrap_or(0) {
            0 => {
                row(rows, *r).truncate(*c);
                rows.truncate(*r + 1);
            }
            _ => rows.clear(),
        },
        _ => {}
    }
}

/// The text a terminal would show for this output. Claude's TUI redraws only the cells that
/// change and jumps over the rest with cursor moves, so the bytes do not hold the text in order:
/// a token drawn over an earlier frame arrives in pieces. One cell per char; rows never scroll away.
fn screen(text: &str) -> String {
    let mut rows: Vec<Vec<char>> = Vec::new();
    let (mut r, mut c, mut saved) = (0usize, 0usize, (0usize, 0usize));
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        match ch {
            '\x1b' => match it.next() {
                Some('[') => {
                    let mut params = String::new();
                    let Some(end) = it.find(|d| {
                        let end = d.is_ascii_alphabetic() || *d == '~';
                        if !end {
                            params.push(*d);
                        }
                        end
                    }) else {
                        break;
                    };
                    csi(&mut rows, (&mut r, &mut c), &params, end);
                }
                // OSC (terminal hyperlinks, titles): up to BEL or ESC \.
                Some(']') => {
                    while let Some(d) = it.next() {
                        if d == '\x07' || (d == '\x1b' && it.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                // Charset selection (`ESC ( B`) carries one more char.
                Some('(' | ')') => {
                    it.next();
                }
                Some('7') => saved = (r, c),
                Some('8') => (r, c) = saved,
                _ => {}
            },
            '\r' => c = 0,
            '\n' => r += 1,
            '\x08' => c = c.saturating_sub(1),
            ch if ch.is_control() => {}
            ch => {
                let line = row(&mut rows, r);
                if line.len() <= c {
                    line.resize(c + 1, ' ');
                }
                line[c] = ch;
                c += 1;
            }
        }
    }
    rows.iter()
        .map(|l| l.iter().collect::<String>().trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes the API key of `provider` to the store's opencode `auth.json`, keeping the others.
pub fn save_key(path: &std::path::Path, provider: &str, key: &str) -> R<()> {
    let key = key.trim();
    if key.is_empty() || key.contains(['\n', '\r']) {
        return Err(Error::InvalidCredentialValue {
            key: provider.to_string(),
        });
    }
    let mut auth: serde_json::Map<String, serde_json::Value> = match credentials::read(path)? {
        // An unreadable one is not overwritten with just the new key: the others would be lost (8s).
        Some(t) => serde_json::from_str(&t).map_err(|source| orquesta_core::Error::Json {
            path: path.to_path_buf(),
            source,
        })?,
        None => Default::default(),
    };
    auth.insert(
        provider.to_string(),
        serde_json::json!({ "type": "api", "key": key }),
    );
    let text = serde_json::Value::Object(auth).to_string();
    credentials::save(path, &text)
}

/// The identity of a container without a project: the credentials folder's owner, so what it writes is
/// the user's, and a scratch home that dies with the container.
fn as_owner_with_scratch_home(c: &mut Command, md: &std::fs::Metadata) {
    c.args(["--user", &format!("{}:{}", md.uid(), md.gid())]);
    c.args([
        "--tmpfs",
        "/home/agente:mode=1777",
        "-e",
        "HOME=/home/agente",
    ]);
}

/// Runs the harness test ([`crate::harness::smoke_test`]) with its credential, in a container without
/// a project. `Err` carries the last line it wrote, without any value of the credentials.
pub fn probe(harness: Harness) -> R<Result<(), String>> {
    crate::container::ensure_image()?;
    let store = credentials::store()?;
    credentials::create_dir(&store)?;
    let md = std::fs::metadata(&store).map_err(|source| Error::Metadata {
        path: store.clone(),
        source,
    })?;
    let mut c = Command::new("docker");
    c.args(["run", "--rm", "--init"]);
    as_owner_with_scratch_home(&mut c, &md);
    crate::harness::credentials(harness, &mut c, &store, &[], None)?;
    c.args([
        crate::container::IMAGE,
        "sh",
        "-c",
        crate::harness::smoke_test(harness),
    ]);
    let secrets: Vec<String> = c
        .get_envs()
        .filter_map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        // Why: these are exactly the values given to the container (known here, not guessed); the
        // length floor only keeps a short value like `1` from blanking unrelated words in the line.
        .filter(|v| v.len() >= 8)
        .collect();
    let output = c
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::CouldNotExecute {
            program: "docker".into(),
            source,
        })?;
    if output.status.success() {
        return Ok(Ok(()));
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(Err(reason(&text, &secrets, output.status)))
}

/// The last non-empty line, without any of the `secrets` and trimmed.
fn reason(text: &str, secrets: &[String], state: std::process::ExitStatus) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    let mut l = line.to_string();
    for s in secrets {
        l = l.replace(s.as_str(), "…");
    }
    let l: String = l.chars().take(300).collect();
    if l.is_empty() {
        format!("the check ended with {state}")
    } else {
        l
    }
}

/// `orquesta providers import`: copies the machine's old credential into the store. It never
/// runs on its own: the person asks for it. It does not overwrite a credential already in the store.
pub fn import(harness: Harness) -> R<Option<PathBuf>> {
    let home = crate::home::home()?;
    let dir = credentials::dir_of(harness.name())?;
    let ya = |p: &std::path::Path| -> R<()> {
        if p.exists() {
            Err(Error::AlreadyConnected {
                harness: harness.name().into(),
            })
        } else {
            Ok(())
        }
    };
    // The file of orquesta versions before the store, which `import` reads once: its name stays.
    let old = home.join(".config/orquesta/credenciales");
    let old_key = |key: &str| -> R<Option<String>> {
        Ok(credentials::read(&old)?.and_then(|t| {
            t.lines().find_map(|l| {
                l.split_once('=')
                    .filter(|(k, v)| k.trim() == key && !v.trim().is_empty())
                    .map(|(_, v)| v.trim().to_string())
            })
        }))
    };
    match harness {
        Harness::Claude => {
            let target = dir.join("token");
            ya(&target)?;
            let Some(t) = old_key("CLAUDE_CODE_OAUTH_TOKEN")? else {
                return Ok(None);
            };
            credentials::save(&target, &t)?;
            Ok(Some(target))
        }
        Harness::Opencode => {
            let target = dir.join("auth.json");
            ya(&target)?;
            let origin = home.join(".local/share/opencode/auth.json");
            let mut imported = false;
            if let Some(t) = credentials::read(&origin)? {
                // An unreadable one is not copied as `null` (8s).
                let v: serde_json::Value =
                    serde_json::from_str(&t).map_err(|source| orquesta_core::Error::Json {
                        path: origin.clone(),
                        source,
                    })?;
                credentials::save(&target, &v.to_string())?;
                imported = true;
            }
            if let Some(k) = old_key("OPENROUTER_API_KEY")? {
                save_key(&target, "openrouter", &k)?;
                imported = true;
            }
            Ok(imported.then_some(target))
        }
        Harness::Agy => {
            let relative = "antigravity-cli/antigravity-oauth-token";
            let target = dir.join(relative);
            ya(&target)?;
            let origin = home.join(".gemini").join(relative);
            if !origin.is_file() {
                return Ok(None);
            }
            credentials::create_dir(target.parent().unwrap_or(&dir))?;
            // It is copied without reading it: the content does not pass through orquesta.
            orquesta_core::file::copy(&origin, &target).map_err(|e| Error::WriteAtPath {
                path: target.clone(),
                source: e.in_io(),
            })?;
            std::fs::set_permissions(&target, std::os::unix::fs::PermissionsExt::from_mode(0o600))
                .map_err(|source| Error::WriteAtPath {
                    path: target.clone(),
                    source,
                })?;
            Ok(Some(target))
        }
    }
}

/// Removes the harness's credential from the store.
pub fn disconnect(harness: Harness) -> R<()> {
    let dir = credentials::dir_of(harness.name())?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::WriteAtPath { path: dir, source }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake login: prints a link split by a terminal hyperlink, reads the code and,
    /// if it is the expected one, prints the token.
    fn fake(token_ok: bool) -> Command {
        let mut c = Command::new("sh");
        let end = if token_ok {
            "echo \"your token: sk-falso-$codigo\""
        } else {
            "exit 3"
        };
        c.args([
            "-c",
            &format!(
                "printf '\\033]8;id=1;https://ejemplo.test/login?x=1\\007open\\033]8;;\\007\\n'; \
                 codigo=$(dd bs=1 count=4 2>/dev/null | tr -d '\\r'); {end}"
            ),
        ]);
        c
    }

    fn extract(s: &str) -> Option<String> {
        let i = s.find("sk-falso-")?;
        Some(s[i..].split_whitespace().next()?.to_string())
    }

    #[test]
    fn flow_shows_link_stores_token_and_does_not_expose_it() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("claude/token");
        let mut c =
            Connection::start_login(fake(true), Some((extract, path.clone())), None).unwrap();
        assert_eq!(
            c.wait_change(Duration::from_secs(5)),
            State::Waiting {
                link: "https://ejemplo.test/login?x=1".into()
            }
        );
        assert!(c.code("a\nb").is_err());
        c.code("abc").unwrap();
        assert_eq!(c.wait_end(Duration::from_secs(5)), State::Connected);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "sk-falso-abc\n");
        assert!(
            c.text().is_empty(),
            "the output with the token stayed in memory"
        );
    }

    #[test]
    fn failed_login_states_exit_code_not_output() {
        let d = tempfile::tempdir().unwrap();
        let mut c = Connection::start_login(fake(false), Some((extract, d.path().join("t"))), None)
            .unwrap();
        c.wait_change(Duration::from_secs(5));
        c.code("abc").unwrap();
        match c.wait_end(Duration::from_secs(5)) {
            State::Failure { reason } => {
                assert!(reason.contains('3'), "{reason}");
                assert!(!reason.contains("ejemplo.test"), "{reason}");
            }
            e => panic!("{e:?}"),
        }
        assert!(!d.path().join("t").exists());
    }

    /// The real output of `claude setup-token` after a rejected code (frames trimmed): it redraws
    /// only what changed, so "Request" over the previous frame arrives as "Requ" + jump + "st".
    #[test]
    fn retry_error_shows_the_error_of_the_screen() {
        let tui = "OAuth error: Request pending\r\nwait\r\n\
                   \x1b[2A\x1b[14GRequ\x1b[19Gst\x1b[22Gfailed with status code 400\x1b[K\
                   \r\x1b[1BPress\x1b[7GEnter\x1b[13Gto\x1b[16Gretry.\x1b[K";
        assert_eq!(
            retry_error(tui).as_deref(),
            Some(
                "OAuth error: Request failed with status code 400; paste the whole code of the latest link"
            )
        );
        assert_eq!(retry_error("Paste code here if prompted >"), None);
    }

    /// A token drawn over an earlier frame: the cells that did not change are skipped.
    #[test]
    fn screen_joins_a_token_drawn_in_pieces() {
        let token = format!(
            "sk-ant-oat01-{}{}{}",
            "a".repeat(10),
            "b".repeat(50),
            "a".repeat(10)
        );
        let raw = format!(
            "{}\r\nend\x1b[1A\rsk-ant-oat01-\x1b[24G{}\x1b[84G\x1b[K\r\n",
            "a".repeat(120),
            "b".repeat(50)
        );
        assert!(!raw.contains(&token));
        assert_eq!(screen(&raw), format!("{token}\nend"));
    }

    #[test]
    fn test_reason_does_not_carry_credentials() {
        use std::os::unix::process::ExitStatusExt;
        let st = std::process::ExitStatus::from_raw(256);
        let m = reason(
            "x\nerror: key sk-secret-123 rejected\n\n",
            &["sk-secret-123".into()],
            st,
        );
        assert_eq!(m, "error: key … rejected");
        assert!(reason("", &[], st).contains("ended"));
    }

    #[test]
    fn save_key_keeps_other_providers() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("opencode/auth.json");
        save_key(&r, "opencode-go", "k1").unwrap();
        save_key(&r, "openrouter", "k2").unwrap();
        save_key(&r, "opencode-go", "k3").unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&r).unwrap()).unwrap();
        assert_eq!(v["opencode-go"]["key"], "k3");
        assert_eq!(v["openrouter"]["key"], "k2");
        assert_eq!(v["openrouter"]["type"], "api");
        assert!(save_key(&r, "openrouter", " ").is_err());
    }

    /// An unreadable `auth.json` is not overwritten with just the new key: the others would be lost (8s).
    #[test]
    fn save_key_does_not_clobber_unreadable_auth() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("auth.json");
        crate::credentials::save(&path, "{roto").unwrap();
        let r = save_key(&path, "openrouter", "k");
        assert!(
            orquesta_core::Discardable::discard(r.as_ref(), orquesta_core::Discard::NotTheShape)
                .is_none(),
            "{r:?}"
        );
        assert_eq!(
            crate::credentials::read(&path).unwrap().as_deref(),
            Some("{roto")
        );
    }

    /// Importing an unreadable opencode `auth.json` does not leave `null` as the credential (8s).
    #[test]
    fn import_does_not_copy_unreadable_auth() {
        let _turn = orquesta_core::take(&crate::harness::HOME_ENV);
        let home = tempfile::tempdir().unwrap();
        crate::credentials::save(
            &home.path().join(".local/share/opencode/auth.json"),
            "{roto",
        )
        .unwrap();
        let (previous, previous_data) =
            (std::env::var_os("HOME"), std::env::var_os("XDG_DATA_HOME"));
        unsafe {
            std::env::set_var("HOME", home.path());
            std::env::set_var("XDG_DATA_HOME", home.path().join("datos"));
        }
        let r = import(Harness::Opencode);
        unsafe {
            for (k, v) in [("HOME", previous), ("XDG_DATA_HOME", previous_data)] {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
        assert!(
            orquesta_core::Discardable::discard(r.as_ref(), orquesta_core::Discard::NotTheShape)
                .is_none(),
            "{r:?}"
        );
        assert!(
            !home
                .path()
                .join("datos/orquesta/credentials/opencode/auth.json")
                .exists()
        );
    }
}
