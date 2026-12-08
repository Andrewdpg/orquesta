# Contributing

Thanks for helping. Bug reports, fixes and ideas are welcome; for anything large, open an issue first so we agree on the direction.

## Set up

```
./install.sh                    # or: npm ci --prefix ui && npm run build --prefix ui
```

The embedded UI must be built before the Rust crates compile (`orquesta-http` checks it).

## Before you send a change

CI runs the equivalent of these (it type-checks the UI as part of `npm run build`):

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm test --prefix ui
npx --prefix ui tsc --noEmit -p ui
```

Tests use fake `docker` and agent executables, run in-process and need neither Docker nor credentials.

## Conventions

- Code, comments, tests and docs are in English. User-facing text goes in both catalogs (`en` and `es`).
- One logical change per commit; each commit builds and passes the tests on its own. Messages look like `fix(scope): what and why`.
- How to decide and what the lints enforce is in [AGENTS.md](AGENTS.md). Read it first: several rules (no `std::fs` outside `orquesta_core::file`, file and function length caps) are enforced by clippy and tests.
- Anything a person can do must also be possible in the UI, not only in the CLI.

By contributing you agree that your work is licensed under the MIT license.
