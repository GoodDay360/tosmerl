# Native setup on Linux

This guide installs and runs TosMerl natively on Ubuntu 24.04 LTS or Debian 12 (x86_64 or arm64).
It requires no Docker. TosMerl is MIT-licensed (see [LICENSE](../LICENSE)). Every step has an
executable check and inline recovery. Run commands from the repository root unless a step says
otherwise; commands prefixed with `sudo` use your sudo account.

## Materials and tools

- 1 Ubuntu 24.04 LTS or Debian 12 Linux machine with a sudo-enabled user, at least 8 GB free disk
  space and internet access for package downloads.
- 1 Git installation.
- 1 C build toolchain (`build-essential`, `pkg-config`, `libssl-dev`, `curl`, `ca-certificates`).
- 1 Rust stable toolchain installed with `rustup` (`rustc`, `cargo`, `rustup`).
- 1 Node.js 22.12 or newer installation (Node 22 LTS or 24 LTS) with npm.
- 1 PostgreSQL 15 or newer server installation, including `psql`, `createuser`, `createdb` and
  `pg_isready`. This repository's live tests used PostgreSQL 18.6.
- 1 checked-out copy of this repository.
- 1 PostgreSQL role named `tosmerl` and 1 database named `tosmerl`.
- 1 PostgreSQL password for `tosmerl`; include `@` and `#` to exercise URL encoding.
- 2 local environment files: `backend/.env` (private) and `frontend/.env` (public), copied from
  `backend/.env.example` and `frontend/.env.example`.
- 1 Simkl V1-style `client_id` for full mode, obtained from the Simkl developer dashboard for this
  host. Never commit it; templates contain placeholders only.
- 1 local admin username and 1 local admin password (8–128 characters) for the first full-mode
  start. Never commit them.
- For a systemd production deployment: 1 system user `tosmerl`, 1 install directory `/opt/tosmerl`
  and 1 unit file `/etc/systemd/system/tosmerl.service`.
- The complete mode-by-mode variable reference is in [ENVIRONMENT.md](ENVIRONMENT.md).

## 1. Install the native packages

**Quantity:** 8 apt packages, 1 NodeSource repository configuration, 1 Rust toolchain.

```bash
sudo apt-get update
sudo apt-get install -y git build-essential pkg-config libssl-dev curl ca-certificates postgresql postgresql-contrib
curl -fsSL https://deb.nodesource.com/setup_22.x | sudo -E bash -
sudo apt-get install -y nodejs
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
source "$HOME/.cargo/env"
```

**Check:** 9 commands must report the expected tool families:

```bash
git --version
gcc --version
pkg-config --version
node --version
npm --version
rustc --version
cargo --version
psql --version
pg_isready --version
```

Expected: Git, GCC, pkg-config, Node `v22.12.0` or newer (`v22.x` or `v24.x`), npm `10.x` or newer,
Rust stable, and PostgreSQL 15 or newer. The distro package is typically PostgreSQL 16 on Ubuntu
24.04/Debian 12.

**If `rustc` or `cargo` is not found in a new shell:** append the cargo environment to your shell
profile once (`echo '. "$HOME/.cargo/env"' >> "$HOME/.bashrc"`), open a new shell, and recheck. **If
NodeSource rejects the codename:** use Ubuntu 24.04/Debian 12 as listed; do not mix an older distro
with this guide. **If `psql` is missing:** ensure `postgresql-client` was installed by
`sudo apt-get install -y postgresql-client`.

## 2. Start the PostgreSQL service

**Quantity:** 1 PostgreSQL service, started and checked on localhost port 5432.

```bash
sudo systemctl enable --now postgresql
pg_isready -h localhost -p 5432
```

**Check:** `pg_isready` prints `localhost:5432 - accepting connections` and exits 0:

```bash
systemctl is-active postgresql
```

Expected: `active`.

**If `systemctl` is unavailable (container/non-systemd host):** use `sudo service postgresql start`
and check with `pg_isready -h localhost -p 5432`. **If port 5432 is occupied:** stop the other
PostgreSQL cluster or use a different `DATABASE_PORT` consistently in step 5 and below. **If the
cluster does not exist on Debian:** run `sudo pg_createcluster --start 16 main` (replace `16` with the
installed major version from `psql --version`).

