//! The browser session on loopback (review 11, C1.12 and F4).
//!
//! Before, `GET /` was served without a credential and embedded the actions token: any process or
//! user on the machine could take it with `curl 127.0.0.1:<port>/`. Now the credential arrives by
//! another route: the process that starts the UI creates a **one-use link** (a nonce that expires in
//! two minutes) and opens `/login?n=<nonce>`; the server redeems it for a cookie `HttpOnly;
//! SameSite=Strict`. Only with that cookie does the page carry the actions token and `/api/*` respond.
//! Whoever does not see the terminal (or, later, the server's socket) does not get a link.

use orquesta_core::take;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) const COOKIE: &str = "orquesta_sesion";
const LINK_LIFETIME: Duration = Duration::from_secs(120);
/// How long the cookie lasts in the browser: reopening it does not ask for a new link while the server lives.
const COOKIE_LIFETIME_SECS: u64 = 30 * 24 * 3600;

#[derive(Default)]
pub(crate) struct Sessions {
    links: Mutex<HashMap<String, Instant>>,
    open_links: Mutex<Vec<String>>,
}

fn equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

impl Sessions {
    /// A new one-use link.
    pub(crate) fn new_link(&self) -> Result<String, orquesta_env::token::Error> {
        let n = orquesta_env::token::generate_token()?;
        take(&self.links).insert(n.clone(), Instant::now());
        Ok(n)
    }

    /// Redeems a link for a session. A link that does not exist, was already used or expired gives nothing.
    pub(crate) fn redeem(&self, nonce: &str) -> Result<Option<String>, orquesta_env::token::Error> {
        let current = {
            let mut links = take(&self.links);
            links.retain(|_, t| t.elapsed() < LINK_LIFETIME);
            links.remove(nonce).is_some()
        };
        if !current {
            return Ok(None);
        }
        let s = orquesta_env::token::generate_token()?;
        take(&self.open_links).push(s.clone());
        Ok(Some(s))
    }

    /// Whether the `Cookie` header carries a session opened by this server.
    pub(crate) fn is_valid(&self, cookie: Option<&str>) -> bool {
        let Some(value) = cookie.and_then(|c| {
            c.split(';')
                .filter_map(|pair| pair.trim().split_once('='))
                .find(|(k, _)| *k == COOKIE)
                .map(|(_, v)| v.trim())
        }) else {
            return false;
        };
        take(&self.open_links)
            .iter()
            .any(|s| equal(s.as_bytes(), value.as_bytes()))
    }

    /// The `Set-Cookie` header of a session.
    pub(crate) fn cookie(session: &str, secure: bool) -> String {
        format!(
            "{COOKIE}={session}; HttpOnly; SameSite=Strict; Path=/; Max-Age={COOKIE_LIFETIME_SECS}{}",
            if secure { "; Secure" } else { "" }
        )
    }

    #[cfg(test)]
    pub(crate) fn open(&self, session: &str) {
        take(&self.open_links).push(session.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_is_redeemed_only_once_and_gives_valid_cookie() {
        let s = Sessions::default();
        let n = s.new_link().unwrap();
        let session = s.redeem(&n).unwrap().expect("primer canje");
        assert!(s.redeem(&n).unwrap().is_none(), "segundo canje");
        assert!(s.redeem("inventado").unwrap().is_none());
        assert!(s.is_valid(Some(&format!("otra=1; {COOKIE}={session}"))));
        assert!(!s.is_valid(Some(&format!("{COOKIE}=x{session}"))));
        assert!(!s.is_valid(None));
    }
}
