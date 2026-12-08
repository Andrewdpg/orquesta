//! The project's identifier rules, one per class. Each class has a single function, and the edges only
//! translate it into their error.

/// A job id: letters, numbers, `-`, `_` and `.`; it cannot be `.` or `..`.
pub fn valid_job_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c))
}

/// A workspace id (project or gate): lowercase ASCII, digits, `-` and `_`.
pub fn valid_workspace_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// A slug: lowercase ASCII, digits and `-`. It is the name of an area, of a diagram format, or the
/// variable tail of a structure file.
pub fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
