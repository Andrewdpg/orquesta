//! Architecture rules that the compiler and clippy cannot enforce. Each test names the decision of the
//! design document that it enforces; if a rule stops holding, it fails here and not in a review.
#![expect(
    clippy::disallowed_methods,
    reason = "the tests build the disk by hand"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Line cap for a production file (decision of phase 8o). The `#[cfg(test)] mod … { … }` blocks and
/// the files declared with `#[cfg(test)] mod x;` do not count; anything else does, whatever the file
/// is called (8r).
const MAX_LINES: usize = 700;

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn repo_root() -> PathBuf {
    crates().parent().expect("the repo root").to_path_buf()
}

fn rs_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).expect("read the directory").flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_under(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// All the `.rs` files under `src/` of all the crates, including test modules in their own file.
fn src_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for c in fs::read_dir(crates()).expect("read crates/").flatten() {
        let src = c.path().join("src");
        if src.is_dir() {
            rs_under(&src, &mut out);
        }
    }
    out.sort();
    out
}

/// All the `.rs` files of the workspace: `src/`, `tests/`, `benches/` and `examples/` of each crate.
fn all_rs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for c in fs::read_dir(crates()).expect("read crates/").flatten() {
        for sub in ["src", "tests", "benches", "examples"] {
            let d = c.path().join(sub);
            if d.is_dir() {
                rs_under(&d, &mut out);
            }
        }
    }
    out.sort();
    out
}

/// The files that a parent declares as a test module: `#[cfg(test)]` followed by `mod x;`.
/// They are the only ones excluded for being test code; the file's name does not count.
fn test_modules_in_file(files: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for p in files {
        let text = fs::read_to_string(p).expect("read the file");
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if l.trim() != "#[cfg(test)]" {
                continue;
            }
            let Some(next) = lines.get(i + 1) else {
                continue;
            };
            let next = next.trim();
            let next = next
                .strip_prefix("pub(crate) ")
                .or_else(|| next.strip_prefix("pub(super) "))
                .unwrap_or(next);
            let Some(name) = next.strip_prefix("mod ").and_then(|r| r.strip_suffix(';')) else {
                continue;
            };
            let parent = p.parent().expect("parent");
            let stem = p.file_stem().expect("name").to_string_lossy();
            let base = if matches!(stem.as_ref(), "mod" | "lib" | "main") {
                parent.to_path_buf()
            } else {
                parent.join(stem.as_ref())
            };
            out.insert(base.join(format!("{name}.rs")));
            out.insert(base.join(name).join("mod.rs"));
        }
    }
    out
}

fn production_files() -> Vec<PathBuf> {
    let all = src_files();
    let test = test_modules_in_file(&all);
    all.into_iter().filter(|p| !test.contains(p)).collect()
}

/// The production lines: all of them except those of the `#[cfg(test)] mod x { … }` modules, which open
/// on the line after the attribute and close with a `}` in column 0.
fn production_lines(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    let mut n = 0;
    let mut i = 0;
    while i < lines.len() {
        let module = lines[i].trim_end() == "#[cfg(test)]"
            && lines.get(i + 1).is_some_and(|l| {
                let l = l.trim_start_matches("pub(crate) ");
                l.starts_with("mod ") && l.trim_end().ends_with('{')
            });
        if module {
            i += 2;
            while i < lines.len() && lines[i] != "}" {
                i += 1;
            }
            i += 1;
            continue;
        }
        n += 1;
        i += 1;
    }
    n
}

#[test]
fn no_production_file_exceeds_line_cap() {
    let too_long: Vec<String> = production_files()
        .iter()
        .filter_map(|p| {
            let n = production_lines(&fs::read_to_string(p).expect("read the file"));
            (n > MAX_LINES).then(|| format!("{} ({n})", p.display()))
        })
        .collect();
    assert!(
        too_long.is_empty(),
        "over {MAX_LINES} production lines: {too_long:?}"
    );
}

#[test]
fn count_discards_test_modules() {
    let text = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() {}\n}\nfn c() {}\n";
    assert_eq!(production_lines(text), 2);
}

#[test]
fn a_file_named_tests_that_is_not_a_test_module_counts() {
    let d = tempfile::tempdir().expect("temporary");
    let src = d.path().join("src");
    fs::create_dir_all(src.join("a")).expect("a/");
    fs::write(src.join("lib.rs"), "mod a;\n#[cfg(test)]\nmod checks;\n").expect("lib");
    fs::write(src.join("a.rs"), "mod tests;\n").expect("a");
    let files = vec![src.join("lib.rs"), src.join("a.rs")];
    let test = test_modules_in_file(&files);
    assert!(test.contains(&src.join("checks.rs")));
    assert!(
        !test.contains(&src.join("a").join("tests.rs")),
        "`mod tests;` without `#[cfg(test)]` is production"
    );
}

// --- Text helpers used by the detectors below ---

fn relative(p: &Path) -> String {
    p.strip_prefix(crates())
        .expect("under crates/")
        .display()
        .to_string()
}

/// The index of the closing delimiter that matches the opening one at `from` (`{`, `(`, `[` or `<`).
fn close(text: &[u8], from: usize) -> usize {
    let (open_char, close_char) = match text[from] {
        b'{' => (b'{', b'}'),
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        _ => (b'<', b'>'),
    };
    let mut d = 0usize;
    for (i, &c) in text.iter().enumerate().skip(from) {
        if c == open_char {
            d += 1;
        } else if c == close_char {
            d -= 1;
            if d == 0 {
                return i;
            }
        }
    }
    panic!("opening without closing at {from}");
}

