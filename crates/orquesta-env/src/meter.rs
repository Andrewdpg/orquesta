//! The cost meter on the host (review 11, F7a, step 11).
//!
//! What a gate decides cannot come from a channel the agent writes: the run's log is written by the
//! container, and an agent can leave a fake `result` with cost 0 and cut the harness before the real one.
//! The meter is a proxy out to the provider that runs on the host: the harness talks to it
//! (`ANTHROPIC_BASE_URL` or OpenRouter's `baseURL`) and it forwards with `curl`, counts the tokens or the
//! cost the provider returns and, if the cap is reached, cuts the response right away and rejects the
//! following requests.
//!
//! The container's network stays open (a project decision, 2026-11-15): an agent that talks to the
//! provider on its own does not go through here. What is closed is the fake `result`: the cost that
//! counts is the greater of the measured one and the one in the log.
//!
//! The proxy listens on a Unix socket inside a private temporary directory, not on the network: no
//! host firewall can block it and nothing else on the machine can reach it. That directory is mounted
//! read-only in the container, where `socat` (see `container::meter_bridge`) exposes the socket as
//! `127.0.0.1:PORT` for the harness. The path still carries a secret per run, so only the run's own
//! harness is answered. The headers (with the credential) reach `curl` through its standard input,
//! never in its arguments.

use crate::{Error, R};
use orquesta_core::{Discard, Discardable};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The port where the harness finds the meter inside the container (the bridge listens on it).
pub const PORT: u16 = 18080;
const SOCKET: &str = "meter.sock";
const MAX_HEADER: usize = 64 * 1024;
/// Requests served at once, and how long a silent client may hold one while it sends its request.
const MAX_CONNECTIONS: usize = 64;
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_BODY: usize = 32 * 1024 * 1024;

/// The provider behind the meter: how what it returns is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// The Messages API: tokens per message, priced per model.
    Anthropic,
    /// OpenRouter: returns the cost of each request (`usage.cost`) if asked for it.
    OpenRouter,
}

impl Provider {
    fn default_for(self) -> &'static str {
        match self {
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::OpenRouter => "https://openrouter.ai/api",
        }
    }

    /// Where it forwards to: the provider's, or the one in `ORQUESTA_METER_<PROVIDER>` (tests).
    fn upstream(self) -> String {
        let var = match self {
            Provider::Anthropic => "ORQUESTA_METER_ANTHROPIC",
            Provider::OpenRouter => "ORQUESTA_METER_OPENROUTER",
        };
        std::env::var(var)
            .discard(Discard::Accessory)
            .unwrap_or_else(|| self.default_for().to_string())
    }
}

/// What was measured in a run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Account {
    pub usd: f64,
    pub requests: u32,
    /// The cap was reached and it was cut.
    pub truncated: bool,
    /// Models with no known price: their cost was not counted (the log's stays).
    pub unpriced: Vec<String>,
}

struct Common {
    provider: Provider,
    upstream: String,
    secret: String,
    cap_usd: Option<f64>,
    account: Mutex<Account>,
}

/// A live meter: while it exists, it serves on its socket.
pub struct Meter {
    dir: PathBuf,
    common: Arc<Common>,
    alive: Arc<AtomicBool>,
}

/// What the container needs to reach a meter: the directory that holds its socket (mounted
/// read-only, at the same path) and the URL the harness uses once the bridge is running.
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub dir: PathBuf,
    pub url: String,
}

impl Endpoint {
    pub fn socket(&self) -> PathBuf {
        self.dir.join(SOCKET)
    }
}

impl Meter {
    /// Starts a meter for `provider` that cuts when it passes `cap_usd`.
    pub fn start(provider: Provider, cap_usd: Option<f64>) -> R<Self> {
        Self::start_towards(provider, provider.upstream(), cap_usd)
    }

