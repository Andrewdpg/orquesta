# Working agreements for agents (and people)

The compiler, clippy and the tests enforce what can be enforced (section 1). This file holds what a
machine cannot judge: how to decide. When a rule here becomes mechanically checkable, move it to a test
and delete it from here.

## 1. What is enforced (do not weaken it, do not work around it)

| Guard | Where | What it stops |
|---|---|---|
| Workspace lints | `Cargo.toml` `[workspace.lints]` | `#[allow]` without a reason, lossy `_ =` discards, too-long functions (80 lines) |
| Forbidden methods | `clippy.toml` (root and per crate) | raw `std::fs` (use `orquesta_core::file`), `SystemTime::now` (use `orquesta_core::now`), swallowing a `Result` with `.ok()`/`unwrap_or*`/`is_ok` (name why with `Discardable::discard(Discard::..)`) |
| Architecture tests | `crates/orquesta/tests/architecture.rs` | production files over 700 lines, crates loosening the root clippy rules, a crate redefining lints, extra clippy/cargo config |
| Request parity | `crates/orquesta/tests/request_rules.rs` | the CLI and the UI validating the same request differently |
| UI rules | `ui/src/rules.test.ts` | borders without a token, fake hairlines, external resources, stray uppercase, unplanned `<details>` |

Run before every commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and for UI work
`npm test --prefix ui` and `npx --prefix ui tsc --noEmit -p ui`. The embedded UI must be built first
(`npm ci --prefix ui && npm run build --prefix ui`) or `orquesta-http` will not compile. CI runs exactly these commands (`fmt --check`, clippy with `-D warnings`, the Rust and UI tests, the UI build).

Generated files fail their test when stale: regenerate with `UPDATE_ERROR_TABLE=1 cargo test -p orquesta --test error_table`
(`error_table.txt`) and `npm run generate-types --prefix ui` (`UPDATE_TS_CONTRACT=1`, `ui/src/api/generated/index.ts`).

## 2. How to decide (what no test can check)

1. **Find out why before you change.** Code that looks wrong is sometimes a decision. Look in `git log -S`,
   the README, the comments and the tests. Three outcomes: it was an oversight (fix it), it is a decision that
   still holds (leave it and write a one-line `// Why:` where the next reader will look), or the reason is gone
   (fix it and say so in the commit). Never "fix" something you could not explain.
2. **Fix the cause, not the symptom.** Before editing, find every caller. If one shared place fixes all of them,
   fix it there.
3. **Design so the mistake cannot be written** before adding a rule that lists mistakes. A new lint, regex test
   or prompt instruction is the last resort: lists of forbidden names are bypassed by the next name. If a design
   change makes an existing rule redundant, delete the rule.
4. **One owner per fact.** Paths of the on-disk layout live in `orquesta_core::paths`; reads and writes go through
   `orquesta_core::file`; errors carry a `Kind` that maps to one HTTP status. Do not rebuild these elsewhere.
5. **Layers point one way.** `macros <- core <- domain <- (env, store) <- engine <- (views, owner) <- presentation <- http <- orquesta (CLI)`
   (read the `[dependencies]` of each `crates/*/Cargo.toml` for the exact edges; `env` and `store` are siblings).
   The domain does no IO. Presentation text is the catalogs or a literal en/es pair through `Text::new(en, es)`, never one language alone.
6. **YAGNI.** No trait with one implementation, no config for a value that never changes, no abstraction for
   a second caller that does not exist. Docker, claude and the like are faked in tests by executables
   (`crates/orquesta/tests/common/fakes.rs`), not by a trait. Duplication is fixed when the third copy appears or when the copies
   must change together, not before.
7. **Everything the person can do is in the UI** (flags and actions too), with en+es text, not only in the CLI.
8. **No compatibility code** for old disk formats: this project has no installed base yet; change the format and the fixtures.

## 3. Conventions

- Code, comments, tests and docs are in English. User-facing text is in the en and es catalogs.
- Atomic commits: each one builds and passes the tests alone. No "fix after" commits for your own change.
  Messages: `feat|fix|refactor|docs|chore(scope): what and why in one line`.
- A moved block is a pure move commit; a behaviour change is a separate commit.
- Do not print secrets. Check them with `test -n`/length, never by echoing the value.
- Production-line caps (700) do not count test code.
- A review finding is an ERROR (fix at the root), JUSTIFIED (leave it, write `// Why:`), PARTIAL (both) or a FALSE POSITIVE (change nothing).
- Do not run agents against real credentials or leave stray servers running; tests write to
  `target/orquesta-home-tests` and set `ORQUESTA_LOCAL=1` (`.cargo/config.toml`), so a CLI call runs in-process and
  leaves no background server; `tests/client.rs` starts one on purpose.
