use super::{Answer, Request, auth, router};
use crate::error::R;
use crate::server::Server;
use orquesta_core::{Discard, Discardable};
use orquesta_engine::workspace as motor_workspace;
use orquesta_env::catalog;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const MAX_REQUEST: usize = 256 * 1024;
/// The owner's socket carries the person's CLI, with jobs and plans that can be long: the TCP cap is
/// for a remote client that floods the server, not for the CLI.
const MAX_SOCKET_REQUEST: usize = 64 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;
/// What the person sees when the server starts: where it is and what it allows.
fn banner(url: &str, read_only: bool, language: orquesta_core::Locale) {
    println!("orquesta ui · {url}");
    println!(
        "{} · {}",
        if read_only {
            language.pick("read-only", "solo lectura")
        } else {
            language.pick("read + actions", "lectura + acciones")
        },
        language.pick("Ctrl+C to stop", "Ctrl+C para cortar"),
    );
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn serve(
    workspace: Option<&Path>,
    listen_addr: &str,
    input: super::Entry,
    read_only: bool,
    require_token_forced: bool,
    language: orquesta_core::Locale,
) -> R<()> {
    if let Some(w) = workspace {
        motor_workspace::read(w).map_err(|e| crate::error::views::Error::EngineView {
            source: Box::new(e.into()),
        })?;
    }
    // The installation has a single server: if it is already running, the workspace opens in it.
    if let Some(owner) = orquesta_owner::owner::instance()
        && let Some(w) = workspace
        && std::os::unix::net::UnixStream::connect(&owner.socket)
            .discard(Discard::SafeSide)
            .is_some()
    {
        return open_in_running(&owner, w, input == super::Entry::Open, language);
    }
    let token = auth::installation_token()?;
    let session_token_value = auth::session_token()?;
    let listener = TcpListener::bind(listen_addr).map_err(|source| {
        let port = listen_addr
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse().discard(Discard::NotTheShape))
            .unwrap_or(0);
        crate::error::server::Error::Listen { port, source }
    })?;
    let addr = listener
        .local_addr()
        .map_err(|source| crate::error::server::Error::Listen { port: 0, source })?;
    let port = addr.port();
    let es_loopback = addr.ip().is_loopback();
    let require_token = !es_loopback
        || require_token_forced
        || std::env::var("ORQUESTA_REQUIRE_TOKEN")
            .discard(Discard::Accessory)
            .is_some();

    if require_token && token.trim().is_empty() {
        return Err(crate::error::server::Error::TokenRequired.into());
    }

    let url = if es_loopback {
        format!("http://127.0.0.1:{port}/")
    } else {
        format!("http://{addr}/")
    };
    // One server per installation: two in-memory operation registries would not see each other. It is
    // taken before serving, and lives as long as `serve` does (review 11, F3).
    let owner = orquesta_owner::owner::Owner::take(&url)?;
    let socket = open_socket(owner.socket())?;
    let opened = workspace.map(catalog::open).transpose()?;
    prepare_catalog(&owner.proof());
    banner(&url, read_only, language);
    let server = Arc::new(Server::with_mode(
        port,
        read_only,
        token,
        session_token_value,
        require_token,
        Vec::new(),
        owner.proof(),
    ));
    if es_loopback && !require_token && input != super::Entry::Nothing {
        // The one-use link: whoever opens it receives the session cookie. It is printed for the person
        // who started the UI (it is their terminal) and opened in their browser.
        let link = server
            .sessions
            .new_link()
            .map_err(|e| crate::error::Error::Auth(crate::error::auth::Error::Token(e)))?;
        let login = match &opened {
            Some(a) => super::entry_link(&server, &link, &a.id),
            None => super::bare_entry_link(&url, &link),
        };
        println!(
            "open: {login} ({})",
            language.pick("one-use link", "enlace de un solo uso")
        );
        if input == super::Entry::Open {
            orquesta_env::browser::open(&login);
        }
    }
    listen_socket(Arc::clone(&server), socket);
    listen(server, listener)
}

