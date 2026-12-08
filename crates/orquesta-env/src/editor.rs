//! Edits a text with the person's editor (`$VISUAL`, `$EDITOR` or `vi`). It lives in the environment
//! because it launches a process and reads environment variables.

use orquesta_core::{Discard, Discardable};
use std::process::Command;

/// Opens `text` in a private temporary file with the editor and returns what was left when it closes.
/// `suffix` is the extension, so the editor highlights the format.
pub fn edit(text: &str, suffix: &str) -> orquesta_core::R<String> {
    let p = std::env::temp_dir().join(format!(
        "orquesta-{}-{}{suffix}",
        std::process::id(),
        orquesta_core::now_unix()
    ));
    orquesta_core::file::write_private(&p, text)?;
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|v| {
            std::env::var(v)
                .discard(Discard::NotTheShape)
                .filter(|e| !e.trim().is_empty())
        })
        .unwrap_or_else(|| "vi".into());
    // `sh -c` lets `$EDITOR` carry arguments (`code --wait`); the path goes as `$1`.
    let state = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(&p)
        .status();
    let original = orquesta_core::file::read_text(&p).require();
    orquesta_core::file::delete_if_exists(&p).ignore(Discard::Cleanup); // ignored: the temporary file was already read; if it remains, it is garbage in $TMPDIR
    match state {
        Ok(s) if s.success() => original,
        Ok(s) => Err(orquesta_core::Error::IoContext {
            context: format!("editor `{editor}` exited with {s}"),
            source: std::io::Error::other("no changes"),
        }),
        Err(source) => Err(orquesta_core::Error::IoContext {
            context: format!("could not open editor `{editor}`"),
            source,
        }),
    }
}
