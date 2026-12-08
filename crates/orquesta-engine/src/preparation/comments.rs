//! Whether a YAML text has comments: `save` rewrites the file and the comments would be lost, so the
//! page warns before. A small line lexer, not a parser: a parse would drop the comments it looks for.

/// The index where a comment starts on the line, if there is one. A `#` inside quotes or attached to
/// a value does not open a comment; outside them it does when a space separates it or it is at the start.
fn comment_index(line: &str) -> Option<usize> {
    let mut chars = line.char_indices().peekable();
    let mut quote: Option<char> = None;
    let mut escape = false;
    while let Some((i, c)) = chars.next() {
        if quote == Some('"') {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                quote = None;
            }
            continue;
        }
        if quote == Some('\'') {
            if c == '\'' {
                if chars.peek().is_some_and(|&(_, n)| n == '\'') {
                    chars.next();
                } else {
                    quote = None;
                }
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '#' if i == 0
                || line[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace) =>
            {
                return Some(i);
            }
            _ => {}
        }
    }
    None
}

/// Whether the line opens a literal or folded block (`|`, `>`, `|-`, `>2`, …). Its content is text,
/// not comments, even if a line starts with `#`.
fn opens_block(code: &str) -> bool {
    let Some(token) = code.split_whitespace().last() else {
        return false;
    };
    let mut c = token.chars();
    matches!(c.next(), Some('|') | Some('>'))
        && c.all(|x| x.is_ascii_digit() || x == '+' || x == '-')
}

/// Whether any line has a comment that `save` will lose when it rewrites the YAML.
pub(super) fn has_comments(text: &str) -> bool {
    let mut block: Option<usize> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start_matches(' ').len();
        if let Some(parent) = block {
            if line.trim().is_empty() || indent > parent {
                continue;
            }
            block = None;
        }
        let comment = comment_index(line);
        if comment.is_some() {
            return true;
        }
        if opens_block(line) {
            block = Some(indent);
        }
    }
    false
}