/// The owner inside the CLI process (`--local`, `tareas/r11-12b-plan.md` 12b-6): the same code as the
/// server, without TCP. It takes `server.lock` and serves the socket while it lives, so another client
/// that arrives in the meantime uses it instead of overwriting it.
pub struct Local {
    server: Arc<Server>,
    socket: std::path::PathBuf,
    recovered: Vec<String>,
    _owner: orquesta_owner::owner::Owner,
}

impl Local {
    pub fn open() -> R<Self> {
        let owner = orquesta_owner::owner::Owner::take(orquesta_owner::owner::LOCAL_URL)?;
        let socket = owner.socket().to_path_buf();
        let listener = open_socket(&socket)?;
        // The owner's jobs at startup, without printing: the output is the command's.
        if let Some(list_open) = catalog::list_open().discard(Discard::SafeSide) {
            for a in list_open {
                orquesta_owner::owner::open_workspace(&a.root);
            }
        }
        let recovered = orquesta_owner::owner::recover_on_start(&owner.proof());
        let server = Arc::new(Server::with_mode(
            0,
            false,
            String::new(),
            String::new(),
            false,
            Vec::new(),
            owner.proof(),
        ));
        listen_socket(Arc::clone(&server), listener);
        Ok(Self {
            server,
            socket,
            recovered,
            _owner: owner,
        })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The jobs it recovered at startup: their process had died with the run half done.
    pub fn recovered(&self) -> &[String] {
        &self.recovered
    }

    /// Releases the installation once no operation is running, including those of another client that
    /// arrived in the meantime.
    pub fn close(self) {
        while self.server.ops.any_in_progress() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// At startup, each workspace in the catalog registers its projects again (a project added to the
/// manifest while the server was off becomes addressable), and the jobs without an owner are recovered.
fn prepare_catalog(owner: &orquesta_core::Owner) {
    match catalog::list_open() {
        Ok(list_open) => {
            for a in list_open {
                println!("workspace {}", a.root.display());
                for notice in orquesta_owner::owner::open_workspace(&a.root) {
                    println!("notice: {notice}");
                }
            }
        }
        Err(e) => println!("notice: cannot read the open workspaces: {e}"),
    }
    let recovered = orquesta_owner::owner::recover_on_start(owner);
    if !recovered.is_empty() {
        println!(
            "recovered at startup (its process had died): {}",
            recovered.join(", ")
        );
    }
}

/// Asks the server that is already running to open the workspace, and enters with the link it returns.
fn open_in_running(
    owner: &orquesta_owner::owner::Instance,
    workspace: &Path,
    open: bool,
    language: orquesta_core::Locale,
) -> R<()> {
    let path = workspace.canonicalize().map_err(|source| {
        crate::error::server::Error::PathNotResolved {
            path: workspace.to_path_buf(),
            source,
        }
    })?;
    let body = serde_json::json!({ "path": path }).to_string();
    let (state, answer) = crate::client::send_request(
        &owner.socket,
        "POST",
        "/api/workspaces",
        &body,
        orquesta_core::Locale::En,
    )
    .map_err(|source| crate::error::server::Error::OwnerNotResponding {
        url: owner.url.clone(),
        source,
    })?;
    let v: serde_json::Value = serde_json::from_str(&answer)
        .discard(Discard::View)
        .unwrap_or_default();
    if state != 200 {
        return Err(crate::error::server::Error::OwnerRejects {
            url: owner.url.clone(),
            message: v["error"].as_str().unwrap_or(&answer).to_string(),
        }
        .into());
    }
    println!(
        "orquesta ui is already running at {} (pid {}); it was opened there {}",
        owner.url,
        owner.pid,
        path.display()
    );
    for notice in v["notices"].as_array().into_iter().flatten() {
        println!("notice: {}", notice.as_str().unwrap_or_default());
    }
    if let Some(login) = v["login"].as_str() {
        println!(
            "open: {login} ({})",
            language.pick("one-use link", "enlace de un solo uso")
        );
        if open {
            orquesta_env::browser::open(login);
        }
    }
    Ok(())
}

fn open_socket(path: &Path) -> R<UnixListener> {
    UnixListener::bind(path).map_err(|source| {
        crate::error::server::Error::ListenSocket {
            path: path.to_path_buf(),
            source,
        }
        .into()
    })
}

/// A byte stream of one connection: TCP for the browser and remote mode, Unix for the CLI.
pub(super) trait Stream: Read + Write + Send + 'static {
    fn set_read_timeout(&self, d: Duration) -> std::io::Result<()>;
    /// The largest request accepted through this transport.
    fn request_cap(&self) -> usize;
}

impl Stream for TcpStream {
    fn set_read_timeout(&self, d: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(d))
    }
    fn request_cap(&self) -> usize {
        MAX_REQUEST
    }
}

impl Stream for UnixStream {
    fn set_read_timeout(&self, d: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(d))
    }
    fn request_cap(&self) -> usize {
        MAX_SOCKET_REQUEST
    }
}

