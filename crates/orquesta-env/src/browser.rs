//! Opens a URL in the person's browser. It lives in the environment because it launches a process: the
//! HTTP side launches none (`std::process::Command::new` is forbidden in its `clippy.toml`).

use orquesta_core::{Discard, Discardable};
use std::process::Command;

/// Opens `url` with `open` (macOS) or `xdg-open`. It is optional: without a graphical environment nothing happens.
pub fn open(url: &str) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    // ignored: opening the browser is optional; without a graphical environment the server carries on the same.
    Command::new(cmd)
        .arg(url)
        .spawn()
        .ignore(Discard::Accessory);
}
