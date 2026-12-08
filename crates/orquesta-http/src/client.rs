//! The owner's client over its Unix socket: the CLI talks to the live server with the same HTTP as
//! the browser, without a token (the `0700` directory authenticates it, review 11, F4).

use orquesta_core::{Discard, Discardable};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

/// A request to the server listening on `socket`: returns the status and the body. Its errors come
/// back in `language`.
pub fn send_request(
    socket: &Path,
    method: &str,
    path: &str,
    body: &str,
    language: orquesta_core::Locale,
) -> std::io::Result<(u16, String)> {
    let mut s = UnixStream::connect(socket)?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nAccept-Language: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        language.tag(),
        body.len()
    );
    s.write_all(request.as_bytes())?;
    let mut answer = String::new();
    s.read_to_string(&mut answer)?;
    let (headers, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    let state = headers
        .split_whitespace()
        .nth(1)
        .and_then(|e| e.parse().discard(Discard::NotTheShape))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "the server responded without a status",
            )
        })?;
    Ok((state, body.to_string()))
}
