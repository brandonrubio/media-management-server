#!/usr/bin/env bash
# Run any command inside the dev container image, without VS Code.
# Nothing Rust-related is installed on the host.
#
#   scripts/dev.sh cargo test
#   scripts/dev.sh cargo clippy --all-targets
#   scripts/dev.sh cargo run            # serves http://localhost:8080
#   PORT=9000 scripts/dev.sh cargo run  # different host port
set -euo pipefail
cd "$(dirname "$0")/.."

image=media-management-server-dev
registry=media-mgmt-cargo-registry
uid="$(id -u)"
gid="$(id -g)"

docker build --quiet --tag "$image" .devcontainer >/dev/null
if ! docker volume inspect "$registry" >/dev/null 2>&1; then
  docker volume create "$registry" >/dev/null
  docker run --rm --user root -v "$registry":/usr/local/cargo/registry "$image" \
    chown -R "$uid:$gid" /usr/local/cargo/registry
fi

args=(--rm --init --user "$uid:$gid" -e HOME=/tmp
  -v "$PWD":/workspace -w /workspace
  -v "$registry":/usr/local/cargo/registry
  -e MEDIA_DATA_DIR=/workspace/data)
[[ -t 0 ]] && args+=(-it)
if [[ "${1:-}" == "cargo" && "${2:-}" == "run" ]]; then
  # Share the host's network instead of publishing a port: the server binds
  # straight to localhost, so it works even where host-to-container traffic
  # on Docker's bridge network is blocked (e.g. by firewall rules).
  args+=(--network host -e "MEDIA_BIND=127.0.0.1:${PORT:-8080}")
fi

exec docker run "${args[@]}" "$image" "$@"