// --- The lint configuration is not loosened (M1, M2, 8r) ---

/// The `{ path = "…" }` lines of a `clippy.toml`.
fn forbidden(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let rest = l.split_once("path = \"")?.1;
            Some(rest.split_once('"')?.0.to_string())
        })
        .collect()
}

fn threshold(text: &str) -> Option<String> {
    text.lines()
        .find(|l| l.starts_with("too-many-lines-threshold"))
        .map(str::to_string)
}

/// Clippy does not merge a crate's `clippy.toml` with the root one: it replaces it. Each copy has to
/// carry the same line threshold and, except for `orquesta-core` (the only one that touches the disk),
/// all the root's forbidden methods.
/// What each crate forbids on top of the root. Presentation does not query the disk, not even to check
/// whether something exists (phase 8m/8n, M2); the engine does not read environment variables (phase 8o).
const OWN: &[(&str, &[&str])] = &[
    (
        "orquesta-core",
        &[
            "core::result::Result::ok",
            "core::result::Result::unwrap_or",
            "core::result::Result::unwrap_or_default",
            "core::result::Result::unwrap_or_else",
            "core::result::Result::is_ok",
            "core::result::Result::is_err",
            "core::result::Result::is_ok_and",
            "core::result::Result::is_err_and",
            "core::result::Result::map_or",
            "core::result::Result::map_or_else",
            "core::result::Result::err",
            "core::result::Result::iter",
            "core::result::Result::iter_mut",
        ],
    ),
    (
        "orquesta-presentation",
        &[
            "std::path::Path::exists",
            "std::path::Path::is_dir",
            "std::path::Path::is_file",
            "std::path::Path::canonicalize",
            "std::fs::read_dir",
            "std::fs::metadata",
            "std::fs::symlink_metadata",
            "std::fs::canonicalize",
            "std::fs::exists",
            "std::fs::read_link",
            "std::path::Path::try_exists",
            "std::path::Path::metadata",
            "std::path::Path::symlink_metadata",
            "std::path::Path::read_dir",
            "std::path::Path::read_link",
            "std::path::Path::is_symlink",
            "std::process::Command::new",
        ],
    ),
    (
        "orquesta-engine",
        &[
            "std::env::var",
            "std::env::var_os",
            "std::env::vars",
            "std::env::vars_os",
            "std::env::home_dir",
            "std::process::Command::new",
        ],
    ),
    ("orquesta-http", &["std::process::Command::new"]),
];

#[test]
fn each_crate_keeps_its_own_prohibitions() {
    for (krate, methods) in OWN {
        let p = crates().join(krate).join("clippy.toml");
        let own = forbidden(&fs::read_to_string(&p).expect("the crate's clippy.toml"));
        let lack: Vec<_> = methods
            .iter()
            .filter(|m| !own.iter().any(|x| x == *m))
            .collect();
        assert!(lack.is_empty(), "{} does not forbid {lack:?}", p.display());
    }
}

#[test]
fn crate_clippy_tomls_do_not_loosen_root() {
    let root = fs::read_to_string(crates().join("../clippy.toml")).expect("the root clippy.toml");
    let root_forbidden = forbidden(&root);
    assert!(!root_forbidden.is_empty(), "the root forbids nothing");
    for c in fs::read_dir(crates()).expect("read crates/").flatten() {
        let p = c.path().join("clippy.toml");
        let Ok(text) = fs::read_to_string(&p) else {
            continue;
        };
        assert_eq!(threshold(&text), threshold(&root), "{}", p.display());
        if c.file_name() == "orquesta-core" {
            continue;
        }
        let own = forbidden(&text);
        let lack: Vec<_> = root_forbidden.iter().filter(|m| !own.contains(m)).collect();
        assert!(lack.is_empty(), "{} does not forbid {lack:?}", p.display());
    }
}

/// Every crate inherits the workspace lints and none of them redefines them: a `[lints.clippy]` of its
/// own in its `Cargo.toml` replaces the workspace one without clippy warning.
#[test]
fn each_crate_inherits_workspace_lints() {
    for c in fs::read_dir(crates()).expect("read crates/").flatten() {
        let p = c.path().join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&p) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let i = lines.iter().position(|l| *l == "[lints]");
        assert!(
            i.is_some_and(|i| lines.get(i + 1) == Some(&"workspace = true")),
            "{} has no `[lints]` followed by `workspace = true`",
            p.display()
        );
        let own: Vec<&&str> = lines
            .iter()
            .filter(|l| {
                l.starts_with("[lints.") || (l.starts_with("[target") && l.contains("lints"))
            })
            .collect();
        assert!(own.is_empty(), "{} redefines lints: {own:?}", p.display());
        assert!(
            !lines
                .iter()
                .any(|l| l.starts_with("build ") || l.starts_with("build=")),
            "{} declares a build.rs: it can pass flags to the compiler",
            p.display()
        );
    }
    let root = fs::read_to_string(repo_root().join("Cargo.toml")).expect("the root Cargo.toml");
    for rule in [
        "allow_attributes = \"deny\"",
        "allow_attributes_without_reason = \"deny\"",
        "disallowed_methods = \"deny\"",
        "too_many_lines = \"warn\"",
        "let_underscore_must_use = \"deny\"",
    ] {
        assert!(root.contains(rule), "the workspace has no `{rule}`");
    }
}

