# Environment reference

TosMerl reads two independent env files from its two folders. There is no root `.env`, and neither
folder reads the other's file.

| File | Visibility | Template | Tracked? |
|---|---|---|---|
| `frontend/.env` | Public in the browser | `frontend/.env.example` | No (ignored) |
| `backend/.env` | Private server config | `backend/.env.example` | No (ignored) |

`scripts/setup-env.sh` and `scripts/setup-env.ps1` copy each template to `.env` only when the
destination is missing. Templates contain placeholders and safe defaults only. Never copy a real
Simkl client ID, admin password, database password, session, or API token into a template,
document, test, screenshot, log, or commit.

## Modes

- `full` (default): website API, Simkl catalog, providers, admin dashboard, and external API.
- `sync-only`: only `GET /health` and `/api/v1/*`; it requires `PUBLIC_API_ENABLED=true`, does not
  read Simkl or admin settings, and never calls Simkl.

`--mode full|sync-only` overrides `SERVER_MODE`; `SERVER_MODE` overrides the default `full`.
Variables marked full-only are ignored in `sync-only`. Management commands read database settings
(and `PUBLIC_API_ENABLED` for token creation) only; `tosmerl-server openapi` needs no config or
database.

## Frontend: `frontend/.env`

`VITE_API_BASE_URL` is the only frontend setting. It is public in the browser. Never add secrets,
database settings, Simkl credentials, or admin credentials here.

| Variable | Required | Default in template | Validation / behavior |
|---|---|---|---|
| `VITE_API_BASE_URL` | No | `http://localhost:8080/api` | Public API base URL the browser calls directly. With no value the frontend falls back to `/api`. No Vite proxy is used. The template value is for local Vite development only; before a production build set the production API URL (for example `https://app.example.com/api`, or relative `/api` when the backend serves the built HTML same-origin) and rebuild. |

Runtime provider metadata comes from the backend (the installed provider catalog), so provider
updates do not require rebuilding the frontend.

## Backend: common settings (full + sync-only)

Template placeholders: `DATABASE_PASSWORD=CHANGE_ME_DATABASE_PASSWORD`.

| Variable | Required | Default | Validation / behavior |
|---|---|---|---|
| `APP_ENV` | No | `development` | `development` or `production`. Production enables Secure cookies (also enabled when `FRONTEND_URL` is HTTPS), HSTS with an HTTPS frontend origin, and stricter config checks. |
| `SERVER_MODE` | No | `full` | `full` or `sync-only`. `--mode` wins over this value. Invalid values exit with code 2 and list valid modes. |
| `SERVER_HOST` | Yes | — | Host name or IP literal to bind; no whitespace. Template uses `127.0.0.1`. |
| `SERVER_PORT` | Yes | — | Integer `1..65535`. Template uses `8080`. |
| `PUBLIC_API_ENABLED` | No | `true` | Strict `true`/`false`. `sync-only` refuses to start when `false`. In `full`, `false` unmounts `/api/v1` (returns 404) and blocks creating new tokens. |
| `DATABASE_HOST` | Yes | — | PostgreSQL host. |
| `DATABASE_PORT` | Yes | — | Integer `1..65535`. |
| `DATABASE_NAME` | Yes | — | PostgreSQL database name. |
| `DATABASE_USER` | Yes | — | PostgreSQL login role. |
| `DATABASE_PASSWORD` | Yes | — | PostgreSQL password. Passed field-by-field to SQLx, never joined into a URL by the app. `@`, `#`, `:` and spaces are supported. Never log it. |
| `DATABASE_SSL_MODE` | No | `prefer` | `disable`, `prefer`, `require`, `verify-ca`, or `verify-full`. |
| `DATABASE_MAX_CONNECTIONS` | No | `10` | Integer `1..200` for the PostgreSQL pool. |
| `PUBLIC_API_CORS_ORIGINS` | No | empty | Comma-separated exact origins allowed to call `/api/v1` from a browser. Empty means no cross-origin browser access. Rejects `*`, paths, queries, fragments, and non-localhost HTTP origins. |
| `API_READ_LIMIT_PER_MINUTE` | No | `60` | Integer `1..10000`. Applied independently per token and per user to reads. |
| `API_WRITE_LIMIT_PER_MINUTE` | No | `20` | Integer `1..10000`. Applied independently per token and per user to writes. |
| `API_FAILED_AUTH_LIMIT_PER_MINUTE` | No | `20` | Integer `1..10000`. Failed external token attempts per client IP. |
| `TRUSTED_PROXIES` | No | empty | Comma-separated IPv4/IPv6 CIDRs. Forwarding headers are honored only when the direct peer is in this list; the right-most untrusted forwarded address is used. |

## Backend: full-mode settings

These settings are ignored in `sync-only`. Full-mode template placeholders:
`SIMKL_CLIENT_ID=INSERT_PLACEHOLDER` and `ADMIN_PASSWORD=CHANGE_ME_ADMIN_PASSWORD`.

### Website origin and static frontend

