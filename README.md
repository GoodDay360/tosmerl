# TosMerl

**TosMerl** is a self-hosted movie, TV and anime web app. It uses Simkl for
catalog metadata, links out to licensed/direct embed providers for playback, and keeps each user's
favorites, categories and watch progress in PostgreSQL. TosMerl stores no video files and does not
proxy or rehost posters.

![TosMerl sign-in page from the live deployment](docs/screenshots/home.png)

## Stack

- Frontend: SolidJS, TypeScript, Vite, Kobalte, Tailwind CSS, @solidjs/router, AOS,
  Animate.css, vite-plugin-webfont-dl, plus an installable PWA shell (web app manifest and a
  precaching service worker generated at build time)
- Backend: Rust, Axum, SQLx, clap, REST API
- Database: PostgreSQL
- Playback: provider embeds, plus a simple HTML video player for the personal library

Stable versions are pinned in `backend/Cargo.lock` and `frontend/package-lock.json`. Prerequisites are
Rust stable, Node.js 22.12 or newer with npm, and PostgreSQL 15 or newer. No Dockerfiles or Compose
setup are included; local setup, scripts and tests use a native PostgreSQL server, and CI installs
PostgreSQL natively for its jobs.

## Repository layout

```text
/frontend    SolidJS app, TypeScript, its own package.json and .env.example
/backend     Rust server, migrations, .sqlx, its own .env.example
/docs        Setup guides, environment reference, external API guide, OpenAPI 3.1 file, screenshots
/scripts     PowerShell and Bash setup/dev/build scripts
/.github     CI workflow
providers.json  Versioned runtime provider catalog (admin-synced)
README.md, CONTRIBUTING.md, SECURITY.md, LICENSE
```

`/frontend` and `/backend` never import source files from each other. The backend can be built and
run in `sync-only` mode with `/frontend` deleted or absent. The frontend settings are public in the
browser; never put secrets in `frontend/.env`.

## Quickstart

Complete prerequisites and exact checks are in [docs/SETUP-WINDOWS.md](docs/SETUP-WINDOWS.md) and
[docs/SETUP-LINUX.md](docs/SETUP-LINUX.md). Windows is the first-class guide; Linux follows the same
steps with native packages.

### Windows (PowerShell 7)

1. From the repository root, copy the env templates without overwriting existing files:

   ```powershell
   pwsh -File .\scripts\setup-env.ps1
   ```

   Edit `backend\.env` with your local PostgreSQL password, Simkl V1 `SIMKL_CLIENT_ID`, and
   `ADMIN_USER`/`ADMIN_PASSWORD`. `frontend\.env` contains only `VITE_API_BASE_URL`. See
   [docs/SETUP-WINDOWS.md](docs/SETUP-WINDOWS.md) for creating the `tosmerl` role and database,
   exact values, and checks.
2. Install frontend dependencies and run both servers in development:

   ```powershell
   cd frontend
   npm ci
   cd ..
   pwsh -File .\scripts\dev.ps1
   ```

   The backend starts on `http://127.0.0.1:8080`; the frontend dev server starts on the URL in
   `FRONTEND_URL` (`http://localhost:5173`). `dev.ps1` builds a temporary `DATABASE_URL` in its child
   process from `backend\.env` and never writes `DATABASE_URL` into `.env`.

### Linux (Bash)

```bash
bash scripts/setup-env.sh
# edit backend/.env and frontend/.env as described in docs/SETUP-LINUX.md
(cd frontend && npm ci)
bash scripts/dev.sh
```

Production builds are built with `scripts/build-release.ps1` (Windows) or
`scripts/build-release.sh` (Linux). The built backend binary is `backend/target/release/tosmerl-server`
(`.exe` on Windows), and the built frontend is `frontend/dist`. In full mode production, set
`FRONTEND_DIST` to the built frontend path (for example `../frontend/dist`) and `FRONTEND_URL` to the
public website origin.

Before building for production, set `frontend/.env` `VITE_API_BASE_URL` to the production API URL:
use `https://app.example.com/api` when the API is served at the same origin as the website, or the
relative `/api` when the backend serves the built HTML itself on that origin. The development value
`http://localhost:8080/api` is only for the local Vite server; rebuild the frontend after changing it.

### Docker all-in-one stack

