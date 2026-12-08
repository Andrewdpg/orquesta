//! The operator's directory. It is the only place that reads `HOME` and `XDG_DATA_HOME`: if it is
//! missing or empty, it fails instead of resolving relative paths against the current directory silently.

use crate::Error;
use crate::error::R;
use std::path::PathBuf;

pub fn home() -> R<PathBuf> {
    from(std::env::var_os("HOME"))
}

/// `$XDG_DATA_HOME` if it is an absolute path; otherwise `~/.local/share`, as the XDG specification says.
pub fn data() -> R<PathBuf> {
    match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => Ok(p),
        _ => Ok(home()?.join(".local/share")),
    }
}

/// The user's runtime files folder (`$XDG_RUNTIME_DIR`, `0700` per the XDG specification) or, if it
/// is not set, the system's temporary directory.
pub fn runtime() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir)
}

fn from(value: Option<std::ffi::OsString>) -> R<PathBuf> {
    match value {
        Some(v) if !v.is_empty() => Ok(PathBuf::from(v)),
        _ => Err(Error::HomeUndefined),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_home_or_empty_is_error() {
        assert_eq!(
            from(None).unwrap_err().to_string(),
            "the HOME variable is not set"
        );
        assert_eq!(
            from(Some(std::ffi::OsString::new()))
                .unwrap_err()
                .to_string(),
            "the HOME variable is not set"
        );
        assert_eq!(
            from(Some(std::ffi::OsString::from("/home/x"))).unwrap(),
            PathBuf::from("/home/x")
        );
    }
}
