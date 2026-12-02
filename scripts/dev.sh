#!/usr/bin/env bash
# Runner terpadu backend + frontend untuk broksum-rs (offline-safe).
#
# Penggunaan:
#   ./scripts/dev.sh up [--demo] [--release] [--mode auto|3b|3a] [--port 8080]
#   ./scripts/dev.sh dev [--demo] [--release] [--mode auto|3b|3a] [--port 8080]
#   ./scripts/dev.sh demo [--release] [--mode auto|3b|3a] [--port 8080] [--host 127.0.0.1] [--reseed] [--rebuild]
#   ./scripts/dev.sh check
#
# Alias singkat: `./scripts/up` (atau `up` jika direnv/.envrc aktif).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)"
cd "$ROOT_DIR"

USE_RELEASE=false
BIN_PATH="$ROOT_DIR/target/debug/broksum-rs"
API_PID=""

set_profile() {
  if [ "$USE_RELEASE" = "true" ]; then
    BIN_PATH="$ROOT_DIR/target/release/broksum-rs"
  else
    BIN_PATH="$ROOT_DIR/target/debug/broksum-rs"
  fi
}

cleanup() {
  local pid="${API_PID:-}"
  API_PID=""
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
}

print_help() {
  cat <<'EOF'
broksum-rs — Runner Terpadu Backend & Frontend

Penggunaan:
  scripts/dev.sh up   [--demo] [--release] [--mode auto|3b|3a] [--port 8080]
  scripts/dev.sh dev  [--demo] [--release] [--mode auto|3b|3a] [--port 8080]
  scripts/dev.sh demo [--release] [--mode auto|3b|3a] [--port 8080] [--host 127.0.0.1] [--reseed] [--rebuild]
  scripts/dev.sh check

Subcommand:
  up, dev   Menyalakan backend (`broksum-rs serve`) + Vite HMR (`http://localhost:5173`).
            Otomatis memakai `demo_data/` jika `--demo` diberikan atau `warehouse/idx_dw.duckdb` belum ada.
  demo      Menyiapkan `demo_data/` + build produksi `web/dist` lalu menyajikan 1 port via `broksum-rs serve`.
  check     Menjalankan seluruh test Rust (`./scripts/cargo.sh test`), Vitest, dan build TypeScript/Vite.

Opsi Umum:
  --release Gunakan binary `target/release/broksum-rs` (default: `target/debug/broksum-rs`).

Alias singkat:
  ./scripts/up [opsi]   (atau cukup `up [opsi]` saat PATH_add scripts dari .envrc aktif)
EOF
}

ensure_backend_bin() {
  local force="${1:-false}"
  set_profile
  if [ "$force" = "true" ] || [ ! -x "$BIN_PATH" ]; then
    if [ "$USE_RELEASE" = "true" ]; then
      echo "==> Membangun binary backend release via scripts/cargo.sh build --release --all-targets..."
      ./scripts/cargo.sh build --release --all-targets
    else
      echo "==> Membangun binary backend via scripts/cargo.sh build --all-targets..."
      ./scripts/cargo.sh build --all-targets
    fi
  fi
}

ensure_demo_data() {
  local force="${1:-false}"
  if [ "$force" = "true" ] || [ ! -f "$ROOT_DIR/demo_data/idx_dw.duckdb" ]; then
    echo "==> Menyiapkan bundle demo offline di demo_data/ (0 kuota API)..."
    "$BIN_PATH" seed-demo --out-dir demo_data
  fi
}

ensure_web_deps() {
  if [ ! -d "$ROOT_DIR/web/node_modules" ]; then
    echo "==> Memasang dependensi frontend (web/node_modules)..."
    npm --prefix web install
  fi
}

ensure_web_dist() {
  local force="${1:-false}"
  ensure_web_deps
  if [ "$force" = "true" ] || [ ! -f "$ROOT_DIR/web/dist/index.html" ]; then
    echo "==> Membangun aset SPA produksi di web/dist/..."
    npm --prefix web run build
  fi
}