    fn start_towards(provider: Provider, upstream: String, cap_usd: Option<f64>) -> R<Self> {
        // Unique in the process: two meters (two runs in parallel) do not share a directory.
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "orquesta-meter-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|source| Error::MeterNotListening { source })?;
        let listener = UnixListener::bind(dir.join(SOCKET))
            .map_err(|source| Error::MeterNotListening { source })?;
        let secret: String = orquesta_core::file::random_bytes(16)?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let common = Arc::new(Common {
            provider,
            upstream,
            secret,
            cap_usd,
            account: Mutex::new(Account::default()),
        });
        let alive = Arc::new(AtomicBool::new(true));
        let (c, v) = (Arc::clone(&common), Arc::clone(&alive));
        let open = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                if !v.load(Ordering::SeqCst) {
                    break;
                }
                let Some(s) = connection.discard(Discard::Accessory) else {
                    continue;
                };
                // Why: the socket dir is 0700, so only the agent's own processes get here; the cap and
                // the read timeout keep a stuck or looping one from piling up threads and memory.
                if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    open.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                s.set_read_timeout(Some(READ_TIMEOUT))
                    .ignore(Discard::Accessory); // ignored: without it the read just waits as before
                let (c, open) = (Arc::clone(&c), Arc::clone(&open));
                std::thread::spawn(move || {
                    handle(&c, s);
                    open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        Ok(Self { dir, common, alive })
    }

    /// How the container reaches this meter.
    pub fn endpoint(&self) -> Endpoint {
        Endpoint {
            dir: self.dir.clone(),
            url: format!("http://127.0.0.1:{PORT}/{}", self.common.secret),
        }
    }

    /// What has been measured so far.
    pub fn account(&self) -> Account {
        take_account(&self.common).clone()
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        // Wakes up the `accept` so it sees it is done.
        UnixStream::connect(self.dir.join(SOCKET)).ignore(Discard::Cleanup); // ignored: if it does not connect, the thread stays blocked until the process ends
        std::fs::remove_dir_all(&self.dir).ignore(Discard::Cleanup); // ignored: it is a temporary directory
    }
}

/// An HTTP/1.1 request from the harness, already read.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_request(s: impl Read) -> Option<Request> {
    let mut r = BufReader::new(s);
    let mut first = String::new();
    r.read_line(&mut first).discard(Discard::NotTheShape)?;
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next()?.to_string(), parts.next()?.to_string());
    let mut headers = Vec::new();
    let mut original = first.len();
    loop {
        let mut l = String::new();
        let n = r.read_line(&mut l).discard(Discard::NotTheShape)?;
        original += n;
        if n == 0 || original > MAX_HEADER {
            return None;
        }
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        let (k, v) = l.split_once(':')?;
        headers.push((k.trim().to_string(), v.trim().to_string()));
    }
    let total_len: usize = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().discard(Discard::NotTheShape))
        .unwrap_or(0);
    if total_len > MAX_BODY {
        return None;
    }
    let mut body = vec![0; total_len];
    r.read_exact(&mut body).discard(Discard::NotTheShape)?;
    Some(Request {
        method,
        path,
        headers,
        body,
    })
}

