#!/usr/bin/env bash
# Serialized, cache-safe cargo runner for this workspace.
#
# Usage:  scripts/cargo.sh test [args]
#         scripts/cargo.sh build --all-targets
#
# Why this exists: `cargo` was built with the `duckdb` crate's `bundled`
# feature, so libduckdb-sys compiles DuckDB's C++ sources (~20 min) once per
# *unit hash*. In this environment `cargo check`, `cargo build --bin` and
# `cargo run` resolve to DIFFERENT unit hashes than `cargo build --all-targets`
# / `cargo test`, which silently triggers that full C++ rebuild again.
# Only `cargo build --all-targets` and `cargo test` reuse the warm cache, and
# `--all-targets` also produces `target/debug/broksum-rs`, so the binary can be
# executed directly without `cargo run`.
set -u

cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." || exit 1

# The box has limited RAM: parallel rustc/linker jobs have hit the kernel OOM
# killer while DuckDB test binaries were resident. Default to single-job builds.
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}"

mkdir -p target

case "${1:-}" in
  check)
    echo "cargo check is disabled here (it rebuilds DuckDB C++ from scratch)." >&2
    echo "Use: scripts/cargo.sh build --all-targets" >&2
    exit 64
    ;;
  run)
    echo "cargo run is disabled here (it rebuilds DuckDB C++ from scratch)." >&2
    echo "Use: scripts/cargo.sh build --all-targets && target/debug/broksum-rs <args>" >&2
    exit 64
    ;;
esac

for arg in "$@"; do
  if [ "$arg" = "--bin" ] || [ "$arg" = "--bins" ]; then
    echo "Refusing '$arg': only 'build --all-targets' or 'test' reuse the warm build cache." >&2
    exit 64
  fi
done

exec flock -w 3600 target/.cargo-serial cargo "$@"
