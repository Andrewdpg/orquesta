# Server, API and configuration

## The UI and the server

```
orquesta ui --workspace ~/dev/acme
```

`orquesta ui` serves the UI at `127.0.0.1:8787` by default. Its options are `--listen addr:port`, `--port N`, `--workspace <dir>`, `--read-only`, `--no-open`, `--show-token` and `--require-token`. With `--read-only` the UI offers no actions and the server rejects every POST.

There is one server per installation, and it is not tied to a workspace. If it is already running, `orquesta ui --workspace <dir>` asks it to open that workspace and prints the link. `orquesta server [--background] [--listen addr:port]` runs the same server without opening a browser.

The CLI actions (`new`, `approve`, `run`, `review`, `decide`, `prepare propose` and so on) go to the server through its socket. The CLI follows the operation until it ends and exits with the code it would have had running by itself. Ctrl+C only detaches: the operation keeps going in the server. If no server is running, the CLI starts one in the background (its log is `logs/server.log` under orquesta's home) and says so once.

With `--local`, or `ORQUESTA_LOCAL=1`, nothing stays in the background: the command runs inside the CLI process and ends with it.

The CLI finds the project by walking up from the current folder until it reaches `.orquesta/project.yaml`.

## Remote server

If the listen address is not a loopback address, the server runs in remote mode. Every `/api/*` route, reads included, then needs a bearer token; `--require-token` asks for one on loopback too. The installation's token is in `~/.local/share/orquesta/api-token` (mode 600) and is created the first time the server starts. `orquesta ui --show-token` prints it and exits.

```
Authorization: Bearer <token>
```

The binary does not do TLS. Put a reverse proxy in front of it, for example Caddy:

```caddy
orquesta.example.test {
    reverse_proxy 127.0.0.1:8787
}
```

## API

Projects are addressed by their stable id.

| Route | What it is |
|---|---|
| `/api/workspaces` | The open workspaces |
| `/api/projects/<id>/jobs/<job>` | One job |
| `/api/actions` | One POST per action, with a lock per project |
| `/api/operations/<id>` | A running operation |
| `/api/operations/<id>/control` | Pause or stop it, without taking the project's lock |

Errors come back as `{error, code, kind}`. The typed contract is generated into `ui/src/api/generated/index.ts`.

## What the agent sees

The agent runs in a container with the project mounted (read-only unless a step declares `writes`), the `context` paths read-only, its own session and a handoff note from the earlier steps. orquesta tells it where it may write, which files to leave behind and, in a review, what a finding must contain. The prompts are in English and ask the agent to answer in the language you write in.

## Environment variables

| Variable | Meaning |
|---|---|
| `ORQUESTA_HOME` | The installation's home: credentials, token, logs |
| `ORQUESTA_LOCAL` | `1` runs each command in its own process, with no server |
| `ORQUESTA_PARALLEL` | How many agents of a fan-out run at once |
| `ORQUESTA_MAX_TOOLS` | Tool-call limit per step; `0` turns it off |
| `ORQUESTA_REQUIRE_TOKEN` | Require the API token even on loopback |
| `ORQUESTA_METER_<PROVIDER>`, `ORQUESTA_CURL` | Where the usage meter forwards to, and the `curl` it runs (used by tests) |
| `UPDATE_TS_CONTRACT=1` | Regenerates `ui/src/api/generated/index.ts` (`cargo test -p orquesta-http --test ts_contract`) |
| `UPDATE_ERROR_TABLE=1` | Regenerates `crates/orquesta/tests/error_table.txt` |