fn respond(mut s: impl Write, state: &str, body: &str) {
    let r = format!(
        "HTTP/1.1 {state}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(r.as_bytes()).ignore(Discard::Accessory); // ignored: if the harness already cut, there is no one to tell
}

/// The account, even if a thread panicked while holding it: what was added still counts.
fn take_account(c: &Common) -> std::sync::MutexGuard<'_, Account> {
    match c.account.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn cap_reached(c: &Common) -> bool {
    take_account(c).truncated
}

fn handle(c: &Common, s: UnixStream) {
    let Some(mut p) = read_request(&s) else {
        respond(&s, "400 Bad Request", "{}");
        return;
    };
    let prefix = format!("/{}", c.secret);
    // Why: `rest` is appended to the upstream URL; unless it is empty or starts with `/`, a path like
    // `/<secret>@host:port/x` would turn the upstream into userinfo and send the request to `host`.
    let Some(rest) = p
        .path
        .strip_prefix(&prefix)
        .filter(|r| (r.is_empty() || r.starts_with('/')) && !r.contains(['@', '\\']))
        .map(str::to_string)
    else {
        respond(&s, "404 Not Found", "{}");
        return;
    };
    if cap_reached(c) {
        respond(
            &s,
            "402 Payment Required",
            r#"{"type":"error","error":{"type":"billing_error","message":"orquesta: the job cost cap was reached"}}"#,
        );
        return;
    }
    let mut body: Option<Value> = serde_json::from_slice(&p.body).discard(Discard::NotTheShape);
    // OpenRouter only returns the cost if asked for it.
    if c.provider == Provider::OpenRouter
        && let Some(Value::Object(m)) = body.as_mut()
    {
        m.insert("usage".into(), serde_json::json!({"include": true}));
        if let Some(b) = serde_json::to_vec(&body).discard(Discard::Accessory) {
            p.body = b;
        }
    }
    let model = body
        .as_ref()
        .and_then(|v| v["model"].as_str())
        .unwrap_or_default()
        .to_string();
    if let Err(e) = forward(c, &s, &p, &rest, &model) {
        respond(
            &s,
            "502 Bad Gateway",
            &format!("{{\"error\":{}}}", Value::from(e.to_string())),
        );
    }
    s.shutdown(Shutdown::Both).ignore(Discard::Cleanup); // ignored: the connection ends anyway
}

/// Escapes a value for the `curl` configuration (`-K`): in quotes, with `\` and `"` escaped.
fn quote(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The `curl` configuration to forward `p`: the URL, the method, the body (in a 0600 temporary file) and
/// the headers, which carry the credential and so never go in the arguments.
fn configure(c: &Common, p: &Request, rest: &str) -> R<(String, std::path::PathBuf)> {
    // Unique in the process: two meters (two runs in parallel) do not share a temporary file.
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let temp_body =
        std::env::temp_dir().join(format!("orquesta-meter-{}-{n}.json", std::process::id()));
    orquesta_core::file::write_private(&temp_body, &String::from_utf8_lossy(&p.body))?;
    let mut config = format!(
        "url = {}\nrequest = {}\nsilent\nshow-error\nno-buffer\nhttp1.1\ndump-header = \"-\"\ndata-binary = {}\n",
        quote(&format!("{}{rest}", c.upstream)),
        quote(&p.method),
        quote(&format!("@{}", temp_body.display())),
    );
    for (k, v) in &p.headers {
        // No compression, to read the stream; `curl` sets the length and the connection.
        if [
            "host",
            "content-length",
            "connection",
            "accept-encoding",
            "transfer-encoding",
        ]
        .iter()
        .any(|x| k.eq_ignore_ascii_case(x))
        {
            continue;
        }
        config.push_str(&format!("header = {}\n", quote(&format!("{k}: {v}"))));
    }
    Ok((config, temp_body))
}

/// Launches `curl` with the configuration on its standard input.
fn launch(config: &str) -> R<(std::process::Child, std::process::ChildStdout)> {
    let program = std::env::var("ORQUESTA_CURL")
        .discard(Discard::Accessory)
        .unwrap_or_else(|| "curl".into());
    let mut child = Command::new(&program)
        .args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::MeterWithoutCurl { source })?;
    if let Some(mut e) = child.stdin.take() {
        e.write_all(config.as_bytes())
            .map_err(|source| Error::MeterWithoutCurl { source })?;
    }
    let output = child.stdout.take().ok_or_else(|| Error::MeterWithoutCurl {
        source: std::io::Error::other("no output"),
    })?;
    Ok((child, output))
}

/// The status and headers of the response (a `100 Continue` may come first).
fn read_head(r: &mut BufReader<std::process::ChildStdout>) -> R<(String, Vec<String>)> {
    let mut state = String::new();
    let mut headers = Vec::new();
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)
            .map_err(|source| Error::MeterWithoutCurl { source })?
            == 0
        {
            break;
        }
        let l = l.trim_end().to_string();
        if l.is_empty() {
            if state.contains(" 100") {
                state.clear();
                headers.clear();
                continue;
            }
            break;
        }
        if state.is_empty() {
            state = l;
        } else {
            headers.push(l);
        }
    }
    Ok((state, headers))
}

