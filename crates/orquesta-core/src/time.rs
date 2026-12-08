//! Measurement and formatting of times shared by the crates of the workspace.

use crate::{Discard, Discardable};
use std::time::{SystemTime, UNIX_EPOCH};

/// The current time. It is the only place that reads it (`SystemTime::now` is in
/// `disallowed-methods` in the rest of the crates): so there is a single point to fix it in a test.
pub fn now() -> SystemTime {
    SystemTime::now()
}

/// Seconds elapsed since the unix epoch.
pub fn now_unix() -> u64 {
    now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .discard(Discard::Accessory)
        .unwrap_or(0)
}

/// Formats a duration in seconds with a compact unit: `s`, `m`, `h` or `d`.
pub fn duration(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

/// Format for age: `"{duration} ago"` / `"hace {duration}"`.
pub fn ago(seconds: u64, locale: crate::Locale) -> String {
    locale.pick(
        format!("{} ago", duration(seconds)),
        format!("hace {}", duration(seconds)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_format() {
        assert_eq!(duration(0), "0s");
        assert_eq!(duration(59), "59s");
        assert_eq!(duration(60), "1m");
        assert_eq!(duration(3599), "59m");
        assert_eq!(duration(3600), "1h");
        assert_eq!(duration(86400), "1d");
        assert_eq!(ago(120, crate::Locale::En), "2m ago");
    }

    #[test]
    fn spanish_ago() {
        assert_eq!(ago(10, crate::Locale::Es), "hace 10s");
    }
}