The repository includes a multi-stage `Dockerfile` that builds the frontend and backend into one
image, plus `docker-compose.yml` with PostgreSQL. One command starts the whole app; no separate
frontend build, `.env` files, or reverse-proxy configuration are needed for local use:

```bash
docker compose up -d --build
docker compose logs tosmerl
```

Open the URL printed by the container (`http://localhost:8080` by default). The startup banner also
prints the default bootstrap admin login (`admin` / `TosMerl-Admin-2026`) so you can sign in
immediately; change that password after logging in. A real Simkl V1 client ID is still needed for
catalog metadata — set `SIMKL_CLIENT_ID=<your-id>` in the environment or in a local `.env` beside
`docker-compose.yml`. The image also runs standalone against an external PostgreSQL instance by
supplying the usual `DATABASE_*` environment variables.

Common overrides: `TOSMERL_PORT` (host port, default `8080`), `FRONTEND_URL` (exact public origin,
default `http://localhost:8080`), `ADMIN_USER` / `ADMIN_PASSWORD`, and `DATABASE_*`. The published
image is `ghcr.io/goodday360/tosmerl:latest` (also tagged with the release version) for
`linux/amd64` and `linux/arm/v7`.

## Server modes and commands

The single backend binary is `tosmerl-server`. It has two modes:

- `full`: the entire app — website API, Simkl metadata, providers, admin dashboard and external API.
  This is the default.
- `sync-only`: only the external user-data API for favorites, categories and watch progress. No
  website, Simkl, playback or dashboard routes exist. The backend does not require `SIMKL_CLIENT_ID`
  or `ADMIN_*` values and never calls Simkl.

```text
./tosmerl-server --mode full
./tosmerl-server --mode sync-only
./tosmerl-server --help
```

`SERVER_MODE=full|sync-only` in `backend/.env` is also supported; the command-line `--mode` wins over
`.env`. Unknown modes fail with an error listing the valid modes. On startup the server prints its
active mode, version and bound address.

`sync-only` refuses to start with `PUBLIC_API_ENABLED=false`. Disabled routes are not registered:
they return 404, not a hidden page. Both modes use the same database schema, service layer, token
rules and API responses, so switching modes needs no data migration.

Management commands work in both modes (they read database settings and run migrations, but never
require Simkl or admin bootstrap settings):

```text
./tosmerl-server user create <username>
./tosmerl-server user list
./tosmerl-server user disable <username>
./tosmerl-server api-access enable <username>
./tosmerl-server api-access disable <username>
./tosmerl-server token create <username> --name <name> --scopes <list> --expires <30|90|365>
./tosmerl-server token list <username>
./tosmerl-server token revoke <token-id>
./tosmerl-server openapi
```

Password inputs use a hidden prompt and are never accepted as command-line arguments. `user create`
allows a blank password (the user cannot log in until an admin sets one). `token create` fails if API
access is off for that user, and prints the token once. Management actions are written to the audit
log.

## External user data API

The external API lives under `/api/v1` and is available in both modes when `PUBLIC_API_ENABLED=true`.
It lets scripts and apps read and sync a user's favorites, categories and watch progress. Access is
off for every user by default; an admin enables it from the dashboard or with `api-access enable`.
Tokens are created by the user in full mode or with `token create` in `sync-only` mode, use required
expiry (30, 90 or 365 days), and are accepted only as `Authorization: Bearer tml_...` (never in a URL).
`/api/v1` never uses cookies and never calls Simkl or returns Simkl metadata.

See [docs/API.md](docs/API.md) for the complete guide, curl and JavaScript examples, scope table,
pagination, `updated_since`/tombstone sync, idempotency and error codes. The OpenAPI 3.1 description is
in [docs/openapi.yaml](docs/openapi.yaml); `./tosmerl-server openapi` prints the same specification.
In full mode the same guide/specification is available in the authenticated in-app docs page.

## Deploying frontend and API on different hostnames

Cookies work when the frontend and API share the same main domain. For a separate frontend host, build
the frontend with `VITE_API_BASE_URL` pointing at the API, and set `FRONTEND_URL` to the app origin:

```dotenv
# frontend/.env (public; rebuild the frontend after changing)
VITE_API_BASE_URL=https://api.example.com/api
```

```dotenv
# backend/.env (secret; never commit)
FRONTEND_URL=https://app.example.com
```