fn forward(c: &Common, mut s: &UnixStream, p: &Request, rest: &str, model: &str) -> R<()> {
    let (config, temp_body) = configure(c, p, rest)?;
    let (mut child, output) = launch(&config)?;
    let mut r = BufReader::new(output);
    let (state, headers) = read_head(&mut r)?;
    if state.is_empty() {
        // `curl` did not reach the provider: report what it said, not an empty response.
        let mut detail = String::new();
        if let Some(mut e) = child.stderr.take() {
            e.read_to_string(&mut detail).ignore(Discard::Accessory); // ignored: if it is not read, the generic message goes
        }
        child.wait().ignore(Discard::Cleanup); // ignored: it already finished
        orquesta_core::file::delete_if_exists(&temp_body).ignore(Discard::Cleanup); // ignored: it is a 0600 temporary file
        return Err(Error::MeterWithoutCurl {
            source: std::io::Error::other(format!("curl did not respond: {}", detail.trim())),
        });
    }
    let code = state
        .split_whitespace()
        .skip(1)
        .collect::<Vec<_>>()
        .join(" ");
    let mut head = format!("HTTP/1.1 {code}\r\n");
    let mut es_stream = false;
    for h in &headers {
        let name = h
            .split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if ["transfer-encoding", "content-length", "connection"].contains(&name.as_str()) {
            continue;
        }
        es_stream |= name == "content-type" && h.contains("event-stream");
        head.push_str(h);
        head.push_str("\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    s.write_all(head.as_bytes()).ignore(Discard::Accessory); // ignored: if the harness cut, it keeps measuring until curl finishes
    let mut count = Counter::new(c, model);
    let mut whole = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = r
            .read_until(b'\n', &mut line)
            .map_err(|source| Error::MeterWithoutCurl { source })?;
        if read == 0 {
            break;
        }
        s.write_all(&line).ignore(Discard::Accessory); // ignored: same
        if es_stream {
            if let Some(data) = line.strip_prefix(b"data: ")
                && let Some(v) = serde_json::from_slice::<Value>(data).discard(Discard::NotTheShape)
            {
                count.event(&v);
            }
        } else {
            whole.extend_from_slice(&line);
        }
        if count.over_cap() {
            child.kill().ignore(Discard::Cleanup); // ignored: it is cut anyway when the connection closes
            break;
        }
    }
    if !es_stream
        && let Some(v) = serde_json::from_slice::<Value>(&whole).discard(Discard::NotTheShape)
    {
        count.answer(&v);
    }
    child.wait().ignore(Discard::Cleanup); // ignored: what matters has already been read
    orquesta_core::file::delete_if_exists(&temp_body).ignore(Discard::Cleanup); // ignored: it is a 0600 temporary file
    count.close();
    Ok(())
}

/// Counts a request as it passes: adds to the common account as the usage arrives.
struct Counter<'c> {
    c: &'c Common,
    model: String,
    /// What this request has already added (Anthropic's usage arrives cumulative in `message_delta`).
    summed: f64,
    input_usd: f64,
}

impl<'c> Counter<'c> {
    fn new(c: &'c Common, model: &str) -> Self {
        Self {
            c,
            model: model.to_string(),
            summed: 0.0,
            input_usd: 0.0,
        }
    }

    /// This request's cost becomes `total`: adds the difference.
    fn forward_to(&mut self, total: f64) {
        let delta = total - self.summed;
        if delta <= 0.0 {
            return;
        }
        self.summed = total;
        let mut account = take_account(self.c);
        account.usd += delta;
        if self.c.cap_usd.is_some_and(|t| account.usd >= t) {
            account.truncated = true;
        }
    }

    fn unpriced(&self) {
        let mut account = take_account(self.c);
        if !account.unpriced.contains(&self.model) {
            account.unpriced.push(self.model.clone());
        }
    }

    fn event(&mut self, v: &Value) {
        match self.c.provider {
            Provider::Anthropic => match v["type"].as_str() {
                Some("message_start") => {
                    let m = &v["message"];
                    if let Some(id) = m["model"].as_str() {
                        self.model = id.to_string();
                    }
                    let Some(p) = price(&self.model) else {
                        self.unpriced();
                        return;
                    };
                    self.input_usd = p.input(&m["usage"]);
                    let output = p.output(&m["usage"]);
                    self.forward_to(self.input_usd + output);
                }
                Some("message_delta") => {
                    if let Some(p) = price(&self.model) {
                        let output = p.output(&v["usage"]);
                        self.forward_to(self.input_usd + output);
                    }
                }
                _ => {}
            },
            Provider::OpenRouter => {
                if let Some(cost) = v["usage"]["cost"].as_f64() {
                    self.forward_to(cost);
                }
            }
        }
    }

