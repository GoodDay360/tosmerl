# Security Policy

## Supported versions

TosMerl is pre-1.0. Security fixes are made on the latest `main` branch and the latest tagged
release. Backports to older versions are not guaranteed.

## Reporting a vulnerability

Do not open a public issue for a vulnerability. Report it privately through the repository's
**Security** tab using a private vulnerability report/Security Advisory, or contact the maintainer
privately through the same repository hosting page if private reporting is unavailable.

Include:

- a clear description of the issue and affected component (frontend, backend, database, scripts,
  documentation);
- affected version/commit and deployment mode (`full` or `sync-only`);
- reproduction steps or a minimal proof of concept;
- impact, including whether user data, admin access, tokens, cookies or secrets are exposed;
- a safe contact method for follow-up.

Do not send real production credentials, live API tokens, real user data or personal information.
Use placeholder tokens and a local test database. If a credential may already be exposed, rotate it
before or alongside the report; do not wait for a fix.

We will acknowledge a report, investigate, and coordinate a fix and disclosure with the reporter.
Please allow time for a patch before publishing details.

## Security model and operational rules

- **No public registration.** Full mode creates the first admin at startup from `ADMIN_*` only when no
  admin exists. Admin and user passwords are hashed with Argon2id and must be 8–128 characters (and
  not equal the username). The bootstrap admin keeps the environment `ADMIN_PASSWORD` and logs in
  directly; passwords set by an admin (temporary user password or admin password reset) force a
  change at first login.
- **Secrets stay out of the frontend.** `frontend/.env` is public in the browser; never put secrets
  there. Only the backend holds `SIMKL_CLIENT_ID`, database credentials, `ADMIN_PASSWORD` and token
  material. `.env` files are ignored by Git; templates contain placeholders only. See
  [docs/ENVIRONMENT.md](docs/ENVIRONMENT.md) for the complete mode-by-mode variable reference.
- **Sessions.** Website authentication uses opaque HttpOnly, Secure-in-production, SameSite=Lax
  session cookies without a `Domain` attribute. Sessions last 30 days and are renewed on authenticated
  activity so active logins stay signed in for 30 days from last use; backend restarts and deploys do
  not revoke them. CSRF tokens are returned from an endpoint, not stored in readable cookies.
  State-changing `/api` requests check both the exact `FRONTEND_URL` Origin and the CSRF token.
  Unknown/expired sessions are rejected server-side.
- **External API tokens.** Tokens use the `tml_` prefix, are stored only as SHA-256 hashes with a
  short display prefix, are accepted only in the `Authorization: Bearer` header (never in URLs), and
  require expiry (30, 90 or 365 days). Users can hold at most 5 active tokens. `users.api_access_enabled`
  is false by default and is checked in PostgreSQL on every API request. Turning it off blocks all of
  that user's existing tokens immediately. Admin roles grant no extra power through `/api/v1`, and
  website cookies never authenticate `/api/v1`.
- **Separation.** Website API (`/api`) and external API (`/api/v1`) use separate auth methods, CORS
  policies, CSRF rules and rate limits. External CORS never allows credentials; allowed origins are
  configured explicitly with `PUBLIC_API_CORS_ORIGINS`, never `*`.
- **Rate limits and proxies.** Login attempts, failed token attempts, and per-token/per-user API
  reads and writes are rate-limited with `Retry-After` responses. Bind to loopback by default and
  terminate TLS at a trusted reverse proxy in production. Forwarding headers are trusted only from
  `TRUSTED_PROXIES`; do not expose the backend directly to untrusted networks over plain HTTP.
- **Browser hardening.** Production frontend responses use a CSP with exact provider `frame-src`
  origins, `font-src 'self'`, a per-response nonce for Vuetify theme styles, no wildcard origins, and
  `frame-ancestors 'none'`. Provider iframes use minimal sandbox/permission attributes. HSTS is
  emitted in production when the frontend URL is HTTPS.
- **Simkl.** The Simkl client ID is backend-only, never logged, never returned by an API, and never
  sent to the browser. Only Simkl's documented endpoints and rate limits are used; metadata is cached
  and attributed, not proxied through the user-data API.
- **Logging and errors.** Passwords, cookies, CSRF values, API tokens, Authorization headers and
  database connection strings are never written to logs. Responses use stable error codes without
  SQL, stack traces or secrets.
- **No video hosting.** TosMerl stores no video. Playback is through iframes/embeds from configured
  providers; third-party provider content and accounts remain governed by those providers. Report any
  CSP bypass, frame escape, or allowed-origin misconfiguration to the maintainer as above.

## Hardening checklist for operators

1. Serve full mode behind HTTPS; set `FRONTEND_URL` to the exact HTTPS website origin and
   `APP_ENV=production`.
2. Use unique strong passwords for PostgreSQL and the first admin account; never reuse template
   placeholders. Restrict `backend/.env` file permissions to the service account.
3. Keep `PUBLIC_API_ENABLED=false` until an external API client is actually needed, and enable
   `api_access_enabled` per user only when required.
4. Set `PUBLIC_API_CORS_ORIGINS` only to exact trusted browser origins; leave it empty for
   server-to-server clients.
5. Run as an unprivileged system user, bind loopback, and expose only through a reverse proxy that
   forwards HTTPS correctly. Configure `TRUSTED_PROXIES` only for that proxy.
6. Run migrations and back up PostgreSQL before upgrades; never edit an existing migration.
7. Rotate any credential that may have appeared in logs, screenshots, commits or chat. Revoke and
   replace API tokens from the user/admin token management pages or commands.
