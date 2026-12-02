# Development image: Rust toolchain + SQLite CLI for inspecting the database.
# Nothing is installed on the host; all cargo/rustc usage happens in here.
FROM mcr.microsoft.com/devcontainers/rust:1-bookworm

RUN apt-get update \
    && export DEBIAN_FRONTEND=noninteractive \
    && apt-get install -y --no-install-recommends sqlite3 \
    && rm -rf /var/lib/apt/lists/*
