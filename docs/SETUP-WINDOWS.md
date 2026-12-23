# Native setup on Windows

This guide installs and runs TosMerl natively on Windows 11 (x64). It requires no Docker and no
WSL. TosMerl is MIT-licensed (see [LICENSE](../LICENSE)). Every step has an executable check and
inline recovery. Run all commands in a new PowerShell 7 window from the repository root unless a
step says otherwise.

## Materials and tools

- 1 Windows 11 x64 machine with administrator rights, at least 8 GB free disk space and internet
  access for downloads.
- 1 PowerShell 7.4 or newer installation (`pwsh`).
- 1 Git 2.40 or newer installation.
- 1 Rust stable MSVC toolchain installed with `rustup` (`rustc`, `cargo`, `rustup`).
- 1 Visual Studio 2022 Build Tools installation with the **Desktop development with C++** workload
  (MSVC linker and Windows SDK).
- 1 Node.js 22.12 or newer installation (Node 22 LTS or 24 LTS) with npm.
- 1 PostgreSQL 15 or newer server installation, including `psql`, `createuser`, `createdb` and
  `pg_isready`. This repository's live tests used PostgreSQL 18.6.
- 1 checked-out copy of this repository.
- 1 PostgreSQL role named `tosmerl` and 1 database named `tosmerl`.
- 1 PostgreSQL password for `tosmerl`; include `@` and `#` to exercise URL encoding.
- 2 local environment files: `backend\.env` (private) and `frontend\.env` (public), copied from
  `backend\.env.example` and `frontend\.env.example`.
- 1 Simkl V1-style `client_id` for full mode, obtained from the Simkl developer dashboard for this
  host. Never commit it; templates contain placeholders only.
- 1 local admin username and 1 local admin password (8–128 characters) for the first full-mode
  start. Never commit them.
- The complete mode-by-mode variable reference is in [ENVIRONMENT.md](ENVIRONMENT.md).

## 1. Install the native tools

**Quantity:** 6 tool installations and 1 PowerShell terminal. Open Windows Terminal with the
built-in Windows PowerShell (or an existing PowerShell 7) as your normal user and run these 6
commands in order; the first installs PowerShell 7 for the rest of this guide:

```powershell
winget install --id Microsoft.PowerShell --source winget --accept-package-agreements --accept-source-agreements
winget install --id Git.Git -e --source winget --accept-package-agreements --accept-source-agreements
winget install --id OpenJS.NodeJS.LTS -e --source winget --accept-package-agreements --accept-source-agreements
winget install --id Rustlang.Rustup -e --source winget --accept-package-agreements --accept-source-agreements
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --source winget --accept-package-agreements --accept-source-agreements --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id PostgreSQL.PostgreSQL.18 -e --source winget --accept-package-agreements --accept-source-agreements
```

Close the installer terminal, open 1 new PowerShell 7 (`pwsh`) window, and set the MSVC toolchain:

```powershell
rustup default stable-x86_64-pc-windows-msvc
```

**Check:** each of these 9 commands must succeed and print the expected family of versions:

```powershell
pwsh --version
git --version
node --version
npm --version
rustc --version
cargo --version
rustup show active-toolchain
psql --version
pg_isready --version
```

Expected: `pwsh` 7.4 or newer, Git 2.40 or newer, Node `v22.12.0` or newer (`v22.x` or `v24.x`),
npm `10.x` or newer, Rust `stable x86_64-pc-windows-msvc` and PostgreSQL 18.x.

**If a command is not recognized:** close and reopen PowerShell 7. For PostgreSQL only, add its bin
directory to your user `Path` once, then reopen PowerShell 7:

```powershell
[Environment]::SetEnvironmentVariable(
  'Path',
  ([Environment]::GetEnvironmentVariable('Path', 'User') + ';C:\Program Files\PostgreSQL\18\bin'),
  'User'
)
```

**If `rustup show active-toolchain` is not `stable-x86_64-pc-windows-msvc`:** run
`rustup default stable-x86_64-pc-windows-msvc` again. **If the Visual Studio Build Tools install needs a reboot:** reboot
and rerun the 9 checks before continuing.

## 2. Start the PostgreSQL service

**Quantity:** 1 PostgreSQL service, started and checked on localhost port 5432.

```powershell
Start-Service postgresql-x64-18
pg_isready -h localhost -p 5432
```

**Check:** `pg_isready` must print `localhost:5432 - accepting connections` and exit 0. Confirm the
service is running:

```powershell
Get-Service postgresql-x64-18
```

Expected `Status : Running`.

