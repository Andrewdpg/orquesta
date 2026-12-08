//! The server embeds the built UI (`include_str!` in `src/ui_workspace/mod.rs`). It does not build it:
//! running npm from a build script is slow, fails offline and surprises whoever only wants to compile.
//! This only says what to do when it is missing, instead of a "couldn't read ..." from the compiler.

fn main() {
    let dist = "../orquesta/ui/dist/index.html";
    println!("cargo:rerun-if-changed={dist}");
    if !std::path::Path::new(dist).exists() {
        eprintln!("error: the UI is not built ({dist} is missing).");
        eprintln!(
            "       run `npm ci --prefix ui && npm run build --prefix ui` from the repository root, then build again."
        );
        std::process::exit(1);
    }
}