## 3. Create 1 role and 1 database

**Quantity:** 1 login role `tosmerl`, 1 database `tosmerl` owned by it, 1 special-character password.

Run the 2 creation commands. `createuser --pwprompt` asks twice for a hidden password; enter a strong
password containing at least one `@` and one `#`:

```bash
sudo -u postgres createuser --login --pwprompt tosmerl
sudo -u postgres createdb --owner=tosmerl tosmerl
```

Verify the 1 new TCP login (enter the password when prompted; the prompt is hidden):

```bash
psql -h localhost -p 5432 -U tosmerl -d tosmerl -c "select current_user, current_database();"
```

**Check:** output contains `tosmerl | tosmerl` (1 row) and exit code 0. PostgreSQL accepts `@` and `#`
inside quoted/hidden password input without shell interpretation.

**If `role "tosmerl" already exists`:** set its password interactively:

```bash
sudo -u postgres psql
\password tosmerl
\q
```

Then rerun only the `createdb` command. **If `database "tosmerl" already exists`:** continue to the
`psql` check. If you intentionally need a clean local database, stop the TosMerl service first and run
`sudo -u postgres dropdb tosmerl` (this deletes local app data), then rerun `createdb`. **If TCP login
fails with `Ident authentication failed` or `no pg_hba.conf entry`:** verify `sudo -u postgres psql`
works and that the distro's `pg_hba.conf` permits password (scram-sha-256) on `127.0.0.1`; do not set
a password in a command line.

## 4. Create the 2 local environment files

**Quantity:** 2 files (`backend/.env`, `frontend/.env`), created only if absent.

From the repository root:

```bash
bash scripts/setup-env.sh
```

The script copies `frontend/.env.example` to `frontend/.env` and `backend/.env.example` to
`backend/.env` only when each destination is missing, sets `backend/.env` to mode 600 on Unix, and
never overwrites an existing file.

**Check:** these 2 commands must succeed and report both paths as ignored:

```bash
test -f backend/.env && test -f frontend/.env && echo "env files present"
git check-ignore -v backend/.env frontend/.env
stat -c '%a %n' backend/.env frontend/.env
```

Expected: `env files present`, 2 ignore lines naming `.env` in `backend/.gitignore` and
`frontend/.gitignore`, and modes `600 backend/.env` and `644 frontend/.env`.

**If a template is missing:** the script exits naming it. Restore `backend/.env.example` or
`frontend/.env.example` from the repository and rerun. **If a `.env` already exists:** the script
prints `kept` and leaves it untouched; use `bash scripts/setup-env.sh backend` or `... frontend` to
process only 1 folder. **If `backend/.env` is not 600:** run `chmod 600 backend/.env`.

## 5. Fill `backend/.env` and protect it

**Quantity:** 20 development values in 1 private file.

Open `backend/.env` in an editor and set these values exactly (keep template comments and optional
hardening defaults):

```dotenv
APP_ENV=development
SERVER_MODE=full
SERVER_HOST=127.0.0.1
SERVER_PORT=8080
FRONTEND_DIST=../frontend/dist
FRONTEND_URL=http://localhost:5173

DATABASE_HOST=localhost
DATABASE_PORT=5432
DATABASE_NAME=tosmerl
DATABASE_USER=tosmerl
DATABASE_PASSWORD="<the password from step 3, including @ and #>"
DATABASE_SSL_MODE=prefer
DATABASE_MAX_CONNECTIONS=10

SIMKL_CLIENT_ID="<your own Simkl V1 client_id>"
SIMKL_MAX_REQUESTS_PER_SECOND=5
SIMKL_CACHE_MEMORY_MB=64
SIMKL_CACHE_MAX_ROWS=50000

ADMIN_USER=admin
ADMIN_PASSWORD="<unique local admin password, 8–128 characters>"
PUBLIC_API_ENABLED=true
```