/// Serves the owner's Unix socket on its own thread, with the same router as the TCP one.
#[expect(
    clippy::disallowed_methods,
    reason = "the thread that accepts connections is the server itself, not background logic"
)]
pub(super) fn listen_socket(server: Arc<Server>, listener: UnixListener) {
    std::thread::spawn(move || serve_streams(server, listener.incoming(), true));
}

/// Serves the connections of an already built server. It is separated from [`serve`] so that two
/// servers can run in the same process (and in the same test) on different ports.
pub(super) fn listen(server: Arc<Server>, listener: TcpListener) -> R<()> {
    serve_streams(server, listener.incoming(), false)
}

/// The 503 of a full server: one message with the text in every language.
fn too_many_connections() -> Answer {
    let e = crate::error::Error::from(crate::error::server::Error::TooManyConnections);
    let message = orquesta_core::Locale::ALL
        .iter()
        .map(|l| e.message(*l))
        .collect::<Vec<_>>()
        .join(" / ");
    let view = orquesta_presentation::view::Error::with_kind(message, e.code(), e.kind().name());
    Answer::json_status(e.kind().http_status(), view)
}

#[expect(
    clippy::disallowed_methods,
    reason = "a thread per connection is the server itself, not background logic"
)]
fn serve_streams<S: Stream>(
    server: Arc<Server>,
    incoming: impl Iterator<Item = std::io::Result<S>>,
    via_socket: bool,
) -> R<()> {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in incoming {
        match stream {
            Ok(mut s) => {
                let Some(guard) = try_connect(&active) else {
                    // Why: it answers before reading the request (reading it in this thread would
                    // reopen the slow-client hole the connection cap closes), so the language of the
                    // person is unknown: the message goes out in every language, not only English.
                    // The write error is ignored: the connection is rejected; if the client already
                    // left, there is no one to tell.
                    write(&mut s, too_many_connections()).ignore(Discard::Cleanup);
                    continue;
                };
                let server = Arc::clone(&server);
                std::thread::spawn(move || {
                    let _guard = guard;
                    match serve_connection(&server, s, via_socket) {
                        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {}
                        Err(e) => eprintln!("ui: {e}"),
                        Ok(()) => {}
                    }
                });
            }
            Err(e) => eprintln!("ui: cannot accept the connection: {e}"),
        }
    }
    Ok(())
}

struct ConnectionGuard(Arc<AtomicUsize>);

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Reserves a slot before serving a connection. If there are already `MAX_CONNECTIONS`, it returns
/// `None` and leaves the counter as it was; the caller responds 503 and closes.
fn try_connect(active: &Arc<AtomicUsize>) -> Option<ConnectionGuard> {
    if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
        active.fetch_sub(1, Ordering::SeqCst);
        None
    } else {
        Some(ConnectionGuard(Arc::clone(active)))
    }
}

fn serve_connection<S: Stream>(
    server: &Arc<Server>,
    mut stream: S,
    via_socket: bool,
) -> std::io::Result<()> {
    let mut request = read_request(&mut stream)?;
    request.via_socket = via_socket;
    write(&mut stream, router::handle(server, &request))
}

pub(super) fn read_request<S: Stream>(stream: &mut S) -> std::io::Result<Request> {
    read_request_with_timeout(stream, REQUEST_TIMEOUT)
}

