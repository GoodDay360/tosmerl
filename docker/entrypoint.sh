#!/bin/sh
set -eu

port="${SERVER_PORT:-8080}"
website="${PUBLIC_URL:-${FRONTEND_URL:-http://localhost:${port}}}"
website="${website%/}"

echo "============================================================"
echo " TosMerl is starting"
echo " Website:      ${website}"
echo " Health check: ${website}/health"
if [ -n "${ADMIN_USER:-}" ] && [ -n "${ADMIN_PASSWORD:-}" ]; then
  echo " Admin login:  ${ADMIN_USER} / ${ADMIN_PASSWORD}"
  echo "               (bootstrap credentials; change the password in the app)"
fi
if [ "${SIMKL_CLIENT_ID:-}" = "tosmerl-docker-demo" ] || [ -z "${SIMKL_CLIENT_ID:-}" ]; then
  echo " SIMKL_CLIENT_ID: using demo default; set a real Simkl V1 client ID to load catalog metadata."
fi
echo "============================================================"

exec /app/tosmerl-server "$@"
