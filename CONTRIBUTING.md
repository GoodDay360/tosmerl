# Contributing to TosMerl

TosMerl is MIT-licensed. Contributions are welcome when they keep the frontend and backend separate,
run natively without Docker, and preserve the API and security contracts.

## Ground rules

- `/frontend` and `/backend` never import source files from each other. Shared behavior crosses the
  HTTP API only.
- Do not add Dockerfiles, Compose files, or setup/test steps that require Docker. Use native
  PostgreSQL, Rust and Node.js.
- Never commit secrets. `frontend/.env` is public in the browser; `backend/.env` is private. Both are
  ignored by Git. Templates are `frontend/.env.example` and `backend/.env.example`; use placeholders
  and safe defaults only. Never copy a real Simkl client ID, admin password, database password or API
  token into a template, document, test or log.
- When adding or changing a setting, update the matching `.env.example` file, `docs/ENVIRONMENT.md`
  and the setup docs.
- Keep SQLx offline metadata (`backend/.sqlx`) current whenever SQLx query macros are added or
  changed, and build with `SQLX_OFFLINE=true` in CI and release builds. Do not add `DATABASE_URL` to
  `.env`.
- Backend error responses use stable uppercase codes; never make the frontend depend on a backend
  sentence. Keep the English and Khmer locale files
  (`frontend/src/i18n/locales/en.json` and `km.json`) key-for-key in sync.
- Do not put placeholder code, stubs, dead scaffolding or unverified claims in a change. If something
  is not built, do not document it as working.

## Local setup

Follow [docs/SETUP-WINDOWS.md](docs/SETUP-WINDOWS.md) on Windows or
[docs/SETUP-LINUX.md](docs/SETUP-LINUX.md) on Linux. All backend and frontend environment variables
are listed with mode rules in [docs/ENVIRONMENT.md](docs/ENVIRONMENT.md). In short:

1. Run `scripts/setup-env.ps1` (PowerShell) or `bash scripts/setup-env.sh` (Linux) to create
   `backend/.env` and `frontend/.env` only when they do not already exist.
2. Install frontend dependencies with `npm ci` inside `frontend`.
3. For development, run `scripts/dev.ps1` or `bash scripts/dev.sh`; it starts `cargo run` in
   `backend` and `npm run dev` in `frontend` together. On Windows and Linux it builds a temporary
   `DATABASE_URL` for child processes from the separate `DATABASE_*` values and never writes it into
   `.env`.
4. For production builds, run `scripts/build-release.ps1` or `bash scripts/build-release.sh`.

## Checks before opening a pull request

Run every command from the repository root. Adjust paths only when a folder-level script is missing;
these are the required gates:

### Backend

```powershell
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
$env:SQLX_OFFLINE = 'true'
cargo test --all-targets --locked
cargo build --release --locked
```

```bash
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
SQLX_OFFLINE=true cargo test --all-targets --locked
SQLX_OFFLINE=true cargo build --release --locked
```

Backend tests require a reachable PostgreSQL database with the configured `DATABASE_*` values. They
cover access control, category and progress rules, stale updates, server modes, startup validation,
Simkl cache/rate-limiter behavior with a fake Simkl server, and external API tokens, scopes and rate
limits.

### Frontend

Node.js 22.12 or newer is required by `frontend/package.json` (use Node 22 LTS or 24 LTS).

```bash
cd frontend
npm ci
npm run format:check
npm run lint
npm run typecheck
npm run test
npm run build
npm run verify:dist
```

Run `npm run format` before committing if `format:check` fails. `npm run build` runs the theme
boot generator through its `prebuild` hook. `npm run verify:dist` checks the built output for
external font URLs, inline styles that need the CSP nonce, and the required
`<meta name="csp-nonce">` tag. CI also runs an inline locale-key parity check against
`frontend/src/i18n/locales/en.json` and `frontend/src/i18n/locales/km.json`.

The frontend must build without reading any backend secret. A built `frontend/dist` must never
contain a Simkl client ID, admin password, database password or token.

### Mode and isolation checks

- `sync-only` must build and start without `/frontend`, without `SIMKL_*` and without `ADMIN_*`.
- In `sync-only`, website and admin paths must return 404, while `/health` and `/api/v1/*` remain
  registered.
- Switching a database between modes requires no migration.
- Production builds use `SQLX_OFFLINE=true` and a pinned lockfile.

## API changes

When you add or change a website or external endpoint, update:

- the handler and shared service layer;
- stable error codes and their tests;
- `docs/API.md`;
- `docs/openapi.yaml` for `/api/v1` endpoints;
- any in-app API documentation generated from the same source;
- translation keys if the UI surface changes.

External `/api/v1` responses return only IDs, type and user data. Do not proxy Simkl metadata through
that API. Do not weaken token expiry, access checks on every request, rate limits, cookie/CSRF/Origin
rules, or the separation between website sessions and API bearer tokens.

## Commit and pull request checklist

- [ ] Format, lint, typecheck, tests and builds pass for both affected folders.
- [ ] New or changed environment variables are in the correct `.env.example` with comments and
      placeholders only.
- [ ] No `.env` file, real token, real Simkl client ID, admin password or database password is staged.
- [ ] English and Khmer locale files have identical key sets; no UI text is hardcoded.
- [ ] Database changes are new migrations; old migrations are not rewritten.
- [ ] `docs/API.md` and `docs/openapi.yaml` match external API behavior.
- [ ] `backend/.sqlx` is updated if SQLx query macros changed.
- [ ] Native scripts still work; no Docker dependency was added.

By contributing, you agree that your contribution is licensed under the MIT License in `LICENSE`.