**If the service name is different:** list services with `Get-Service *postgres*`, then use the
reported name in place of `postgresql-x64-18`. **If it is stopped after every reboot:** run
`Set-Service -Name postgresql-x64-18 -StartupType Automatic` once. **If port 5432 is already in use:**
stop the other PostgreSQL instance or change `DATABASE_PORT` and the commands below consistently;
this guide uses 5432.

## 3. Create 1 role and 1 database

**Quantity:** 1 login role `tosmerl`, 1 database `tosmerl` owned by it, 1 special-character password.

Run the 2 creation commands. Each prompts for a hidden password; when prompted for `tosmerl`'s
password, enter a strong password containing at least one `@` and one `#`:

```powershell
createuser -h localhost -p 5432 -U postgres --login --pwprompt tosmerl
createdb -h localhost -p 5432 -U postgres --owner=tosmerl tosmerl
```

Now verify the 1 new login over TCP:

```powershell
psql -h localhost -p 5432 -U tosmerl -d tosmerl -c "select current_user, current_database();"
```

Enter the password you just set when `psql` prompts. **Check:** output must contain
`tosmerl | tosmerl` (one row) and the command must exit 0. The special characters `@` and `#` are
valid inside PostgreSQL passwords and are not shell syntax when entered at the hidden prompt.

**If `role "tosmerl" already exists`:** set its password from a psql session that prompts hidden:

```powershell
psql -h localhost -p 5432 -U postgres -d postgres
\password tosmerl
\q
```

Then rerun only the `createdb` command. **If `database "tosmerl" already exists`:** continue to the
`psql` check; if you intentionally need a clean local database, stop any running TosMerl server and
use `dropdb -h localhost -p 5432 -U postgres tosmerl` before rerunning `createdb` (this deletes local
app data). **If authentication fails:** rerun `\password tosmerl`; do not put the password into a
command line.

## 4. Create the 2 local environment files

**Quantity:** 2 files (`backend\.env`, `frontend\.env`), created only if absent.

From the repository root, in PowerShell 7:

```powershell
pwsh -File .\scripts\setup-env.ps1
```

The script copies `frontend\.env.example` to `frontend\.env` and `backend\.env.example` to
`backend\.env` only when the destination is missing, and never overwrites an existing file.

**Check:** these 2 commands must report that both files exist and are ignored by Git:

```powershell
Test-Path .\backend\.env, .\frontend\.env
git check-ignore -v .\backend\.env .\frontend\.env
```

Expected: `True` and `True`, and 2 ignore lines naming `.env` in `backend/.gitignore` and
`frontend/.gitignore`.

**If a template is missing:** the script exits with an error naming the missing `.env.example`.
Restore the template from the repository (`git status`, `git checkout -- backend/.env.example
frontend/.env.example` only if you intentionally changed it) and rerun the script. **If you already
have a `.env`:** the script keeps it and prints `kept`; that is intentional. Use
`pwsh -File .\scripts\setup-env.ps1 backend` or `... frontend` to process only 1 folder.

## 5. Fill `backend\.env` and protect it

**Quantity:** 20 development values in 1 private file, plus 1 ACL restriction.

Open `backend\.env` in an editor and set these values exactly (keep the comments and optional
hardening defaults that the template contains):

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

Do not add `DATABASE_URL` to `.env`. Do not use the template placeholders
`CHANGE_ME_DATABASE_PASSWORD`, `INSERT_PLACEHOLDER`, `CHANGE_ME_ADMIN_PASSWORD`, or `REPLACE_ME`.
The dev scripts build a temporary connection URL from the 5 `DATABASE_*` values when needed; it is
never written to `.env`. The template also contains optional Simkl cache/airing overrides
(`SIMKL_*` TTLs, `SIMKL_AIRING_MAX_FRESH_SECONDS`, `SIMKL_NEXT_AIR_GRACE_SECONDS`,
`SIMKL_BASE_URL`, `SIMKL_DATA_BASE_URL`), API limits, CORS, proxy and login limits; defaults are
safe and the complete mode-by-mode list is in [ENVIRONMENT.md](ENVIRONMENT.md). Simkl calls use
the shared rate limiter and the in-memory + PostgreSQL cache configured by those `SIMKL_*` values;
Simkl attribution and API rules are described in the repository [README](../README.md).
`SIMKL_AIRING_MAX_FRESH_SECONDS` defaults to `1800` intentionally to cap active airing
detail/episode freshness and surface new seasons/episodes quickly; set it to `21600` for the
nominal 6-hour upper bound.

Restrict the file to your Windows user, then check for unresolved placeholders and Git status:

