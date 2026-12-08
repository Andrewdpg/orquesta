//! The local UI: builds the JSON views that `ui_workspace` serves (job detail, artifacts and
//! traces), reading the same models as `pending` and `activity`. It is neither the server nor the
//! router: that lives in `ui_workspace`. No new dependencies; the scope is loopback.

mod artifact;
mod job;
#[cfg(test)]
mod tests;
mod trace;

pub(crate) use artifact::read_artifact;
#[cfg(test)]
pub(crate) use job::job_json_with;
pub(crate) use job::job_json_with_cache;
pub(crate) use trace::trace_json;

const PORT: u16 = 8787;

pub fn default_port() -> u16 {
    PORT
}

pub(crate) fn param(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (decode(k) == name).then(|| decode(v))
    })
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
