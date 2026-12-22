#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BACKEND_DIR="$REPO_ROOT/backend"
FRONTEND_DIR="$REPO_ROOT/frontend"

command -v cargo >/dev/null 2>&1 || { echo "error: cargo was not found on PATH" >&2; exit 1; }
command -v npm >/dev/null 2>&1 || { echo "error: npm was not found on PATH (Node.js 22.12 or newer is required)" >&2; exit 1; }
[[ -f "$FRONTEND_DIR/.env" ]] || { echo "error: missing frontend/.env; run scripts/setup-env.sh first" >&2; exit 1; }

(
  cd "$FRONTEND_DIR"
  npm ci
  npm run build
  npm run verify:dist
)

(
  cd "$BACKEND_DIR"
  SQLX_OFFLINE=true cargo build --release --locked
)

BACKEND_BINARY="$BACKEND_DIR/target/release/tosmerl-server"
FRONTEND_INDEX="$FRONTEND_DIR/dist/index.html"
[[ -x "$BACKEND_BINARY" ]] || { echo "error: build finished but $BACKEND_BINARY is missing or not executable" >&2; exit 1; }
[[ -f "$FRONTEND_INDEX" ]] || { echo "error: build finished but $FRONTEND_INDEX is missing" >&2; exit 1; }
VERSION_OUTPUT="$("$BACKEND_BINARY" --version)" || { echo "error: built backend failed --version" >&2; exit 1; }
[[ -n "$VERSION_OUTPUT" ]] || { echo "error: built backend returned no version" >&2; exit 1; }

echo "Built backend: $BACKEND_BINARY ($VERSION_OUTPUT)"
echo "Built frontend: $FRONTEND_DIR/dist"