```powershell
icacls .\backend\.env /inheritance:r /grant:r "$($env:USERNAME):(F)"
Select-String -Path .\backend\.env -Pattern 'INSERT_PLACEHOLDER|REPLACE_ME|CHANGE_ME'
git status --short -- .\backend\.env
icacls .\backend\.env
```

**Check:** `Select-String` prints nothing, `git status` prints nothing for the file, and `icacls`
lists only your Windows user with `(F)` access.

**If `Select-String` finds a placeholder:** replace that value with your own Simkl client ID or admin
password. **If `git status` lists `backend/.env`:** stop and do not commit; verify the root
`.gitignore` contains `.env` and `.env.*` and that `backend/.gitignore` also ignores `.env` while
keeping `.env.example`. **If database authentication later fails:** verify the quoted
`DATABASE_PASSWORD` matches step 3; `@` and `#` inside double quotes are read literally and the
scripts URL-encode them. **If PostgreSQL reports an SSL error locally:** set
`DATABASE_SSL_MODE=disable`.

## 6. Fill the public `frontend\.env`

**Quantity:** 1 variable in 1 public file.

Set the entire file to exactly this 1 line:

```dotenv
VITE_API_BASE_URL=http://localhost:8080/api
```

**Check:** run these 2 commands:

```powershell
Get-Content .\frontend\.env
git status --short -- .\frontend\.env
```

Expected: exactly 1 line containing `VITE_API_BASE_URL=http://localhost:8080/api`, and no Git status
output. This value is public in the browser; never add a Simkl client ID, admin password, database
password or token here. `FRONTEND_URL` in `backend\.env` must match the Vite origin exactly
(`http://localhost:5173` in development).

**If you see extra values:** remove them before continuing. **If the origins differ:** change
`FRONTEND_URL` so its scheme, host and port match the page you open in the browser, otherwise
login and data-changing requests are rejected with 403 `ORIGIN_NOT_ALLOWED`.

For a production build, change `frontend\.env` `VITE_API_BASE_URL` before step 9 and rebuild: use
`https://app.example.com/api` when the site and API share that origin, or the relative `/api` when
the backend serves the built HTML itself on that origin. The `http://localhost:8080/api` value above
is for the local development server only; rebuilding is required after this change.

## 7. Install the frontend dependencies

**Quantity:** 1 dependency installation from the lockfile.

```powershell
Set-Location .\frontend
npm ci
Set-Location ..
```

**Check:** `npm ci` exits 0, then verify the install tree:

```powershell
Test-Path .\frontend\node_modules
npm --prefix .\frontend ls --depth=0
```

Expected: `True` and an exit 0 dependency listing.

**If `npm ci` fails because the lockfile is missing or out of sync:** use the repository's committed
`package-lock.json`; do not delete it. **If Node reports an unsupported version:** reinstall Node.js
22 LTS from step 1 and reopen PowerShell 7.

## 8. Run development mode (backend + Vite together)

**Quantity:** 2 development servers (1 Rust backend on `127.0.0.1:8080`, 1 Vite dev server on
`localhost:5173`) started by 1 script.

```powershell
pwsh -File .\scripts\dev.ps1
```

The script parses `DATABASE_*` from `backend\.env`, builds a temporary URL-encoded `DATABASE_URL` for
its child processes only (never writes it to `.env`), then runs `cargo run` in `backend` and
`npm run dev` in `frontend` together. Leave it running.

In a second PowerShell 7 window, run the 1 health check:

```powershell
Invoke-RestMethod http://localhost:8080/health
```

Expected: `status` is `ok`. Open `http://localhost:5173` in a browser and log in with `ADMIN_USER` and
`ADMIN_PASSWORD`; the bootstrap admin uses the environment password directly with no forced change.
The backend startup line must show `mode=full`, the version and `listen=http://127.0.0.1:8080`.

**If port 8080 is in use:** find the owner with
`Get-NetTCPConnection -LocalPort 8080 -State Listen | Select-Object LocalAddress,LocalPort,OwningProcess`,
stop only your own previous server, and rerun `dev.ps1`. **If startup reports a database error:**
rerun step 3's `psql` check with the same password; if SSL negotiation fails set
`DATABASE_SSL_MODE=disable`. **If startup names `SIMKL_CLIENT_ID` or `ADMIN_PASSWORD`:** replace the
placeholder in `backend\.env`; first full-mode startup requires a real client ID and admin password.
**If login returns 403 `ORIGIN_NOT_ALLOWED`:** open the site at the exact `FRONTEND_URL` origin and
fix `FRONTEND_URL` if Vite chose another port. **If login is rate-limited:** wait for the `Retry-After`
seconds; failed attempts are limited per IP and username. Stop both servers with `Ctrl+C` in the
script window.

## 9. Build the release artifacts

