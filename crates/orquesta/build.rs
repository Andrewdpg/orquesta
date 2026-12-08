//! Puts the commit the binary was built from in `orquesta --version`.

fn main() {
    let commit = match std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        // Built outside a checkout (a source tarball): the version says so instead of guessing.
        _ => String::new(),
    };
    let commit = if commit.is_empty() {
        "unknown"
    } else {
        &commit
    };
    println!("cargo:rustc-env=ORQUESTA_GIT={commit}");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
}