| Variable | Required | Default | Validation / behavior |
|---|---|---|---|
| `FRONTEND_URL` | Yes in `full` | — | Exact website origin (`scheme://host[:port]`). Rejects `*`, paths, queries, fragments, userinfo, trailing slash, and plain HTTP except localhost (`localhost`, `127.0.0.1`, `[::1]`). Used for exact CORS and mutation `Origin` checks and for Secure-cookie/HSTS decisions. |
| `FRONTEND_DIST` | No | `../frontend/dist` in template | Used only in full mode with `APP_ENV=production`. Relative paths resolve from the backend working directory. If non-empty it must be a directory containing a readable `index.html`. Ignored in development and `sync-only`. Empty means the frontend is hosted elsewhere. |
| `PROVIDER_DATA_URL` | No | repository `providers.json` raw URL | HTTPS URL of the versioned provider catalog JSON (`version` + `providers`). The backend checks this URL for updates (5-minute cache), shows the status in Admin -> Providers, checks every 15 minutes and installs a newer version automatically by default. Admins can turn off **Auto sync updates** in Admin -> Providers and install updates manually with **Sync update**. Syncing updates provider definitions and CSP origins without rebuilding, preserves admin edits, clears custom provider ID type overrides back to the catalog defaults, adds new providers enabled automatically with a derived rights source, and skips providers deleted by an admin. Empty uses the catalog published in this repository. |

### Simkl client, cache and rate limits

`SIMKL_CLIENT_ID` is required in full mode and must not be a template placeholder. It stays only in
`backend/.env`, is sent only by the backend to Simkl, and is never returned by an API or sent to the
browser.

| Variable | Required | Default | Validation / behavior |
|---|---|---|---|
| `SIMKL_CLIENT_ID` | Yes in `full` | — | Non-empty Simkl V1-style client ID; placeholder values are rejected. |
| `SIMKL_MAX_REQUESTS_PER_SECOND` | No | `5` | Integer `1..10`; shared process-wide GET rate limit. |
| `SIMKL_CACHE_MEMORY_MB` | No | `64` | Integer `1..4096`; in-memory cache budget. |
| `SIMKL_CACHE_MAX_ROWS` | No | `50000` | Integer `1..10000000`; PostgreSQL `simkl_cache` row cap. |
| `SIMKL_TRENDING_TTL_SECONDS` | No | `3600` | Positive integer; trending cache freshness. |
| `SIMKL_SEARCH_TTL_SECONDS` | No | `21600` | Positive integer; search result cache freshness. |
| `SIMKL_DETAIL_ACTIVE_TTL_SECONDS` | No | `21600` | Positive integer; airing/upcoming/unreleased details and episodes freshness. |
| `SIMKL_DETAIL_FINISHED_TTL_SECONDS` | No | `86400` | Positive integer; finished/released details and episodes freshness. |
| `SIMKL_EXTERNAL_ID_TTL_SECONDS` | No | `604800` | Positive integer; external-ID to Simkl-ID lookups. |
| `SIMKL_NOT_FOUND_TTL_SECONDS` | No | `1800` | Positive integer; negative (not found) cache freshness. |
| `SIMKL_STALE_MAX_SECONDS` | No | `604800` | Positive integer; maximum age served stale during Simkl outage/rate limit. |
| `SIMKL_AIRING_MAX_FRESH_SECONDS` | No | `1800` | Positive integer. Intentionally caps active airing detail/episode freshness to surface new seasons/episodes quickly. Set to `21600` for the nominal 6-hour upper bound. |
| `SIMKL_NEXT_AIR_GRACE_SECONDS` | No | `900` | Integer `0..86400`; wait after a scheduled air time before refreshing next-air details. |
| `SIMKL_BASE_URL` | No | `https://api.simkl.com` | Exact origin for Simkl API calls; override only for controlled test servers. |
| `SIMKL_DATA_BASE_URL` | No | `https://data.simkl.in` | Exact origin for Simkl trending data files; override only for controlled test servers. |

### Admin bootstrap and login throttling

| Variable | Required | Default | Validation / behavior |
|---|---|---|---|
| `ADMIN_USER` | Conditional in `full` | — | Required only when the database has no admin. Must be 3..32 characters of `[A-Za-z0-9_.-]`. Existing admins are never overwritten or promoted. |
| `ADMIN_PASSWORD` | Conditional in `full` | — | Required only when bootstrapping the first admin. 8..128 characters and must not equal the username. Production refuses template placeholders and documented demo values even if an admin already exists. Never log it. |
| `LOGIN_MAX_FAILED_ATTEMPTS` | No | `10` | Integer `1..1000`; failures per IP and per normalized username within the login window. |
| `LOGIN_WINDOW_SECONDS` | No | `900` | Integer `60..86400`; login limiter window. |

## Deliberately not an env setting

`DATABASE_URL` is not part of either template. The app builds SQLx connection options from the
separate `DATABASE_*` values. The development scripts construct a temporary URL-encoded
`DATABASE_URL` only in their child process environment; release builds use `SQLX_OFFLINE=true` and
do not need `DATABASE_URL`. Never add `DATABASE_URL` to `.env`.

When a setting is added, update its folder template (`frontend/.env.example` or
`backend/.env.example`), this reference, and the matching setup guide.
