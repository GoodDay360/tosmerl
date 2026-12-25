# Architecture and deployment

Technical reference for TosMerl: repository layout, server modes, provider catalog, deployment topology and data rules.

## Stack and repository layout

- **Frontend:** SolidJS, TypeScript, Vite, Kobalte, Tailwind CSS, `@solidjs/router`, AOS, Animate.css, `vite-plugin-webfont-dl`, plus an installable PWA shell (web app manifest and a precaching service worker generated at build time).
- **Backend:** Rust, Axum, SQLx, clap, REST API.
- **Database:** PostgreSQL.
- **Playback:** provider embeds, plus a simple HTML video player for the personal library.

Stable versions are pinned in `backend/Cargo.lock` and `frontend/package-lock.json`. Prerequisites are Rust stable, Node.js 22.12 or newer with npm, and PostgreSQL 15 or newer.

```text
/frontend      SolidJS app, TypeScript, its own package.json and .env.example
/backend       Rust server, migrations, .sqlx, its own .env.example
/docs          Setup guides, environment reference, API guide, OpenAPI 3.1 file, screenshots
/scripts       PowerShell and Bash setup/dev/build scripts
/.github       CI workflow
providers.json Versioned runtime provider catalog (admin-synced)
```

`/frontend` and `/backend` never import source files from each other. The backend can be built and run in `sync-only` mode with `/frontend` deleted or absent. Frontend settings are public in the browser; never put secrets in `frontend/.env`.

## Server modes and commands

The single backend binary is `tosmerl-server`. It has two modes:

- `full`: the entire app — website API, Simkl metadata, providers, admin dashboard and external API. This is the default.
- `sync-only`: only the external user-data API for favorites, categories and watch progress. No website, Simkl, playback or dashboard routes exist. The backend does not require `SIMKL_CLIENT_ID` or `ADMIN_*` values and never calls Simkl.

```text
./tosmerl-server --mode full
./tosmerl-server --mode sync-only
./tosmerl-server --help
```

`SERVER_MODE=full|sync-only` in `backend/.env` is also supported; the command-line `--mode` wins over `.env`. Unknown modes fail with an error listing the valid modes. On startup the server prints its active mode, version and bound address.

`sync-only` refuses to start with `PUBLIC_API_ENABLED=false`. Disabled routes are not registered: they return 404, not a hidden page. Both modes use the same database schema, service layer, token rules and API responses, so switching modes needs no data migration.

Management commands work in both modes (they read database settings and run migrations, but never require Simkl or admin bootstrap settings):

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

Password inputs use a hidden prompt and are never accepted as command-line arguments. `user create` allows a blank password (the user cannot log in until an admin sets one). `token create` fails if API access is off for that user, and prints the token once. Management actions are written to the audit log.

## Docker all-in-one stack

The repository includes a multi-stage `Dockerfile` that builds the frontend and backend into one image, plus `docker-compose.yml` with PostgreSQL. One command starts the whole app; no separate frontend build, `.env` files, or reverse-proxy configuration are needed for local use:

```bash
docker compose up -d --build
docker compose logs tosmerl
```

Open the URL printed by the container (`http://localhost:8080` by default). The startup banner also prints the default bootstrap admin login (`admin` / `TosMerl-Admin-2026`) so you can sign in immediately; change that password after logging in. A real Simkl V1 client ID is still needed for catalog metadata — set `SIMKL_CLIENT_ID=<your-id>` in the environment or in a local `.env` beside `docker-compose.yml`. The image also runs standalone against an external PostgreSQL instance by supplying the usual `DATABASE_*` environment variables.

Common overrides: `TOSMERL_PORT` (host port, default `8080`), `FRONTEND_URL` (exact public origin, default `http://localhost:8080`), `ADMIN_USER` / `ADMIN_PASSWORD`, and `DATABASE_*`. The published image is `ghcr.io/goodday360/tosmerl:latest` (also tagged with the release version) for `linux/amd64` and `linux/arm/v7`.

## Providers and playback

Embed playback currently uses direct providers: YouTube, Vimeo and Internet Archive mappings, the built-in Personal Library provider (`personal_library`) for admin-mapped direct HTML5 media URLs or local paths, plus the frameXTV (`https://framextv.app`) and anime-only AniSrc (`https://anisrc.ru`) embed providers resolved from stored Simkl external IDs. AniSrc uses the MAL ID and the watch page's external SUB/DUB switch because its embed URL encodes the audio track.

