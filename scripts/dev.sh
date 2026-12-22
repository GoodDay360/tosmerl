#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BACKEND_DIR="$REPO_ROOT/backend"
FRONTEND_DIR="$REPO_ROOT/frontend"
BACKEND_ENV="$BACKEND_DIR/.env"
FRONTEND_ENV="$FRONTEND_DIR/.env"

die() {
  echo "error: $*" >&2
  exit 1
}

urlencode() {
  local LC_ALL=C
  local input="$1"
  local out=""
  local i ch hex
  for ((i = 0; i < ${#input}; i++)); do
    ch="${input:i:1}"
    case "$ch" in
      [a-zA-Z0-9._~-]) out+="$ch" ;;
      *)
        printf -v hex '%%%02X' "'$ch"
        out+="$hex"
        ;;
    esac
  done
  printf '%s' "$out"
}

trim() {
  local value="$1"
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  printf '%s' "$value"
}

parse_backend_env() {
  local file="$1"
  local line trimmed key raw value closed i ch next builder
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%$'\r'}"
    trimmed="$(trim "$line")"
    [[ -z "$trimmed" || "$trimmed" == \#* ]] && continue
    [[ "$trimmed" == *=* ]] || continue
    key="$(trim "${trimmed%%=*}")"
    raw="$(trim "${trimmed#*=}")"

    if [[ "$raw" == \"* ]]; then
      builder=""
      closed=0
      i=1
      while (( i < ${#raw} )); do
        ch="${raw:i:1}"
        if [[ "$ch" == '\' && $((i + 1)) -lt ${#raw} ]]; then
          next="${raw:i+1:1}"
          case "$next" in
            n) builder+=$'\n' ;;
            r) builder+=$'\r' ;;
            t) builder+=$'\t' ;;
            '"') builder+='"' ;;
            '\') builder+='\' ;;
            *) builder+="$next" ;;
          esac
          i=$((i + 2))
          continue
        fi
        if [[ "$ch" == '"' ]]; then
          closed=1
          break
        fi
        builder+="$ch"
        i=$((i + 1))
      done
      (( closed == 1 )) || die "unterminated double-quoted value for $key in $file"
      value="$builder"
    elif [[ "$raw" == \'* ]]; then
      if [[ ! "$raw" =~ ^\'([^\']*)\' ]]; then
        die "unterminated single-quoted value for $key in $file"
      fi
      value="${BASH_REMATCH[1]}"
    else
      value="$raw"
      if [[ "$value" =~ ^(.*[^[:space:]])[[:space:]]+#.*$ ]]; then
        value="${BASH_REMATCH[1]}"
      fi
    fi

    case "$key" in
      DATABASE_HOST) DB_HOST="$value" ;;
      DATABASE_PORT) DB_PORT="$value" ;;
      DATABASE_NAME) DB_NAME="$value" ;;
      DATABASE_USER) DB_USER="$value" ;;
      DATABASE_PASSWORD) DB_PASSWORD="$value" ;;
      DATABASE_SSL_MODE) DB_SSL_MODE="$value" ;;
    esac
  done < "$file"
}

[[ -f "$BACKEND_ENV" ]] || die "missing $BACKEND_ENV; run scripts/setup-env.sh first"
[[ -f "$FRONTEND_ENV" ]] || die "missing $FRONTEND_ENV; run scripts/setup-env.sh first"
[[ -d "$FRONTEND_DIR/node_modules" ]] || die "missing frontend/node_modules; run 'npm ci' in frontend first"
command -v cargo >/dev/null 2>&1 || die "cargo was not found on PATH"
command -v npm >/dev/null 2>&1 || die "npm was not found on PATH (Node.js 22.12 or newer is required)"

DB_HOST=""
DB_PORT=""
DB_NAME=""
DB_USER=""
DB_PASSWORD=""
DB_SSL_MODE="prefer"
parse_backend_env "$BACKEND_ENV"

[[ -n "$DB_HOST" ]] || die "missing DATABASE_HOST in $BACKEND_ENV"
[[ -n "$DB_PORT" ]] || die "missing DATABASE_PORT in $BACKEND_ENV"
[[ -n "$DB_NAME" ]] || die "missing DATABASE_NAME in $BACKEND_ENV"
[[ -n "$DB_USER" ]] || die "missing DATABASE_USER in $BACKEND_ENV"
[[ -n "$DB_PASSWORD" ]] || die "missing DATABASE_PASSWORD in $BACKEND_ENV"
[[ "$DB_PORT" =~ ^[0-9]+$ ]] && (( DB_PORT >= 1 && DB_PORT <= 65535 )) || die "DATABASE_PORT must be 1..65535"
[[ -n "$DB_SSL_MODE" ]] || DB_SSL_MODE="prefer"
case "$DB_SSL_MODE" in
  disable|prefer|require|verify-ca|verify-full) ;;
  *) die "DATABASE_SSL_MODE must be disable, prefer, require, verify-ca or verify-full" ;;
esac

HOST_FOR_URL="$DB_HOST"
if [[ "$HOST_FOR_URL" == *:* && "$HOST_FOR_URL" != \[* ]]; then
  HOST_FOR_URL="[$HOST_FOR_URL]"
fi

DATABASE_URL="postgres://$(urlencode "$DB_USER"):$(urlencode "$DB_PASSWORD")@${HOST_FOR_URL}:${DB_PORT}/$(urlencode "$DB_NAME")?sslmode=$(urlencode "$DB_SSL_MODE")"

backend_pid=""
frontend_pid=""

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  if [[ -n "$backend_pid" ]]; then
    kill "$backend_pid" 2>/dev/null || true
  fi
  if [[ -n "$frontend_pid" ]]; then
    kill "$frontend_pid" 2>/dev/null || true
  fi
  wait 2>/dev/null || true
  exit "$status"
}
trap cleanup EXIT INT TERM

echo "Starting TosMerl development servers (backend cargo run + frontend npm run dev)."
echo "Built a temporary DATABASE_URL from backend/.env for child processes only; nothing was written to .env."

(
  cd "$BACKEND_DIR"
  exec env DATABASE_URL="$DATABASE_URL" cargo run
) &
backend_pid=$!

(
  cd "$FRONTEND_DIR"
  exec npm run dev
) &
frontend_pid=$!

echo "Backend PID $backend_pid; frontend PID $frontend_pid. Press Ctrl+C to stop both."
wait -n "$backend_pid" "$frontend_pid"
