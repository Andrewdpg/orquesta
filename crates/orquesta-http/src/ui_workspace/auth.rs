use crate::error::Error;
use crate::server::Server;

use super::Request;

pub(super) fn write_permission(server: &Server, p: &Request) -> Option<Error> {
    if server.read_only {
        return Some(crate::error::auth::Error::ReadOnly.into());
    }
    if !server.require_token && !origin_allowed(server, p) {
        return Some(crate::error::auth::Error::OriginNotAllowed.into());
    }
    if !valid_token(server, p) {
        return Some(crate::error::auth::Error::MissingToken.into());
    }
    None
}

/// Checks whether the request's Host matches the server's address on loopback.
///
/// On loopback the `Host` header must be `127.0.0.1` or `localhost` with the exact port, to mitigate
/// DNS rebinding attacks from the browser. In remote mode this check is replaced by mandatory
/// authentication with a Bearer token: the remote server usually runs behind a reverse proxy (such as
/// Caddy) or with various domains and ports, and the secret token offers a cryptographic guarantee of
/// identity and authorization that the browser cannot bypass.
pub(super) fn host_allowed(server: &Server, p: &Request) -> bool {
    if p.via_socket {
        return true;
    }
    let Some(host) = p.header("host") else {
        return false;
    };
    host == format!("127.0.0.1:{}", server.port)
        || host == format!("localhost:{}", server.port)
        || host == format!("[::1]:{}", server.port)
}

/// On loopback, the origin must follow the same criterion as `host_allowed` (exact port).
/// If there is no Origin header (e.g. curl requests or CLI with Bearer), it is allowed; if there is
/// one, it must match the server's port.
pub(super) fn origin_allowed(server: &Server, p: &Request) -> bool {
    if p.via_socket {
        return true;
    }
    let Some(origin) = p.header("origin") else {
        return p.header("authorization").is_some();
    };
    origin == format!("http://127.0.0.1:{}", server.port)
        || origin == format!("http://localhost:{}", server.port)
        || origin == format!("http://[::1]:{}", server.port)
}

/// Extracts the authentication token from the request. It accepts:
/// 1. `Authorization: Bearer <token>`
/// 2. `X-Orquesta-Action: <token>` (the mechanism embedded in the local web UI)
pub(super) fn extract_token(p: &Request) -> Option<&str> {
    if let Some(auth) = p.header("authorization") {
        if let Some(rest) = auth.strip_prefix("Bearer ") {
            return Some(rest.trim());
        }
        if let Some(rest) = auth.strip_prefix("bearer ") {
            return Some(rest.trim());
        }
    }
    if let Some(action) = p.header("x-orquesta-action") {
        return Some(action.trim());
    }
    None
}

/// If the request carries a credential: a valid token or, on loopback, the session cookie.
pub(super) fn authenticated(server: &Server, p: &Request) -> bool {
    valid_token(server, p)
        || (!server.require_token && server.sessions.is_valid(p.header("cookie")))
}

/// The installation's token always counts; the session one only on loopback (it is the one the page carries).
pub(super) fn valid_token(server: &Server, p: &Request) -> bool {
    if p.via_socket {
        return true;
    }
    let Some(value) = extract_token(p) else {
        return false;
    };
    equal_in_constant_time(value.as_bytes(), server.token.as_bytes())
        || (!server.require_token
            && equal_in_constant_time(value.as_bytes(), server.session_token_value.as_bytes()))
}

fn equal_in_constant_time(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut different = 0u8;
    for (x, y) in a.iter().zip(b) {
        different |= x ^ y;
    }
    different == 0
}

/// The token the page embeds on loopback: the session one, never the installation's.
pub(super) fn page_token(server: &Server) -> &str {
    &server.session_token_value
}

/// A new token for this process, with the HTTP error.
pub(super) fn session_token() -> Result<String, Error> {
    orquesta_env::token::generate_token()
        .map_err(|e| Error::Auth(crate::error::auth::Error::Token(e)))
}

/// The installation's persistent token. The I/O lives in `orquesta-env`; here only its error is
/// translated to the HTTP one, with the same text and the same status.
pub fn installation_token() -> Result<String, Error> {
    orquesta_env::token::installation_token()
        .map_err(|e| Error::Auth(crate::error::auth::Error::Token(e)))
}