**Quantity:** 1 release backend executable and 1 production frontend bundle, produced by 1 script
using `SQLX_OFFLINE=true`.

For a production build, first set `frontend\.env` `VITE_API_BASE_URL` to the production API URL
(for example `https://app.example.com/api`, or relative `/api` when the backend serves the built
HTML on the same origin) as described in step 6, then run the build script; it rebuilds the frontend
with that value.

```powershell
pwsh -File .\scripts\build-release.ps1
```

The script runs `npm ci`, `npm run build` and `npm run verify:dist` in `frontend`, and
`SQLX_OFFLINE=true cargo build --release --locked` in `backend`. It needs no `DATABASE_URL` and no
secrets.

**Check:** run these 3 checks:

```powershell
.\backend\target\release\tosmerl-server.exe --version
.\backend\target\release\tosmerl-server.exe --help
Test-Path .\frontend\dist\index.html
```

Expected: the version string, help listing `--mode`, `full`, `sync-only` and all management commands,
and `True`.

**If cargo reports missing SQLx offline data:** ensure `backend\.sqlx` is present and committed, then
rerun the build script. **If the frontend build complains about a missing `.env`:** rerun step 4 and 6.
**If the binary is blocked by Windows Defender or antivirus:** allow the freshly built file in your
build directory, or build from a local path excluded by your organization's policy.

To run the production build natively, set `APP_ENV=production` and a production `FRONTEND_URL`
(HTTPS unless it is localhost) in `backend\.env`, keep `FRONTEND_DIST=../frontend/dist`, then from
`backend` run:

```powershell
.\target\release\tosmerl-server.exe
```

When the backend serves the built HTML (`FRONTEND_DIST` set), its CSP uses `connect-src 'self'`;
the page and API must be same-origin. Build the frontend with `VITE_API_BASE_URL` set to relative
`/api` or `https://app.example.com/api` for the app origin, then rebuild before serving. For a
split-host deployment, leave `FRONTEND_DIST` empty on the backend and serve `frontend\dist` from the
app host with an equivalent CSP whose `connect-src` includes the API origin and whose
`worker-src`/`manifest-src` allow `'self'` (for `/sw.js` and `/manifest.webmanifest`); keep
`FRONTEND_URL` as the app origin, and keep both hostnames under the same main domain so login cookies work. See the
split-host section in [README.md](../README.md).

**Check:** in another terminal, `Invoke-RestMethod http://localhost:8080/health` returns `ok`, and the
startup line shows `mode=full` and `frontend=static` when `FRONTEND_DIST` is set. **If the browser
shows 404 for the site:** confirm `APP_ENV=production`, `FRONTEND_DIST` resolves to
`frontend\dist`, and `frontend\dist\index.html` exists. **If login cookies are missing on a remote
host:** serve the production site over HTTPS; plain HTTP is accepted only for localhost. Put a TLS
reverse proxy in front of the loopback listener for network deployments.

## 10. Optional: run sync-only mode natively

**Quantity:** 1 backend process, 1 user, 1 API access toggle, 1 token.

`sync-only` needs no Simkl, admin bootstrap, frontend or `FRONTEND_URL` values. With the built binary
from step 9, from `backend` run:

```powershell
.\target\release\tosmerl-server.exe --mode sync-only
```

Then in a second PowerShell window, from `backend`, create 1 user, enable its API access, and create
1 token; the password and token inputs/outputs must not be pasted into logs or commits:

```powershell
.\target\release\tosmerl-server.exe user create alice
.\target\release\tosmerl-server.exe api-access enable alice
.\target\release\tosmerl-server.exe token create alice --name windows-client --expires 90
```

**Check:** `Invoke-RestMethod http://localhost:8080/health` returns `status=ok`; the startup line
shows `mode=sync-only` and `simkl=disabled`; `curl.exe -i http://localhost:8080/api/auth/login`
returns HTTP 404 (the website API is not registered), while
`curl.exe -i http://localhost:8080/api/v1/server` without a token returns HTTP 401. Calls with
`Authorization: Bearer <token shown once>` return the server object. `--mode` overrides
`SERVER_MODE`, so `--mode full` can be used against the same `.env` and database without a migration.
All management commands (`user`, `api-access`, `token`) work in both modes; see
[docs/API.md](API.md) and `--help` for the complete list.

**If startup refuses with `PUBLIC_API_ENABLED`:** set `PUBLIC_API_ENABLED=true` in `backend\.env` and
retry; sync-only refuses to start with the external API disabled. **If `user create` says the user
exists:** use `user list` to inspect and continue with that username. **If `token create` refuses:**
enable access for that user first. The full token is printed once; store it in your password manager.