/// There is only a `clippy.toml` at the root and in a crate's folder. A `.clippy.toml` (which clippy
/// prefers), one in `crates/`, or a cargo configuration (`.cargo/config.toml`, which can change flags or
/// `CLIPPY_CONF_DIR`) loosen the lints without touching any reviewed `clippy.toml`.
#[test]
fn no_lint_config_out_of_place() {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(d).expect("read").flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if matches!(name.as_str(), ".git" | "node_modules" | "target") {
                    continue;
                }
                walk(&p, out);
            } else if matches!(
                name.as_str(),
                "clippy.toml" | ".clippy.toml" | "config" | "config.toml"
            ) {
                out.push(p);
            }
        }
    }
    let root = repo_root();
    let mut found = Vec::new();
    walk(&root, &mut found);
    let bad: Vec<String> = found
        .iter()
        .filter(|p| {
            let name = p.file_name().expect("name").to_string_lossy();
            let parent = p.parent().expect("parent");
            match name.as_ref() {
                "clippy.toml" => parent != root && parent.parent() != Some(crates().as_path()),
                ".clippy.toml" => true,
                // A cargo config is out of place if it touches lints (`rustflags`, `-A`,
                // `--cap-lints`); an `[env]` (the `ORQUESTA_HOME` of the tests) is legitimate.
                _ => {
                    parent.file_name().is_some_and(|n| n == ".cargo")
                        && fs::read_to_string(p).is_ok_and(|t| {
                            t.contains("rustflags") || t.contains("lints") || t.contains("-A")
                        })
                }
            }
        })
        .map(|p| p.display().to_string())
        .collect();
    assert!(bad.is_empty(), "lint configuration out of place: {bad:?}");
}

// --- Never `allow`; `expect` only where the list says so (8o, 8r) ---

