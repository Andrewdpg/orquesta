#!/bin/sh
# Builds the UI and installs the `orquesta` binary with cargo. Run it from the repository root.
set -eu

need() { command -v "$1" >/dev/null 2>&1 || { echo "error: '$1' is required but was not found: $2" >&2; exit 1; }; }

need docker "https://docs.docker.com/engine/install/ (it must work without sudo)"
need cargo "https://rustup.rs (Rust 1.89 or later)"
need npm "Node 22 or later, https://nodejs.org"

[ -f crates/orquesta/Cargo.toml ] || { echo "error: run ./install.sh from the repository root" >&2; exit 1; }

docker info >/dev/null 2>&1 || echo "warning: 'docker info' failed; orquesta needs a running Docker to launch agents" >&2

npm ci --prefix ui
npm run build --prefix ui
cargo install --path crates/orquesta --locked

echo
echo "Installed. Make sure \$HOME/.cargo/bin is in your PATH, then try: orquesta --help"