Provider definitions can be updated without rebuilding the backend or frontend. The versioned catalog is the root [`providers.json`](../providers.json) (`version` plus `providers`; each provider has `id_type`, `url_schema`, `capabilities`, `priority`; allowed origins are derived from the URL templates). The backend reads it from `PROVIDER_DATA_URL` (default: this repository's raw file) and checks for a newer version. Admins see **Provider catalog** in Admin -> Providers with an update notice. By default the backend checks for a newer version every 15 minutes and installs it without manual action; admins can turn that off with **Auto sync updates** and install updates with **Sync update**. Playback metadata and CSP origins then come from the installed catalog. Syncing keeps admin edits (name, enabled, priority, base URL, rights) on existing providers, inserts new providers enabled automatically with a derived rights source, does not re-create providers an admin deleted, and clears custom ID type overrides so the synced catalog's ID types take effect. Built-in metadata remains the fallback until the first sync. Admins can configure a separate default provider for movies, TV and anime in the dashboard, and override each provider's external ID type (MAL, IMDb, TMDB, AniList, TVDB, AniDB, Simkl) per supported media type.

Personal Library starts disabled until an admin enables it, attests rights and maps a title; it supports progress, seek and resume. Only titles a provider is permitted to show are mapped. When no provider is playable, the watch page shows **Where to watch** from stored Simkl links and non-playable HTTPS provider mapping URLs; if that list is empty it shows **Not available**. Torrent source support is reserved as a disabled interface for a later phase and is not built.

## Deploying frontend and API on different hostnames

Cookies work when the frontend and API share the same main domain. For a separate frontend host, build the frontend with `VITE_API_BASE_URL` pointing at the API, and set `FRONTEND_URL` to the app origin:

```dotenv
# frontend/.env (public; rebuild the frontend after changing)
VITE_API_BASE_URL=https://api.example.com/api
```

```dotenv
# backend/.env (secret; never commit)
FRONTEND_URL=https://app.example.com
```

Use hostnames under the same main domain (for example `app.example.com` and `api.example.com`) so cookies stay first-party. The backend allows cookies only from the exact `FRONTEND_URL` origin, never `*`, and checks `Origin` on requests that change data. Production cookies are `Secure`; use HTTPS for both hosts. `VITE_API_BASE_URL` is visible in the browser — never put secrets in `frontend/.env`.

Cross-site hosts (for example a static host on one main domain and an API on another) still work on browsers that block third-party cookies: cross-origin login and password-change responses include `session_token`, `/auth/csrf?flow=login` includes `preauth_token`, and the frontend sends `X-Session-Token` / `X-Preauth-Token` headers in addition to cookies. Same-origin and subdomain deployments continue to rely on the cookies.

**CSP and static-host caveat:** when the backend serves the built HTML (`FRONTEND_DIST` is set in production), its CSP sends `connect-src 'self'`. The browser therefore must call the API on the same origin as the page: use relative `/api` or `https://app.example.com/api` when the page is served from `app.example.com`, and rebuild with that value. For truly different hostnames, leave `FRONTEND_DIST` empty on the backend and serve the built frontend from the app host (a static host or reverse proxy) with an equivalent CSP whose `connect-src` includes the API origin and whose `worker-src` and `manifest-src` allow `'self'` (the service worker at `/sw.js` and `/manifest.webmanifest` are same-origin); keep `FRONTEND_URL` as the app origin. Changing only the two `.env` values without that hosting/CSP step is not sufficient for a static-host split deployment. Full setup details and reverse-proxy notes are in the Linux and Windows guides.

## Simkl attribution and data rules

Catalog search, browse, trending, details, seasons and episodes use Simkl. Every Simkl-backed title links to its Simkl page, trending headings name Simkl, and the backend follows Simkl's API rules and rate limits. Each person hosting full mode uses their own Simkl V1 `client_id`; the client ID lives only in `backend/.env` and is never sent to the frontend, returned by the API, or committed. Do not crawl or pre-download the Simkl catalog. User progress and favorites are stored in TosMerl's PostgreSQL database, never in Simkl. Simkl responses are cached in memory and in the PostgreSQL `simkl_cache` table with configurable TTLs; normal browsing reuses those copies, requests are coalesced, and stale copies are served for a bounded window during outages or rate limits. The `SIMKL_*` cache, TTL and rate settings are documented in [ENVIRONMENT.md](ENVIRONMENT.md).