cmd_up() {
  local use_demo=false
  local mode="auto"
  local port="8080"

  while [ $# -gt 0 ]; do
    case "$1" in
      --demo) use_demo=true; shift ;;
      --release) USE_RELEASE=true; shift ;;
      --mode) mode="${2:?--mode butuh nilai}"; shift 2 ;;
      --port) port="${2:?--port butuh nilai}"; shift 2 ;;
      -h|--help) print_help; exit 0 ;;
      *) echo "Opsi tidak dikenal untuk up/dev: $1" >&2; exit 2 ;;
    esac
  done

  ensure_backend_bin false
  ensure_web_deps

  local serve_args=(serve --host 127.0.0.1 --port "$port" --mode "$mode")
  if [ "$use_demo" = "true" ] || [ ! -f "$ROOT_DIR/warehouse/idx_dw.duckdb" ]; then
    ensure_demo_data false
    serve_args+=(--db demo_data/idx_dw.duckdb --warehouse-dir demo_data --staging-dir demo_data/staging)
    echo "==> Sumber data: demo_data/ (offline)"
  else
    echo "==> Sumber data: warehouse/ (lokal)"
  fi

  trap cleanup EXIT
  trap 'cleanup; exit 130' INT
  trap 'cleanup; exit 143' TERM

  echo "==> Menyalakan API backend di http://127.0.0.1:$port ..."
  "$BIN_PATH" "${serve_args[@]}" &
  API_PID=$!

  sleep 0.5
  if ! kill -0 "$API_PID" 2>/dev/null; then
    echo "Backend broksum-rs serve gagal menyala." >&2
    exit 1
  fi

  echo "==> Menyalakan Vite dev server (proxy /api -> http://127.0.0.1:$port)..."
  VITE_API_TARGET="http://127.0.0.1:$port" npm --prefix web run dev
}

cmd_demo() {
  local mode="auto"
  local port="8080"
  local host="127.0.0.1"
  local reseed=false
  local rebuild=false

  while [ $# -gt 0 ]; do
    case "$1" in
      --release) USE_RELEASE=true; shift ;;
      --mode) mode="${2:?--mode butuh nilai}"; shift 2 ;;
      --port) port="${2:?--port butuh nilai}"; shift 2 ;;
      --host) host="${2:?--host butuh nilai}"; shift 2 ;;
      --reseed) reseed=true; shift ;;
      --rebuild) rebuild=true; shift ;;
      -h|--help) print_help; exit 0 ;;
      *) echo "Opsi tidak dikenal untuk demo: $1" >&2; exit 2 ;;
    esac
  done

  ensure_backend_bin "$rebuild"
  ensure_demo_data "$reseed"
  ensure_web_dist "$rebuild"

  echo "==> Menjalankan demo dashboard satu-port di http://$host:$port (mode: $mode)..."
  exec "$BIN_PATH" serve \
    --host "$host" \
    --port "$port" \
    --mode "$mode" \
    --db demo_data/idx_dw.duckdb \
    --warehouse-dir demo_data \
    --staging-dir demo_data/staging \
    --static-dir ./web/dist
}

cmd_check() {
  echo "==> [1/3] Menjalankan test suite Rust (./scripts/cargo.sh test)..."
  ./scripts/cargo.sh test
  ensure_web_deps
  echo "==> [2/3] Menjalankan test suite Frontend (Vitest)..."
  npm --prefix web test -- --run
  echo "==> [3/3] Memverifikasi build produksi Frontend (tsc -b && vite build)..."
  npm --prefix web run build
  echo "==> Seluruh verifikasi lulus."
}

case "${1:-help}" in
  up|dev)
    shift
    cmd_up "$@"
    ;;
  demo)
    shift
    cmd_demo "$@"
    ;;
  check)
    shift
    cmd_check "$@"
    ;;
  -h|--help|help)
    print_help
    ;;
  *)
    echo "Subcommand tidak dikenal: $1" >&2
    print_help >&2
    exit 2
    ;;
esac
