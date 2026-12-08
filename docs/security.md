# Security model and known limitations

orquesta is meant for one person running agents on their own machine, or on a server they control. It is not a multi-tenant sandbox.

## What the container isolates

Every agent step runs in a Docker container, as your user. The container gets the project, mounted read-only unless the step declares `writes`, and `.git` and `.orquesta` are always read-only. It does not get your home directory, your other projects or the Docker socket. A review writes to a folder that orquesta owns, not to your tree.

A step with no `writes` works on a copy of the project, and what it changes reaches your tree only as a diff that the host builds and validates itself: links that point outside the project, submodules and unusual file modes are rejected, and `git apply` refuses to write through a link. The folders a step lists in `writes`, and the baseline checks, are mounted read-write directly on your tree, so those are not filtered. A per-project volume mounted at `/home/agente` keeps the agent's own state between runs.

## What the host runs

- The orquesta process and `docker`.
- `git`, on the project's main repository only, with hooks, filters and fsmonitor turned off. The snapshot's git directory sits outside the tree the agent can write.
- The project's `.orquesta/Dockerfile` (at build time) and `services.yaml`, both with network access. orquesta runs only the version you accepted, with `orquesta prepare accept --yes` or on the preparation page. The build context, `.orquesta/image/`, is accepted too, as a list of file hashes, so changing any file in it needs a new acceptance.

## Known limitations

- Network and privileges: The container uses Docker's default network (or the project's services network) and has no resource limits, no `--cap-drop` and no `no-new-privileges`. An agent can reach the internet and can use the credential of its own harness, so a prompt-injected agent could send that credential somewhere. Use accounts and keys that you can revoke.
- Context is readable: Paths given with `--context`, or as workspace or project context, are readable by an agent that has internet access.
- agy credentials: The containers of all projects share one agy credentials folder, with read and write access, and a run can overwrite it. Giving each run its own copy of the token is under consideration.
- Repositories you did not write: Treat them as untrusted input. Read `.orquesta/` before accepting its Dockerfile, services or build context.
- No independent audit: Nobody outside the project has reviewed the code.

## Remote mode

When the server listens on a non-loopback address, every API route needs the token in `~/.local/share/orquesta/api-token`. The server has no TLS; put a reverse proxy in front.

To report a vulnerability, see [SECURITY.md](../SECURITY.md).