Both hostnames must be under the same main domain (for example `app.example.com` and
`api.example.com`). The backend allows cookies only from the exact `FRONTEND_URL` origin, never `*`,
and checks `Origin` on requests that change data. Production cookies are `Secure`; use HTTPS for both
hosts. `VITE_API_BASE_URL` is visible in the browser — never put secrets in `frontend/.env`.

**CSP and static-host caveat:** when the backend serves the built HTML (`FRONTEND_DIST` is set in
production), its CSP sends `connect-src 'self'`. The browser therefore must call the API on the same
origin as the page: use relative `/api` or `https://app.example.com/api` when the page is served from
`app.example.com`, and rebuild with that value. For truly different hostnames, leave `FRONTEND_DIST`
empty on the backend and serve the built frontend from the app host (a static host or reverse proxy)
with an equivalent CSP whose `connect-src` includes the API origin and whose `worker-src` and
`manifest-src` allow `'self'` (the service worker at `/sw.js` and `/manifest.webmanifest` are
same-origin); keep `FRONTEND_URL` as the app origin. Changing only the two `.env` values without
that hosting/CSP step is not sufficient for a static-host split deployment. Full setup details and
reverse-proxy notes are in the Linux and Windows guides.

## Simkl attribution and data rules

Catalog search, browse, trending, details, seasons and episodes use Simkl. Every Simkl-backed title
links to its Simkl page, trending headings name Simkl, and the backend follows Simkl's API rules and
rate limits. Each person hosting full mode uses their own Simkl V1 `client_id`; the client ID lives
only in `backend/.env` and is never sent to the frontend, returned by the API, or committed. Do not
crawl or pre-download the Simkl catalog. User progress and favorites are stored in TosMerl's
PostgreSQL database, never in Simkl. Simkl responses are cached in memory and in the PostgreSQL
`simkl_cache` table with configurable TTLs; normal browsing reuses those copies, requests are
coalesced, and stale copies are served for a bounded window during outages or rate limits. The
`SIMKL_*` cache, TTL and rate settings are documented in [docs/ENVIRONMENT.md](docs/ENVIRONMENT.md).

Embed playback currently uses direct providers: YouTube, Vimeo and Internet Archive mappings, the
built-in Personal Library provider (`personal_library`) for admin-mapped direct HTML5 media URLs or
local paths, plus the frameXTV (`https://framextv.app`) and anime-only AniSrc (`https://anisrc.ru`)
embed providers resolved from stored Simkl external IDs. AniSrc uses the MAL ID and the watch page's
external SUB/DUB switch because its embed URL encodes the audio track.

Provider definitions can be updated without rebuilding the backend or frontend. The versioned
catalog is the root [`providers.json`](providers.json) (`version` plus `providers`; each provider has
`id_type`, `url_schema`, `capabilities`, `priority`; allowed origins are derived from the URL
templates). The backend reads it from `PROVIDER_DATA_URL` (default: this repository's raw file) and
checks for a newer version. Admins see **Provider catalog** in Admin -> Providers with an update
notice and choose **Sync update** to install it; playback metadata and CSP origins then come from
the installed catalog. Syncing keeps admin edits (name, enabled, priority, base URL, rights) on
existing providers, adds new providers disabled for review, and does not re-create providers an
admin deleted. Built-in metadata remains the fallback until the first sync. Admins can configure a separate
default provider for movies, TV and anime in the dashboard. Personal Library starts disabled until an
admin enables it, attests rights and maps a title; it supports progress, seek and resume. Only titles
a provider is permitted to show are mapped. When no provider is playable, the watch page shows
**Where to watch** from stored Simkl links and non-playable HTTPS provider mapping URLs; if that list
is empty it shows **Not available**. Torrent source support is reserved as a disabled interface for a
later phase and is not built.

## Documentation

- [Windows native setup](docs/SETUP-WINDOWS.md)
- [Linux native setup](docs/SETUP-LINUX.md)
- [Environment reference](docs/ENVIRONMENT.md)
- [External API guide](docs/API.md)
- [OpenAPI 3.1 specification](docs/openapi.yaml)
- [Contributing](CONTRIBUTING.md)
- [Security policy](SECURITY.md)

## License

MIT. See [LICENSE](LICENSE).
