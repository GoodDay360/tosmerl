#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="${1:-both}"

case "$TARGET" in
  both)     FOLDERS=(frontend backend) ;;
  backend)  FOLDERS=(backend) ;;
  frontend) FOLDERS=(frontend) ;;
  *)
    echo "usage: $0 [both|backend|frontend]" >&2
    exit 2
    ;;
esac

failed=0
for folder in "${FOLDERS[@]}"; do
  template="$REPO_ROOT/$folder/.env.example"
  destination="$REPO_ROOT/$folder/.env"

  if [[ ! -f "$template" ]]; then
    echo "error: missing template $template" >&2
    failed=1
    continue
  fi
  if [[ -e "$destination" ]]; then
    echo "kept $destination"
    continue
  fi

  cp "$template" "$destination"
  if [[ "$folder" == "backend" ]]; then
    chmod 600 "$destination"
  else
    chmod 644 "$destination"
  fi
  echo "created $destination"
done

exit "$failed"
