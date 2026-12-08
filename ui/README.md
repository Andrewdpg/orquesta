# orquesta UI

The graphical interface of orquesta: a React app that the `orquesta` binary embeds and serves (`orquesta ui`).

## Development

- `npm run dev`: starts the Vite development server.
- `npm run build`: builds the app into a single self-contained HTML file at `crates/orquesta/ui/dist/index.html`, which the binary embeds. The build is committed.
- `npm run typecheck`: type-checks with TypeScript (`tsc --noEmit`).
- `npm test`: runs the unit tests with Node's test runner.
- `npm run generate-types`: regenerates the TypeScript types from the Rust models (`crates/orquesta-presentation` and `crates/orquesta-http`).

## Languages

The UI is in English and Spanish. Texts live in `src/i18n/en.ts` (`as const`) and `src/i18n/es.ts` (`satisfies` the same shape), so a missing translation is a type error. The language is the saved preference, else the browser's, else English, and the UI sends it to the server in `Accept-Language`: the texts that the server writes (reasons, notices, progress) come back in that language.

## Types generated from Rust

The types of the API and the views are generated from the Rust definitions with `ts-rs`. They live in `src/api/generated/` and are committed. The UI uses them as they are: it does not read meaning from names or phrases; what a run is, why a job halted or what a baseline said travels as data.

To regenerate them after a Rust struct changes:

```bash
UPDATE_TS_CONTRACT=1 cargo test -p orquesta-http --test ts_contract
# or, from this folder:
npm run generate-types
```

An integration test (`crates/orquesta-http/tests/ts_contract.rs`) checks on every `cargo test` that the files in `src/api/generated/` match the Rust definitions exactly. The UI tests do not catch an old wire value: check the Rust side when a contract changes.