pub(super) fn read_request_with_timeout<S: Stream>(
    stream: &mut S,
    timeout: Duration,
) -> std::io::Result<Request> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let start = std::time::Instant::now();
    loop {
        let elapsed = start.elapsed();
        if elapsed >= timeout {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "total time limit to read the request exceeded",
            ));
        }
        let remaining = timeout - elapsed;
        stream.set_read_timeout(remaining)?;

        let n = match stream.read(&mut tmp) {
            Ok(n) => n,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "total time limit to read the request exceeded",
                ));
            }
            Err(e) => return Err(e),
        };
        if n == 0 {
            if buf.is_empty() {
                // Connected and closed without asking for anything: a client checking whether the server is alive.
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "connection without a request",
                ));
            }
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > stream.request_cap() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "request too large",
            ));
        }
        if let Some(pos) = find(&buf, b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&buf[..pos]);
            let length = content_length(&headers).unwrap_or(0);
            if length > stream.request_cap() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "body too large",
                ));
            }
            if buf.len() >= pos + 4 + length {
                break;
            }
        }
    }
    let pos = find(&buf, b"\r\n\r\n").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "request without complete headers",
        )
    })?;
    Ok(build_request(&buf, pos))
}

/// The request, already read in full: the request line, the headers and the body.
fn build_request(buf: &[u8], pos: usize) -> Request {
    let text = String::from_utf8_lossy(&buf[..pos]);
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let target = parts.next().unwrap_or("/").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| {
            l.split_once(':')
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        })
        .collect();
    let length = content_length(&text).unwrap_or(0);
    let body = buf
        .get(pos + 4..(pos + 4 + length).min(buf.len()))
        .unwrap_or(&[])
        .to_vec();
    Request {
        method,
        target,
        headers,
        body,
        via_socket: false,
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn content_length(headers: &str) -> Option<usize> {
    headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("content-length") {
            v.trim().parse().discard(Discard::NotTheShape)
        } else {
            None
        }
    })
}

fn write(stream: &mut impl Write, r: Answer) -> std::io::Result<()> {
    let reason = match r.state {
        200 => "OK",
        303 => "See Other",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let extra: String = r
        .headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect();
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{extra}Connection: close\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        r.state,
        reason,
        r.kind,
        r.body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&r.body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_cap_rejects_excess_and_releases_on_close() {
        let active = Arc::new(AtomicUsize::new(0));
        let mut guards = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            guards.push(try_connect(&active).expect("must admit up to the cap"));
        }
        assert_eq!(active.load(Ordering::SeqCst), MAX_CONNECTIONS);
        assert!(
            try_connect(&active).is_none(),
            "connection {} must be rejected",
            MAX_CONNECTIONS + 1
        );
        assert_eq!(
            active.load(Ordering::SeqCst),
            MAX_CONNECTIONS,
            "the rejection must not leave the counter incremented"
        );
        drop(guards.pop());
        assert!(
            try_connect(&active).is_some(),
            "freeing a slot admits another connection"
        );
    }

    #[test]
    fn response_503_is_written_and_connection_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            write(&mut s, Answer::text(503, "too many connections")).unwrap();
        });
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut buf = String::new();
        client.read_to_string(&mut buf).unwrap();
        thread.join().unwrap();
        assert!(buf.starts_with("HTTP/1.1 503 Service Unavailable"), "{buf}");
        assert!(buf.contains("too many connections"), "{buf}");
    }

    #[test]
    fn total_timeout_aborts_slow_client_even_if_each_read_is_short() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let res = read_request_with_timeout(&mut s, Duration::from_millis(150));
            assert!(res.is_err(), "must fail on total timeout");
            let err = res.unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        });

        let mut client = TcpStream::connect(addr).unwrap();
        // The client sends 1 byte, sleeps 100ms, sends another byte...
        // Each individual read lasts only 100ms (less than a 5s timeout per read),
        // but the sum exceeds the total timeout of 150ms.
        client.write_all(b"G").ignore(Discard::Accessory);
        std::thread::sleep(Duration::from_millis(100));
        client.write_all(b"E").ignore(Discard::Accessory);
        std::thread::sleep(Duration::from_millis(100));
        client.write_all(b"T").ignore(Discard::Accessory);

        thread.join().unwrap();
    }
}