    /// A whole response (no stream).
    fn answer(&mut self, v: &Value) {
        match self.c.provider {
            Provider::Anthropic => {
                if let Some(id) = v["model"].as_str() {
                    self.model = id.to_string();
                }
                match price(&self.model) {
                    Some(p) => self.forward_to(p.input(&v["usage"]) + p.output(&v["usage"])),
                    None if v["usage"].is_object() => self.unpriced(),
                    None => {}
                }
            }
            Provider::OpenRouter => self.event(v),
        }
    }

    fn over_cap(&self) -> bool {
        cap_reached(self.c)
    }

    fn close(&self) {
        take_account(self.c).requests += 1;
    }
}

/// Price in USD per million tokens: input, output, and how much of the input costs to read from cache.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Price {
    input: f64,
    output: f64,
    cache_read: f64,
}

impl Price {
    fn tokens(u: &Value, field: &str) -> f64 {
        u[field].as_f64().unwrap_or(0.0)
    }

    /// The input without cache, the input written to cache (1.25x for 5 minutes, 2x for an hour) and the read one.
    fn input(&self, u: &Value) -> f64 {
        let hour = Self::tokens(&u["cache_creation"], "ephemeral_1h_input_tokens");
        let written = Self::tokens(u, "cache_creation_input_tokens");
        let five = (written - hour).max(0.0);
        (Self::tokens(u, "input_tokens") * self.input
            + five * self.input * 1.25
            + hour * self.input * 2.0
            + Self::tokens(u, "cache_read_input_tokens") * self.input * self.cache_read)
            / 1_000_000.0
    }

    fn output(&self, u: &Value) -> f64 {
        Self::tokens(u, "output_tokens") * self.output / 1_000_000.0
    }
}