/// The text with the content of each string literal (`"…"`, `r"…"`, `r#"…"#`) replaced by spaces and
/// without comments, keeping the line breaks: what is inside a string or a comment is not code.
fn without_strings(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\'' && i + 2 < b.len() && (b[i + 2] == b'\'' || b[i + 1] == b'\\') {
            // A character literal (`'"'`, `'\''`): it is skipped whole.
            let end = b[i + 1..]
                .iter()
                .position(|&c| c == b'\'')
                .map_or(i + 1, |x| x + i + 1);
            i = end.max(i + 2) + 1;
            continue;
        }
        let raw = b[i] == b'r' && (b.get(i + 1) == Some(&b'"') || b.get(i + 1) == Some(&b'#'));
        if b[i] != b'"' && !raw {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut hashes = 0;
        if raw {
            j += 1;
            while b.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) != Some(&b'"') {
                i += 1;
                continue;
            }
        }
        j += 1;
        while j < b.len() {
            if !raw && b[j] == b'\\' {
                j += 2;
                continue;
            }
            if b[j] == b'"'
                && b[j + 1..].iter().take(hashes).all(|&c| c == b'#')
                && b[j + 1..].len() >= hashes
            {
                break;
            }
            j += 1;
        }
        for c in out.iter_mut().take(j.min(b.len())).skip(i + 1) {
            if *c != b'\n' {
                *c = b' ';
            }
        }
        i = j + 1 + hashes;
    }
    // With the strings blanked, every `//` starts a comment up to the end of the line.
    String::from_utf8_lossy(&out)
        .lines()
        .map(|l| l.find("//").map_or(l, |i| &l[..i]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Each `#[…]` or `#![…]` attribute of a text already without strings: (line, content between brackets).
fn attributes(text: &str) -> Vec<(usize, &str)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(k) = text[i..].find('#').map(|x| x + i) {
        i = k + 1;
        let mut j = k + 1;
        if b.get(j) == Some(&b'!') {
            j += 1;
        }
        if b.get(j) != Some(&b'[') {
            continue;
        }
        let end = close(b, j);
        // An indented attribute starts mid-line: the line breaks are counted, not the lines.
        out.push((text[..k].matches('\n').count() + 1, &text[j + 1..end]));
        i = end;
    }
    out
}

/// No `allow(...)` attribute: neither outer nor inner (`#![allow]`, which `allow_attributes` does not
/// see), nor inside `cfg_attr`, nor in a macro body (where clippy does not look).
#[test]
fn no_attribute_allows_lints() {
    let mut bad = Vec::new();
    for p in all_rs() {
        let text = without_strings(&fs::read_to_string(&p).expect("read"));
        for (line, attr) in attributes(&text) {
            if attr
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|w| w == "allow")
            {
                bad.push(format!("{}:{line}: #[{}]", p.display(), attr.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "`allow` attributes: {bad:#?}");
}

/// Each lint `expect` in production: (file relative to `crates/`, scope, lint, forbidden methods it
/// uses). The scope is what the attribute annotates: `fn name` or `let name`. An
/// `expect(clippy::disallowed_methods)` silences its whole scope, so the scope has to use **exactly**
/// the declared methods: another forbidden method inside it, or a new function with its own `expect`
/// in a file already listed, fails (review 9, A2).
const EXPECT_ALLOWED: &[(&str, &str, &str, &[&str])] = &[
    (
        "orquesta-core/src/discard.rs",
        "fn discard",
        DM,
        &["core::result::Result::ok"],
    ),
    (
        "orquesta-env/src/credentials.rs",
        "let tty",
        DM,
        &["std::fs::OpenOptions::open"],
    ),
    (
        "orquesta-store/src/lib.rs",
        "fn usd_to_micro",
        "clippy::cast_possible_truncation",
        &[],
    ),
    (
        "orquesta-store/src/lib.rs",
        "fn usd_to_micro",
        "clippy::cast_sign_loss",
        &[],
    ),
    (
        "orquesta-store/src/lib.rs",
        "fn micro_to_usd",
        "clippy::cast_precision_loss",
        &[],
    ),
    (
        "orquesta-engine/src/job/lock.rs",
        "fn shared_probe",
        DM,
        &["std::fs::File::try_lock_shared"],
    ),
    (
        "orquesta-http/src/ui_workspace/server.rs",
        "fn serve_streams",
        DM,
        &["std::thread::spawn"],
    ),
    (
        "orquesta-http/src/ui_workspace/server.rs",
        "fn listen_socket",
        DM,
        &["std::thread::spawn"],
    ),
];

const DM: &str = "clippy::disallowed_methods";

/// What the attribute that starts on line `line` of a text without strings annotates: (`fn name`, its
/// body between braces) or (`let name`, the statement up to its `;`).
fn scope(text: &str, line: usize) -> Option<(String, String)> {
    let b = text.as_bytes();
    let mut i: usize = text.lines().take(line - 1).map(|l| l.len() + 1).sum();
    loop {
        while b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b[i] != b'#' {
            break;
        }
        let open_char = text[i..].find('[').expect("attribute") + i;
        i = close(b, open_char) + 1;
    }
    let rest = &text[i..];
    let name = |s: &str| -> String {
        s.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("")
            .to_string()
    };
    if let Some(r) = rest.strip_prefix("let ") {
        let mut d = 0i32;
        let end = rest
            .char_indices()
            .find(|&(_, c)| {
                match c {
                    '(' | '[' | '{' => d += 1,
                    ')' | ']' | '}' => d -= 1,
                    _ => {}
                }
                c == ';' && d == 0
            })
            .map_or(rest.len(), |(k, _)| k);
        return Some((
            format!("let {}", name(r.trim_start_matches("mut "))),
            rest[..end].to_string(),
        ));
    }
    let brace = rest.find('{')?;
    let f = rest[..brace].find("fn ")?;
    let end = close(b, i + brace);
    Some((
        format!("fn {}", name(&rest[f + 3..])),
        text[i + brace..=end].to_string(),
    ))
}

/// How a call to the forbidden method `path` is written: `module::f(` for a module function;
/// `Type::f(` or `.f(` for what hangs off a type.
fn patterns(path: &str) -> Vec<String> {
    let segments: Vec<&str> = path.split("::").collect();
    let (previous, name) = (segments[segments.len() - 2], segments[segments.len() - 1]);
    let mut out = vec![format!("{previous}::{name}(")];
    if previous.starts_with(|c: char| c.is_ascii_uppercase()) {
        out.push(format!(".{name}("));
    }
    out
}

/// The methods forbidden by the `clippy.toml` that governs the file's crate.
fn crate_forbidden(rel: &str) -> Vec<String> {
    let krate = rel.split('/').next().expect("crate");
    let own = crates().join(krate).join("clippy.toml");
    let p = if own.exists() {
        own
    } else {
        crates().join("../clippy.toml")
    };
    forbidden(&fs::read_to_string(p).expect("clippy.toml"))
}

/// Whether the scope uses exactly the declared forbidden methods: the ones it declares and does not
/// use, and the ones it uses without declaring.
fn methods_outside_declared(body: &str, declared: &[&str], forbidden: &[String]) -> Vec<String> {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let mut bad = Vec::new();
    for d in declared {
        if !patterns(d).iter().any(|x| compact.contains(x.as_str())) {
            bad.push(format!("declares `{d}` and does not use it"));
        }
    }
    for p in forbidden {
        let covered = |x: &String| declared.iter().any(|d| patterns(d).contains(x));
        if let Some(x) = patterns(p)
            .iter()
            .find(|x| compact.contains(x.as_str()) && !covered(x))
        {
            bad.push(format!("uses `{p}` (`{x}`) without declaring it"));
        }
    }
    bad
}

/// Each `expect(..)` in a text: (line, whether it is bounded to test by `cfg_attr(test, ..)`, lints).
/// It looks for `expect(` anywhere in the attribute: only `cfg_attr(test, ..)` bounds it to test; inside
/// any other `cfg_attr` (`all()`, `not(test)`…) it is production code (review 8, C).
fn expects(text: &str) -> Vec<(usize, bool, Vec<String>)> {
    attributes(text)
        .into_iter()
        .filter_map(|(line, attr)| {
            let attr: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
            let test = attr.starts_with("cfg_attr(test,");
            let b = attr.as_bytes();
            let mut lints = Vec::new();
            let mut from = 0;
            while let Some(i) = attr[from..].find("expect(").map(|x| x + from) {
                let open_char = i + "expect".len();
                let end = close(b, open_char);
                let standalone = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
                if standalone {
                    lints.extend(
                        attr[open_char + 1..end]
                            .split(',')
                            .map(|s| s.trim_end_matches(')').to_string())
                            .filter(|s| {
                                !s.starts_with("reason") && !s.starts_with('"') && !s.is_empty()
                            }),
                    );
                }
                from = end;
            }
            (!lints.is_empty()).then_some((line, test, lints))
        })
        .collect()
}

/// The lines that fall inside a `#[cfg(test)] mod x { … }` (closed by a `}` in column 0).
fn test_module_lines(text: &str) -> BTreeSet<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < lines.len() {
        let module = lines[i].trim_end() == "#[cfg(test)]"
            && lines.get(i + 1).is_some_and(|l| {
                l.trim_start_matches("pub(crate) ").starts_with("mod ")
                    && l.trim_end().ends_with('{')
            });
        if module {
            let ini = i;
            while i < lines.len() && lines[i] != "}" {
                i += 1;
            }
            out.extend(ini + 1..=i + 1);
        }
        i += 1;
    }
    out
}

#[test]
fn lint_expects_are_in_list() {
    let test_in_file = test_modules_in_file(&src_files());
    let mut bad = Vec::new();
    let mut used = BTreeSet::new();
    for p in all_rs() {
        let text = without_strings(&fs::read_to_string(&p).expect("read"));
        let rel = relative(&p);
        let test_file = rel.contains("/tests/") || test_in_file.contains(&p);
        let in_test_module = test_module_lines(&text);
        for (line, bounded, lints) in expects(&text) {
            let test = test_file || bounded || in_test_module.contains(&line);
            for lint in lints {
                // In a test, the attribute's `reason` is enough.
                if test {
                    continue;
                }
                let Some((name, body)) = scope(&text, line) else {
                    bad.push(format!(
                        "{rel}:{line}: expect({lint}) on something that is not a function or a `let`"
                    ));
                    continue;
                };
                let Some((_, _, _, declared)) = EXPECT_ALLOWED
                    .iter()
                    .find(|(a, n, l, _)| *a == rel && *n == name && *l == lint)
                else {
                    bad.push(format!("{rel}:{line}: expect({lint}) on `{name}`"));
                    continue;
                };
                used.insert((rel.clone(), name.clone(), lint.clone()));
                if lint == DM {
                    for m in methods_outside_declared(&body, declared, &crate_forbidden(&rel)) {
                        bad.push(format!("{rel}:{line}: `{name}` {m}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "`expect` outside the list: {bad:#?}");
    let leftover: Vec<_> = EXPECT_ALLOWED
        .iter()
        .filter(|(a, n, l, _)| !used.contains(&(a.to_string(), n.to_string(), l.to_string())))
        .collect();
    assert!(
        leftover.is_empty(),
        "the list allows `expect`s that no longer exist: {leftover:?}"
    );
}

/// The scope detector sees the function or statement that the `expect` annotates, and the method
/// detector sees a new forbidden method inside a scope that is already allowed (review 9, A2).
#[test]
fn scope_detector_sees_what_expect_silences() {
    let text = "#[expect(\n    clippy::disallowed_methods,\n    reason = \"x\"\n)]\npub(crate) fn probe(f: &File) -> bool {\n    f.try_lock_shared().is_ok()\n}\nfn g() {\n    #[expect(clippy::disallowed_methods, reason = \"y\")]\n    let out = fs::write(&a, b).map(|()| 1);\n    out\n}\n";
    let (name, body) = scope(text, 1).unwrap();
    assert_eq!(name, "fn probe");
    let forbidden = vec![
        "std::fs::File::try_lock_shared".to_string(),
        "core::result::Result::is_ok".to_string(),
        "std::fs::write".to_string(),
    ];
    assert_eq!(
        methods_outside_declared(&body, &["std::fs::File::try_lock_shared"], &forbidden),
        ["uses `core::result::Result::is_ok` (`.is_ok(`) without declaring it"]
    );
    let (name, body) = scope(text, 9).unwrap();
    assert_eq!(name, "let out");
    assert!(methods_outside_declared(&body, &["std::fs::write"], &forbidden).is_empty());
    assert_eq!(
        methods_outside_declared(
            &body,
            &["std::fs::write", "core::result::Result::is_ok"],
            &forbidden
        ),
        ["declares `core::result::Result::is_ok` and does not use it"]
    );
}

#[test]
fn strings_do_not_count_as_code() {
    let text = "let a = \"#[allow(x)]\"; let b = r#\"#![allow(y)]\"#; let c = '\"';\n#[allow(z)] // #![allow(w)]\n/// `#![allow(v)]`\n";
    let clean = without_strings(text);
    let atr: Vec<_> = attributes(&clean)
        .into_iter()
        .map(|(l, a)| (l, a.trim().to_string()))
        .collect();
    assert_eq!(atr, [(2, "allow(z)".to_string())]);
}

#[test]
fn expect_detector_sees_forms_of_writing_it() {
    let text = "#![expect(clippy::a, reason = \"x\")]\n#![cfg_attr(\n    test,\n    expect(\n        clippy::b,\n        clippy::c,\n        reason = \"y\"\n    )\n)]\n#[expect(dead_code, reason = \"z\")]\nfn f() {}\n";
    assert_eq!(
        expects(text),
        vec![
            (1, false, vec!["clippy::a".to_string()]),
            (
                2,
                true,
                vec!["clippy::b".to_string(), "clippy::c".to_string()]
            ),
            (10, false, vec!["dead_code".to_string()]),
        ]
    );
    // Review 8, C: an `expect` inside any other `cfg_attr` is production code.
    let others = "#[cfg_attr(all(), expect(clippy::d, reason = \"x\"))]\n#[cfg_attr(not(test), expect(clippy::e))]\n#[cfg_attr(test, inline, expect(clippy::f))]\n";
    assert_eq!(
        expects(others),
        vec![
            (1, false, vec!["clippy::d".to_string()]),
            (2, false, vec!["clippy::e".to_string()]),
            (3, true, vec!["clippy::f".to_string()]),
        ]
    );
}

/// All the code is in `.rs` files that these tests read: a `#[path = "x.inc"]` or an `include!` would
/// bring in code that no architecture test sees, and with it any `expect`, state file name or swallowed
/// read (review 8, C).
#[test]
fn code_is_in_files_tests_read() {
    let mut bad = Vec::new();
    for p in all_rs() {
        let text = without_strings(&fs::read_to_string(&p).expect("read"));
        for (line, attr) in attributes(&text) {
            let a: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
            if a.starts_with("path=") || a.contains(",path=") || a.contains("(path=") {
                bad.push(format!("{}:{line}: #[{}]", p.display(), attr.trim()));
            }
        }
        for (i, l) in text.lines().enumerate() {
            if l.contains("include!") {
                bad.push(format!("{}:{}: include!", p.display(), i + 1));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "code outside the `.rs` files that the tests read: {bad:#?}"
    );
}

// --- An error is only lost with a named reason (phase 8s) ---

/// The `Result` methods that lose the error are in `disallowed-methods` in every crate (clippy resolves
/// the type: a `use … as` does not dodge them). This test covers what clippy does not see: a pattern
/// that consumes a `Result` and throws its error away (`let Ok(x) = r else`, `if let Ok(x) = r`,
/// `while let Ok(x) = r`, an `Err(_)`/`Err(_e)`/`Err(..)` arm). It is written with
/// `r.discard(Discard::…)`, which names why. Looking at a borrowed `Result` (`if let Ok(x) = &r`)
/// does not consume it: the error stays there for whoever handles it afterwards.
fn patterns_that_raise_error(text: &str) -> Vec<(usize, String)> {
    let compact: Vec<String> = text
        .lines()
        .map(|l| l.chars().filter(|c| !c.is_whitespace()).collect())
        .collect();
    // The brace depth at the start of each line: the arms of a `match` share theirs.
    let mut prof = Vec::with_capacity(compact.len());
    let mut d = 0i32;
    for c in &compact {
        prof.push(d);
        d += c.matches('{').count() as i32 - c.matches('}').count() as i32;
    }
    let mut out = Vec::new();
    for (i, (l, c)) in text.lines().zip(&compact).enumerate() {
        let throws = let_with_ok(c)
            || c.contains("Err(_")
            || c.contains("Err(..)")
            // `matches!(r, Ok(x) if …)`: with a guard, `redundant_pattern_matching` does not see it (review 9, A3).
            || (c.contains("matches!(") && c.contains(",Ok("))
            // `_ =>` in a `match` that has an `Ok(` arm: the wildcard takes the unnamed `Err`.
            || (c.starts_with("_=>") && match_with_ok(&compact, &prof, i))
            || (c.contains("{Ok(") && c.contains(",_=>"))
            // `Err(e) => { let _ = e; … }` or `drop(e)`: the error is named in order to throw it away.
            || named_error(c).is_some_and(|e| {
                compact[i..(i + 4).min(compact.len())]
                    .iter()
                    .any(|x| x.contains(&format!("let_={e};")) || x.contains(&format!("drop({e})")))
            });
        if throws {
            out.push((i + 1, l.trim().to_string()));
        }
    }
    out
}

/// A `let` (also `if let`, `while let`, a `let … else`) with `Ok(` anywhere in the pattern (`Ok(x)`,
/// `(a, Ok(b))`, `Some(Ok(c))`) over a consumed `Result`. Looking at a borrowed one does not consume
/// it: only `&name` or `&a.b`; `&call()` is a temporary that is discarded all the same.
fn let_with_ok(c: &str) -> bool {
    let mut from = 0;
    while let Some(k) = c[from..].find("let").map(|x| x + from) {
        from = k + 3;
        // Without spaces, `if let` reads `iflet`: `let` starts the word or follows `if`/`while`.
        let before = &c[..k];
        if !(before.ends_with("if") || before.ends_with("while"))
            && before
                .chars()
                .last()
                .is_some_and(|p| p.is_alphanumeric() || p == '_')
        {
            continue;
        }
        let rest = &c[from..];
        let b = rest.as_bytes();
        let Some(eq_pos) = (0..b.len()).find(|&j| {
            b[j] == b'='
                && !matches!(b.get(j + 1), Some(b'=' | b'>'))
                && (j == 0 || !matches!(b[j - 1], b'=' | b'!' | b'<' | b'>'))
        }) else {
            continue;
        };
        if !rest[..eq_pos].contains("Ok(") {
            continue;
        }
        let right = &rest[eq_pos + 1..];
        let right = &right[..right.find([';', '{']).unwrap_or(right.len())];
        if !(right.starts_with('&') && !right.contains('(')) {
            return true;
        }
    }
    false
}

/// Whether the arm on line `i` is in a `match` that has an `Ok(…) =>` arm: it looks back over the arms
/// at its same depth up to the `match` header.
fn match_with_ok(compact: &[String], prof: &[i32], i: usize) -> bool {
    for j in (0..i).rev() {
        if prof[j] < prof[i] {
            return false;
        }
        let c = &compact[j];
        if prof[j] == prof[i] && c.contains("=>") && (c.starts_with("Ok(") || c.contains("|Ok(")) {
            return true;
        }
    }
    false
}

/// The error name of an `Err(name) =>` arm, if it does not start with `_` (that one `Err(_` already sees).
fn named_error(c: &str) -> Option<String> {
    let k = c.find("Err(")? + 4;
    let name: String = c[k..]
        .chars()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect();
    (!name.is_empty() && c[k + name.len()..].starts_with(")=>")).then_some(name)
}

#[test]
fn no_pattern_raises_error_without_reason() {
    let mut bad = Vec::new();
    for p in production_files() {
        let rel = relative(&p);
        let text = without_strings(&fs::read_to_string(&p).expect("read"));
        let test = test_module_lines(&text);
        for (line, code) in patterns_that_raise_error(&text) {
            if !test.contains(&line) {
                bad.push(format!("{rel}:{line}: {code}"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "patterns that throw an error without naming why (use `discard(Discard::…)`): {bad:#?}"
    );
}

#[test]
fn pattern_detector_sees_what_throws_and_not_borrowed() {
    let text = "let Ok(a) = f() else { return };\nif let Ok(b) = g() {}\nwhile let Ok(n) = r.read(&mut b) {}\nmatch h() { Ok(x) => x, Err(_) => 0 }\nmatch h() { Ok(x) => x, Err(_e) => 0 }\nif let Ok((_, n)) = &resultado {}\nlet violet_ok = 1;\nmatch h() { Ok(x) => x, Err(e) => return Err(e) }\n";
    let lines: Vec<usize> = patterns_that_raise_error(text)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(lines, [1, 2, 3, 4, 5]);
}

/// The dodges that review 9 tested (A3): `Ok(` inside a tuple, a borrowed temporary, `matches!` with a
/// guard, `_ =>` next to `Ok(`, and a named error thrown away.
#[test]
fn pattern_detector_sees_review_9_dodges() {
    let text = "if let (Some(a), Ok(b)) = (x, f()) {}\nif let Ok(t) = &load(r) {}\nlet v = matches!(f(), Ok(t) if t > 0);\nlet n = match f() {\n    Ok(t) => t,\n    _ => 0,\n};\nlet m = match f() {\n    Ok(t) => t,\n    Err(e) => {\n        let _ = e;\n        0\n    }\n};\nlet k = match e {\n    A => 1,\n    _ => 0,\n};\nif let Ok(t) = &x.y {}\nlet a = Ok(1);\nif x == y {}\nlet e = match g {\n    Some(r) => match f() {\n        Ok(h) => h,\n        Err(e) => return e,\n    },\n    _ => 0,\n};\nlet c = match k {\n    A => {\n        Ok(Entry {})\n    }\n    _ => Err(x),\n};\n";
    let lines: Vec<usize> = patterns_that_raise_error(text)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(lines, [1, 2, 3, 6, 10]);
}

// --- The host does not run what an agent configured (review 9, A1) ---

/// The only production `git` is the hardened one in `orquesta-env/src/git.rs` (`git` and
/// `repo_filters`): without `core.fsmonitor`, without hooks and without the repo's filters. Engine,
/// HTTP and presentation do not launch processes (`Command::new` in their `clippy.toml`); this test
/// covers the rest of the environment and the CLI. What proves that the hardened one works is
/// `git::tests::what_configures_nested_repo_does_not_run_on_host`.
#[test]
fn only_host_git_is_hardened() {
    let mut outside = Vec::new();
    let mut in_git = 0;
    for p in production_files() {
        let rel = relative(&p);
        let text = fs::read_to_string(&p).expect("read");
        let test = test_module_lines(&text);
        for (i, l) in text.lines().enumerate() {
            let compact: String = l.chars().filter(|c| !c.is_whitespace()).collect();
            if test.contains(&(i + 1)) || !compact.contains("Command::new(\"git\")") {
                continue;
            }
            if rel == "orquesta-env/src/git.rs" {
                in_git += 1;
            } else {
                outside.push(format!("{rel}:{}", i + 1));
            }
        }
    }
    assert!(outside.is_empty(), "`git` not hardened: {outside:#?}");
    assert_eq!(
        in_git, 2,
        "`git.rs` builds `git` in one place (`git` and `repo_filters`)"
    );
}

/// The dependencies between the crates of the workspace: for each, the internal crates its
/// `[dependencies]` may name. A new edge is a design decision (it changes who may know whom), so it is
/// written here on purpose: update this table, and say why in the commit. The layers, bottom up: `core`
/// and `macros`; `domain`; `env` and `store`; `engine`; `views` and `owner`; `presentation`; `http`; the
/// CLI. Nothing below may depend on what is above it.
const GRAPH: &[(&str, &[&str])] = &[
    ("orquesta-macros", &[]),
    ("orquesta-core", &["orquesta-macros"]),
    ("orquesta-domain", &["orquesta-core", "orquesta-macros"]),
    (
        "orquesta-env",
        &["orquesta-core", "orquesta-domain", "orquesta-macros"],
    ),
    (
        "orquesta-store",
        &["orquesta-core", "orquesta-domain", "orquesta-macros"],
    ),
    (
        "orquesta-engine",
        &[
            "orquesta-core",
            "orquesta-domain",
            "orquesta-env",
            "orquesta-macros",
            "orquesta-store",
        ],
    ),
    (
        "orquesta-views",
        &[
            "orquesta-core",
            "orquesta-domain",
            "orquesta-engine",
            "orquesta-env",
            "orquesta-store",
        ],
    ),
    (
        "orquesta-owner",
        &[
            "orquesta-core",
            "orquesta-domain",
            "orquesta-engine",
            "orquesta-env",
            "orquesta-macros",
        ],
    ),
    (
        "orquesta-presentation",
        &[
            "orquesta-core",
            "orquesta-domain",
            "orquesta-engine",
            "orquesta-views",
        ],
    ),
    (
        "orquesta-http",
        &[
            "orquesta-core",
            "orquesta-domain",
            "orquesta-engine",
            "orquesta-env",
            "orquesta-macros",
            "orquesta-owner",
            "orquesta-presentation",
            "orquesta-views",
        ],
    ),
    (
        "orquesta",
        &[
            "orquesta-core",
            "orquesta-domain",
            "orquesta-engine",
            "orquesta-env",
            "orquesta-http",
            "orquesta-macros",
            "orquesta-owner",
            "orquesta-presentation",
            "orquesta-views",
        ],
    ),
];

/// The workspace crates that a `Cargo.toml` names in its `[dependencies]` (not the dev ones).
fn internal_dependencies(manifest: &str) -> BTreeSet<String> {
    let mut in_dependencies = false;
    let mut found = BTreeSet::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_dependencies = line == "[dependencies]";
        } else if in_dependencies
            && line.starts_with("orquesta")
            && let Some((name, _)) = line.split_once('=')
        {
            found.insert(name.trim().to_string());
        }
    }
    found
}

#[test]
fn crates_depend_only_on_the_allowed_crates() {
    let mut seen = BTreeSet::new();
    for c in fs::read_dir(crates()).expect("read crates/").flatten() {
        let name = c.file_name().to_string_lossy().into_owned();
        let manifest =
            fs::read_to_string(c.path().join("Cargo.toml")).expect("the crate's Cargo.toml");
        let Some((_, allowed)) = GRAPH.iter().find(|(n, _)| *n == name) else {
            panic!(
                "crate `{name}` is not in GRAPH (tests/architecture.rs): add it with the crates it may depend on"
            );
        };
        let extra: Vec<_> = internal_dependencies(&manifest)
            .into_iter()
            .filter(|d| !allowed.contains(&d.as_str()))
            .collect();
        assert!(
            extra.is_empty(),
            "`{name}` now depends on {extra:?}: if the layering allows it, add it to GRAPH in tests/architecture.rs; if not, the dependency goes the wrong way"
        );
        seen.insert(name);
    }
    for (name, _) in GRAPH {
        assert!(
            seen.contains(*name),
            "GRAPH names `{name}`, which is not in crates/"
        );
    }
}

#[test]
fn dependency_reader_ignores_dev_dependencies() {
    let manifest = "[dependencies]\norquesta-core = { path = \"../c\" }\nserde.workspace = true\n\n[dev-dependencies]\norquesta-store = { path = \"../s\" }\n";
    let found: Vec<_> = internal_dependencies(manifest).into_iter().collect();
    assert_eq!(found, ["orquesta-core"]);
}

/// The paths that AGENTS.md and README.md name between backticks (`crates/…`, `ui/…`, `docs/…`,
/// `tests/….rs`, which lives under `crates/orquesta/`) that do not exist. Globs and placeholders
/// (`*`, `<`, `{`) are not paths and are skipped.
fn missing_doc_paths(doc: &str, root: &Path) -> Vec<String> {
    doc.split('`')
        .skip(1)
        .step_by(2)
        .filter(|t| {
            ["crates/", "ui/", "docs/", "tests/"]
                .iter()
                .any(|p| t.starts_with(p))
        })
        .filter(|t| !t.contains(['*', '<', '{', ' ']))
        .filter(|t| {
            let t = t.trim_end_matches('/');
            !root.join(t).exists() && !root.join("crates/orquesta").join(t).exists()
        })
        .map(str::to_string)
        .collect()
}

/// Why: `herramientas/cargo-r` and `filtros_del_repo` outlived the code they named because nothing
/// compared the docs with the tree.
#[test]
fn paths_named_in_the_docs_exist() {
    let root = repo_root();
    for doc in ["AGENTS.md", "README.md"] {
        let text = fs::read_to_string(root.join(doc)).expect("read the doc");
        let missing = missing_doc_paths(&text, &root);
        assert!(
            missing.is_empty(),
            "{doc} names paths that do not exist: {missing:?}; fix the doc or the path"
        );
    }
}

#[test]
fn doc_path_detector_sees_a_missing_path_and_skips_globs() {
    let root = repo_root();
    let doc = "`crates/orquesta/tests/architecture.rs` `tests/architecture.rs` `crates/*/Cargo.toml` \
        `ui/src/` `herramientas/cargo-r` `crates/nope/x.rs` `ui/src/gone.ts`";
    assert_eq!(
        missing_doc_paths(doc, &root),
        ["crates/nope/x.rs", "ui/src/gone.ts"]
    );
}