Do not add `DATABASE_URL` to `.env`. Do not leave `CHANGE_ME_DATABASE_PASSWORD`,
`INSERT_PLACEHOLDER`, `CHANGE_ME_ADMIN_PASSWORD`, or `REPLACE_ME` in place. The dev scripts build a
temporary URL-encoded `DATABASE_URL` from the 5 `DATABASE_*` values for child processes only; it is
never written to `.env`. The template also contains optional Simkl cache/airing overrides
(`SIMKL_*` TTLs, `SIMKL_AIRING_MAX_FRESH_SECONDS`, `SIMKL_NEXT_AIR_GRACE_SECONDS`,
`SIMKL_BASE_URL`, `SIMKL_DATA_BASE_URL`), API limits, CORS, proxy and login limits; defaults are
safe and the complete mode-by-mode list is in [ENVIRONMENT.md](ENVIRONMENT.md). Simkl calls use
the shared rate limiter and the in-memory + PostgreSQL cache configured by those `SIMKL_*` values;
Simkl attribution and API rules are described in the repository [README](../README.md).
`SIMKL_AIRING_MAX_FRESH_SECONDS` defaults to `1800` intentionally to cap active airing
detail/episode freshness and surface new seasons/episodes quickly; set it to `21600` for the
nominal 6-hour upper bound.

**Check:** run these 3 commands from the repository root:

```bash
grep -nE 'INSERT_PLACEHOLDER|REPLACE_ME|CHANGE_ME' backend/.env || true
git status --short -- backend/.env
stat -c '%a %U:%G %n' backend/.env
```

Expected: no `grep` output, no `git status` output, and mode `600` (owned by your deployment user; in
development that is your login user). `frontend/.env` stays public and must not contain these values.

**If a placeholder is found:** replace it with your own Simkl client ID or admin password. **If Git
lists `backend/.env`:** stop; add `.env` and `.env.*` to `backend/.gitignore` while keeping
`.env.example`, and do not commit. **If database login later fails:** verify the password matches
step 3; `@` and `#` inside double quotes are read literally. **If local SSL negotiation fails:** set
`DATABASE_SSL_MODE=disable`.

## 6. Fill the public `frontend/.env`

**Quantity:** 1 variable in 1 public file.

Set the entire file to exactly this 1 line:

```dotenv
VITE_API_BASE_URL=http://localhost:8080/api
```

**Check:**

```bash
cat frontend/.env
wc -l < frontend/.env
git status --short -- frontend/.env
```

Expected: 1 line `VITE_API_BASE_URL=http://localhost:8080/api`, line count `1`, and no Git status
output. This value is public in the browser; never put secrets here. `FRONTEND_URL` in `backend/.env`
must match the Vite origin exactly (`http://localhost:5173` in development).

**If the origins differ:** set `FRONTEND_URL` to the exact scheme/host/port you open, or login and
data-changing requests return 403 `ORIGIN_NOT_ALLOWED`. **If extra variables exist:** remove them.

For a production build, change `frontend/.env` `VITE_API_BASE_URL` before step 9 and rebuild: use
`https://app.example.com/api` when the site and API share that origin, or the relative `/api` when
the backend serves the built HTML itself on that origin. The `http://localhost:8080/api` value above
is for the local development server only; rebuilding is required after this change.

## 7. Install the frontend dependencies

**Quantity:** 1 dependency installation from the lockfile.

```bash
cd frontend
npm ci
cd ..
```

**Check:** `npm ci` exits 0, then verify:

```bash
test -d frontend/node_modules && echo "node_modules present"
npm --prefix frontend ls --depth=0
```

Expected: `node_modules present` and an exit-0 dependency listing.

**If `npm ci` reports a lockfile mismatch:** use the committed `package-lock.json`; do not delete it.
**If Node is unsupported:** reinstall Node.js 22.12 or newer (22 LTS or 24 LTS) from step 1.

## 8. Run development mode (backend + Vite together)

**Quantity:** 2 development servers (Rust backend on `127.0.0.1:8080`, Vite dev server on
`localhost:5173`) started by 1 script.

```bash
bash scripts/dev.sh
```

The script parses `DATABASE_*` from `backend/.env`, builds a temporary URL-encoded `DATABASE_URL` for
its child processes only (never writes it to `.env`), then runs `cargo run` in `backend` and
`npm run dev` in `frontend` together. Leave it running.