/// The price of an Anthropic API model (list prices, 2026-11). `None` if it is not known:
/// that cost is not counted and the log's stays.
// ponytail: fixed table; if prices change it has to be touched (or read the models API).
fn price(model: &str) -> Option<Price> {
    const TABLE: [(&str, f64, f64, f64); 15] = [
        ("claude-fable-5-2", 8.0, 40.0, 0.025),
        ("claude-mythos-5-2", 8.0, 40.0, 0.025),
        ("claude-fable-5-1", 10.0, 50.0, 0.025),
        ("claude-mythos-5-1", 10.0, 50.0, 0.025),
        ("claude-fable-5", 10.0, 50.0, 0.1),
        ("claude-opus-5-5", 4.0, 20.0, 0.05),
        ("claude-opus-5", 5.0, 25.0, 0.1),
        ("claude-opus-4-8", 5.0, 25.0, 0.1),
        ("claude-opus-4-7", 5.0, 25.0, 0.1),
        ("claude-opus-4-6", 5.0, 25.0, 0.1),
        ("claude-sonnet-5-5", 2.0, 10.0, 0.05),
        ("claude-sonnet-5", 2.0, 10.0, 0.1),
        ("claude-sonnet-4-6", 3.0, 15.0, 0.1),
        ("claude-haiku-5-5", 0.10, 0.50, 0.1),
        ("claude-haiku-4-5", 1.0, 5.0, 0.1),
    ];
    // The longest match wins: `claude-opus-5-5` before `claude-opus-5`.
    TABLE
        .iter()
        .filter(|(id, ..)| {
            model == *id
                || model.starts_with(&format!("{id}-"))
                || model.starts_with(&format!("{id}@"))
        })
        .max_by_key(|(id, ..)| id.len())
        .map(|&(_, input, output, cache_read)| Price {
            input,
            output,
            cache_read,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A fake provider: answers each request with `answer` and notes what it received.
    fn provider(answer: &'static str, pause_ms: u64) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let v = Arc::clone(&seen);
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let p = read_request(&s).unwrap();
                v.lock().unwrap().push(format!(
                    "{} {} {}",
                    p.method,
                    p.path,
                    p.headers
                        .iter()
                        .find(|(k, _)| k == "authorization")
                        .map_or("", |(_, v)| v.as_str())
                ));
                let es_stream = answer.contains("event:");
                let kind = if es_stream {
                    "text/event-stream"
                } else {
                    "application/json"
                };
                write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                for part in answer.split("\n\n") {
                    if s.write_all(format!("{part}\n\n").as_bytes()).is_err() {
                        break;
                    }
                    s.flush().unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(pause_ms));
                }
            }
        });
        (url, seen)
    }

    fn send_request(m: &Meter, secret: &str) -> std::io::Result<String> {
        let path = secret;
        let mut s = UnixStream::connect(m.endpoint().socket())?;
        let body = r#"{"model":"claude-opus-5-5","stream":true}"#;
        write!(
            s,
            "POST /{path}/v1/messages HTTP/1.1\r\nHost: x\r\nauthorization: Bearer secreto\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        let mut r = String::new();
        s.read_to_string(&mut r)?;
        Ok(r)
    }

    const STREAM: &str = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":1000000,\"output_tokens\":1}}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":100000}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}";

    fn meter(url: &str, cap: Option<f64>) -> Meter {
        Meter::start_towards(Provider::Anthropic, url.to_string(), cap).unwrap()
    }

    /// Review 11, step 11: the host measures the cost with what the provider returns. One million
    /// input tokens and one hundred thousand output tokens of Opus 5.5 are 4 + 2 USD.
    #[test]
    fn measures_stream_cost_and_forwards_it_whole() {
        let (url, seen) = provider(STREAM, 0);
        let m = meter(&url, None);
        let r = send_request(&m, &m.common.secret).unwrap();
        assert!(r.contains("message_stop"), "{r}");
        let c = m.account();
        assert!((c.usd - 6.0).abs() < 1e-9, "{c:?}");
        assert_eq!(c.requests, 1);
        assert_eq!(seen.lock().unwrap()[0], "POST /v1/messages Bearer secreto");
    }

    /// When the cap is passed mid-stream, the response is cut right then and the next request
    /// is rejected without reaching the provider.
    #[test]
    fn cap_cuts_mid_response_and_rejects_what_follows() {
        let (url, seen) = provider(STREAM, 300);
        let m = meter(&url, Some(1.0));
        let r = send_request(&m, &m.common.secret).unwrap();
        assert!(!r.contains("message_stop"), "{r}");
        assert!(m.account().truncated);
        let r = send_request(&m, &m.common.secret).unwrap();
        assert!(r.starts_with("HTTP/1.1 402"), "{r}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn without_secret_is_not_handled() {
        let (url, seen) = provider(STREAM, 0);
        let m = meter(&url, None);
        let r = send_request(&m, "otro").unwrap();
        assert!(r.starts_with("HTTP/1.1 404"), "{r}");
        assert!(seen.lock().unwrap().is_empty());
    }

    /// The secret in the path is a whole segment: neither a longer one nor an `@` may redirect the
    /// host's curl to another host.
    #[test]
    fn path_after_the_secret_cannot_change_the_upstream_host() {
        let (url, seen) = provider(STREAM, 0);
        let m = meter(&url, None);
        for tail in ["@127.0.0.1:1", "x", "\\@127.0.0.1:1"] {
            let r = send_request(&m, &format!("{}{tail}", m.common.secret)).unwrap();
            assert!(r.starts_with("HTTP/1.1 404"), "{tail}: {r}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn price_is_of_most_specific_model() {
        assert_eq!(price("claude-opus-5-5").unwrap().input, 4.0);
        assert_eq!(price("claude-opus-5").unwrap().input, 5.0);
        assert_eq!(price("claude-haiku-4-5-20251001").unwrap().input, 1.0);
        assert!(price("gpt-4").is_none());
        let p = price("claude-sonnet-4-6").unwrap();
        let u = serde_json::json!({"input_tokens": 0, "cache_read_input_tokens": 1_000_000, "cache_creation_input_tokens": 1_000_000, "cache_creation": {"ephemeral_1h_input_tokens": 1_000_000}});
        // Read at 0.1x (0.3) and one-hour write at 2x (6).
        assert!((p.input(&u) - 6.3).abs() < 1e-9);
    }
}