In a second terminal, run the 1 health check:

```bash
curl -fsS http://localhost:8080/health
```

Expected: `{"status":"ok"}`. Open `http://localhost:5173` and log in with `ADMIN_USER` and
`ADMIN_PASSWORD`; the bootstrap admin uses the environment password directly with no forced change.
The backend startup line shows `mode=full`, the version and `listen=http://127.0.0.1:8080`.

**If port 8080 is in use:** run `ss -ltnp 'sport = :8080'` (or `sudo ss -ltnp | grep :8080`), stop only
your own previous server, and rerun `dev.sh`. **If startup reports database failure:** rerun step 3's
`psql` check with the same password; if SSL negotiation fails set `DATABASE_SSL_MODE=disable`. **If
startup names `SIMKL_CLIENT_ID` or `ADMIN_PASSWORD`:** replace the placeholder; first full-mode start
requires both. **If login returns 403 `ORIGIN_NOT_ALLOWED`:** open the exact `FRONTEND_URL` origin.
**If login is rate-limited:** wait `Retry-After` seconds. Stop both servers with `Ctrl+C`.

## 9. Build the release artifacts

**Quantity:** 1 release backend executable and 1 production frontend bundle produced by 1 script
using `SQLX_OFFLINE=true`.

For a production build, first set `frontend/.env` `VITE_API_BASE_URL` to the production API URL
(for example `https://app.example.com/api`, or relative `/api` when the backend serves the built
HTML on the same origin) as described in step 6, then run the build script; it rebuilds the frontend
with that value.

```bash
bash scripts/build-release.sh
```

The script runs `npm ci`, `npm run build` and `npm run verify:dist` in `frontend`, and
`SQLX_OFFLINE=true cargo build --release --locked` in `backend`. It needs no `DATABASE_URL` and no
secrets.

**Check:** run these 3 checks:

```bash
./backend/target/release/tosmerl-server --version
./backend/target/release/tosmerl-server --help
test -f frontend/dist/index.html && echo "frontend dist present"
```

Expected: version string, help listing `--mode`, `full`, `sync-only` and all management commands, and
`frontend dist present`.

**If cargo reports missing SQLx offline data:** ensure `backend/.sqlx` is present and committed, then
rerun the build script. **If the frontend build complains about missing `.env`:** rerun steps 4 and 6.
**If the linker cannot find `openssl` or `pkg-config`:** rerun step 1's apt install command.

## 10. Run production natively with an example systemd service

**Quantity:** 1 service user, 1 install directory, 1 production `.env` update, 1 systemd unit.

First, prepare and copy the built tree into `/opt/tosmerl` from the repository root:

```bash
sudo useradd --system --home /opt/tosmerl --shell /usr/sbin/nologin tosmerl
sudo mkdir -p /opt/tosmerl
sudo cp -a "$PWD/." /opt/tosmerl/
sudo chown -R tosmerl:tosmerl /opt/tosmerl
sudo chmod 600 /opt/tosmerl/backend/.env
```

Edit `/opt/tosmerl/backend/.env` for production with these exact production values (keep your real
database password and Simkl client ID; never paste them into docs or chat):

```dotenv
APP_ENV=production
SERVER_MODE=full
SERVER_HOST=127.0.0.1
SERVER_PORT=8080
FRONTEND_DIST=../frontend/dist
FRONTEND_URL=https://app.example.com
PUBLIC_API_ENABLED=true
```

Use your real HTTPS website origin in `FRONTEND_URL`; plain HTTP is accepted in production only for
`localhost`. The `FRONTEND_URL` host must match the browser origin exactly. Put a TLS-terminating
reverse proxy in front of `127.0.0.1:8080`; set `TRUSTED_PROXIES=127.0.0.1/32` in `backend/.env` only
if the proxy runs on the same host and forwards client IP headers. Never expose port 8080 directly to
the internet. Production config is validated when the service starts; a missing or invalid required
value stops the service with its name in the journal.

When the backend serves the built HTML (`FRONTEND_DIST` set), its CSP uses `connect-src 'self'`;
the page and API must be same-origin. Build the frontend with `VITE_API_BASE_URL` set to relative
`/api` or `https://app.example.com/api` for the app origin, then rebuild before copying the tree. For
a split-host deployment, leave `FRONTEND_DIST` empty on the backend and serve the built frontend from
the app host with an equivalent CSP whose `connect-src` includes the API origin and whose
`worker-src`/`manifest-src` allow `'self'` (for `/sw.js` and `/manifest.webmanifest`); keep
`FRONTEND_URL` as the app origin, and keep both hostnames under the same main domain so login cookies work. See the
split-host section in [README.md](../README.md).

Write 1 unit file at `/etc/systemd/system/tosmerl.service`:

```ini
[Unit]
Description=TosMerl server
After=network-online.target postgresql.service
Wants=network-online.target

[Service]
Type=simple
User=tosmerl
Group=tosmerl
WorkingDirectory=/opt/tosmerl/backend
ExecStart=/opt/tosmerl/backend/target/release/tosmerl-server
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=full
ProtectHome=true
# TosMerl loads /opt/tosmerl/backend/.env from WorkingDirectory; logs go to stdout.
StandardOutput=journal
StandardError=journal

[Install]
WantedBy=multi-user.target
```

Start and check 1 service:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now tosmerl
sudo systemctl is-active tosmerl
curl -fsS http://127.0.0.1:8080/health
sudo journalctl -u tosmerl -n 50 --no-pager
```

Expected: `active`, `{"status":"ok"}`, and a startup line with the version, `mode=full`,
`listen=http://127.0.0.1:8080` and `frontend=static`. Open the configured HTTPS `FRONTEND_URL` and
log in with `ADMIN_USER` and `ADMIN_PASSWORD` (no forced change for the bootstrap admin).

**If the unit fails with `203/EXEC`:** verify `/opt/tosmerl/backend/target/release/tosmerl-server`
exists and is executable; rebuild in `/opt/tosmerl` if required (the build script needs the Rust
toolchain available to that user). **If it fails on `.env` permissions:** verify `backend/.env` is
owned/readable by `tosmerl` and mode 600. **If startup refuses production config:** check
`FRONTEND_URL` is HTTPS, `FRONTEND_DIST` contains `index.html`, and all placeholders were replaced.
**If the site returns 404 for assets:** confirm `APP_ENV=production` and
`/opt/tosmerl/frontend/dist/index.html` exists. **If login cookies are not stored:** verify the site
is served over HTTPS at the exact `FRONTEND_URL` origin. **If proxy client IPs are wrong:** configure
`TRUSTED_PROXIES` only for the proxy CIDR.

## 11. Optional: run sync-only mode natively

**Quantity:** 1 backend process, 1 user, 1 API access toggle, 1 token.

`sync-only` needs no Simkl, admin bootstrap, frontend or `FRONTEND_URL` values. Run from `backend`:

```bash
./target/release/tosmerl-server --mode sync-only
```

In a second terminal from `backend`, create 1 user, enable its access and create 1 token; keep the
prompted password and printed token out of logs and commits:

```bash
./target/release/tosmerl-server user create alice
./target/release/tosmerl-server api-access enable alice
./target/release/tosmerl-server token create alice --name linux-client --expires 90
```

**Check:** `curl -fsS http://localhost:8080/health` returns `{"status":"ok"}`; the startup line shows
`mode=sync-only` and `simkl=disabled`; `curl -i http://localhost:8080/api/auth/login` returns HTTP 404
(the website API is absent); `curl -i http://localhost:8080/api/v1/server` without a token returns HTTP
401. With `-H "Authorization: Bearer <token shown once>"` it returns the server object with
`mode: "sync-only"`. `--mode` overrides `SERVER_MODE`, and the same database works after switching
modes without a migration. All management commands (`user`, `api-access`, `token`) work in both
modes; see [docs/API.md](API.md) and `--help` for the complete list.

**If startup refuses with `PUBLIC_API_ENABLED`:** set `PUBLIC_API_ENABLED=true` in `backend/.env`;
sync-only refuses to run with the external API disabled. **If `user create` says the user exists:**
use `user list` and continue with that user. **If `token create` refuses:** enable access first. The
full token is printed once; store it in a password manager.
