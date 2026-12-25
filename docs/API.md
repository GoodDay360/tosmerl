# TosMerl external user-data API

Base path: `/api/v1` (for example `https://api.example.com/api/v1` locally:
`http://localhost:8080/api/v1`). The same guide is the source for the authenticated in-app docs
page in full mode; `tosmerl-server openapi` prints the matching OpenAPI 3.1 document
(`docs/openapi.yaml`).

This API lets other applications read and sync a TosMerl user's **favorites**, **categories** and
**watch progress**. It returns IDs, media type and that user's data only. It never proxies Simkl
metadata (no titles, descriptions, posters, ratings or genres) and never calls Simkl. It is available
in both server modes:

- `full`: user tokens are managed on the user's API page in the website.
- `sync-only`: only `/api/v1` and `/health` exist; user tokens are managed with the server commands.

All responses are JSON (UTF-8). Resource IDs are strings in JSON; user-facing entities use UUID
strings (for example categories, progress items and tokens), while `title_ref` uses the `simkl:`
namespace. Timestamps are RFC 3339 UTC with millisecond precision, for example
`2026-12-22T12:00:00.000Z`.

## 1. Access control and tokens

External API access is **off by default for every user, including admins**. An admin enables or
disables it per user from the admin dashboard or with a server command. Users can see their own
status but cannot enable it themselves. Access is checked in PostgreSQL on **every** request, not
only when a token is created. Disabling access immediately blocks all of that user's existing tokens
with HTTP 403 `API_ACCESS_DISABLED`; it does not affect normal website use.

- Tokens use the prefix `tml_` and are accepted only in `Authorization: Bearer <token>`, never in a
  URL, query string, form, log or error. A website session cookie cannot authenticate `/api/v1`.
- Each token has required scopes and a required expiry of **30, 90 or 365 days**.
- A user can hold at most **5 active tokens**. Scopes default to the read-only set when omitted.
- Show the full token once. Only its SHA-256 hash and a short display prefix are stored. Last-used
  time and request count are visible to the owner/admin; admins never see a full token.
- A token reaches only its owner's data. Admin role gives no extra power through this API.
- Revoke a token immediately by id; revoking does not delete existing favorites, categories or
  progress.

### Token management in full mode

`GET /api/user/api-access` reports `{ "enabled": true | false }` for the logged-in user. If enabled,
the user's API page can create, rename, list and revoke tokens (website session + CSRF):

```http
POST /api/user/tokens
Content-Type: application/json

{"name":"sync-script","scopes":["profile:read","favorites:read","favorites:write"],"expires_in_days":90}
```

The response contains the token once: `{ "token": "tml_<shown once>", "token_meta": { ... } }`.
`scopes` may be omitted for the read-only defaults. `expires_in_days` must be `30`, `90` or `365`.
If `PUBLIC_API_ENABLED=false` the endpoint returns 403 `PUBLIC_API_DISABLED`; if the user's access is
off it returns 403 `API_ACCESS_DISABLED`.

### Token management in sync-only mode (and for CLI admins)

The commands work in either mode, prompt for passwords from the terminal when needed, and record
every action in the audit log. Run them from the backend directory or with the installed binary;
they load database settings and run migrations automatically:

```bash
# create a user without a password, or omit the blank prompt to set one
./tosmerl-server user create alice
# enable API access for that user
./tosmerl-server api-access enable alice
# create a token; scopes may be omitted for read-only defaults; expires is required
./tosmerl-server token create alice --name sync-client --scopes favorites:read,progress:read --expires 90
# inspect metadata (never the full token or hash)
./tosmerl-server token list alice
# revoke by token id (UUID shown by token create/list)
./tosmerl-server token revoke <token-id>
```

A token created while the user is disabled or while API access is off is refused. Turning access off
with `api-access disable alice` immediately blocks existing tokens. `PUBLIC_API_ENABLED=false` in
full mode unmounts `/api/v1` entirely (404); `sync-only` refuses to start with that setting.

### Authentication examples

```bash
export TOSMERL_TOKEN='tml_REPLACE_WITH_YOUR_TOKEN'
curl -fsS -H "Authorization: Bearer $TOSMERL_TOKEN" \
  https://api.example.com/api/v1/server
```

```javascript
// Client-side example only for a trusted private tool. Never embed a real token in public frontend code.
const BASE = 'https://api.example.com/api/v1';
const token = 'tml_REPLACE_WITH_YOUR_TOKEN';

async function api(path, { method = 'GET', body, idempotencyKey } = {}) {
  const headers = { Authorization: `Bearer ${token}`, Accept: 'application/json' };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  if (idempotencyKey) headers['Idempotency-Key'] = idempotencyKey;
  const response = await fetch(`${BASE}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) {
    const payload = await response.json().catch(() => null);
    throw new Error(`${response.status} ${payload?.error?.code ?? 'HTTP_ERROR'}`);
  }
  return response.status === 204 ? null : response.json();
}
```

Authentication failure codes: 401 `TOKEN_MISSING`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_REVOKED`;
403 `API_ACCESS_DISABLED` (turn-on required), `USER_DISABLED`, or `INSUFFICIENT_SCOPE`.

## 2. Scopes

| Scope | Grants |
|---|---|
| `profile:read` | `GET /me`; read profile identity |
| `favorites:read` | `GET /favorites` |
| `favorites:write` | `PUT`/`DELETE` favorites and `PUT /favorites/{title_ref}/categories` |
| `categories:read` | `GET /categories` |
| `categories:write` | `POST`, `PATCH`, `DELETE` categories |
| `progress:read` | `GET /progress` |
| `progress:write` | `PUT /progress`, `POST /progress/batch`, `DELETE /progress/{id}` |

`GET /server` needs a valid token but no scope. `GET /activities` needs a valid token and returns
only sections for resource types whose read scope the token holds; a token with only write scopes
gets just `server_time`. Scopes are independent: write does not imply read. Missing scope is 403
`INSUFFICIENT_SCOPE` with `details.required_scope`.

## 3. `title_ref`, IDs and resource rules

- `title_ref` is canonical `simkl:<positive integer>` such as `simkl:12345`. Only the `simkl`
  namespace is accepted today; malformed refs return 400 `TITLE_REF_INVALID`. `type` is `movie`,
  `tv` or `anime`.
- `ids` in responses contains `simkl` plus other known IDs when already stored by the full website
  (for example `imdb`, `tmdb`, `tvdb`, `mal`, `anilist`). In `sync-only` mode only the `simkl` ID is
  known and stored; no title, description, poster or other metadata is stored or returned. Reading
  `ids` never triggers a Simkl call in `/api/v1`.
- Favorites are keyed by `title_ref` per user (the `type` is stored with it). Creating the same
  favorite again is idempotent; a conflicting `type` for an existing `title_ref` is 409
  `TITLE_TYPE_CONFLICT`.
- Every user gets a **Default** category automatically. It has `is_default: true` and a canonical
  stored name `Default`; localized UIs should display their own label when `is_default` is true and
  must not rename or delete it (403 `CATEGORY_DEFAULT_IMMUTABLE`). Custom category names are stored
  as entered, trimmed/NFC, unique per user ignoring case, 1–50 Unicode characters. There can be at
  most **100 active categories per user including Default**; duplicate names and over-limit creates
  return 409 `CATEGORY_NAME_CONFLICT` / `CATEGORY_LIMIT_REACHED`.
- A favorite can belong to zero or more categories (many-to-many). One-click adding assigns the
  Default category on creation; `PUT /favorites/{title_ref}/categories` replaces memberships with the
  supplied array (an empty array means uncategorized). Favorites with no category are returned by
  the `uncategorized=true` filter, which is a filter, not a category. Deleting a category removes its
  memberships and bumps affected favorites' `updated_at`; it never deletes favorites.
- Progress is keyed by `(user, title_ref, season, episode)`, independent of playback provider. For
  `movie`, omit `season` and `episode`. For `tv` and `anime`, `season` is `0..9999` (0 = specials)
  and `episode` is `1..99999`. Position is in seconds (`>= 0`); duration is `> 0` or null when
  unknown. Watched is `true` when explicitly `watched: true`, `false` when explicitly `watched: false`
  (manual unwatch), and otherwise `true` when a known duration gives
  `position_seconds / duration_seconds >= 0.9`.
- Progress writes include client `client_updated_at`. A timestamp more than 5 minutes in the future
  is rejected 422 `CLIENT_TIMESTAMP_FUTURE`. An update older than the stored accepted client
  timestamp is ignored and returns 200 with `applied: false` and the current record. Server
  `updated_at` always comes from the database clock, never the client.

Playback resolution is a full-mode website feature and is not exposed through `/api/v1`. The
built-in `personal_library` provider (admin-mapped direct HTML5 URL or local path; disabled until an
admin enables it and attests rights) and frameXTV are resolved only by the website API; when no
provider is playable, the website falls back to **Where to watch** links from stored Simkl data and
non-playable provider mappings, then **Not available**.

## 4. Pagination, incremental sync and tombstones

All list endpoints (`GET /favorites`, `GET /categories`, `GET /progress`) support:

- `limit`: default **50**, maximum **100** (integer `1..100`).
- `cursor`: opaque cursor returned as `next_cursor` by the previous page. Never construct a cursor
  yourself. Reusing a cursor with changed filters/endpoint returns 400 `INVALID_CURSOR`.
- `updated_since`: RFC 3339 timestamp, inclusive lower bound (`updated_at >= updated_since`).

Responses have `{ "items": [...], "next_cursor": "..." | null, "has_more": true | false }`. Items are
ordered ascending by `(updated_at, id)`. Without `updated_since`, lists return active rows only. With
`updated_since`, deleted rows are included as tombstones (`"deleted": true`) in the same ordered
stream. A full sync followed by incremental syncs is:

1. `GET /activities` once to establish a baseline time.
2. Fetch each list without `updated_since`, following `next_cursor` until `has_more` is false.
3. Poll `GET /activities`; when a section's `updated_at` is newer, call that list with
   `updated_since=<last activities value>` and follow `next_cursor`.
4. Apply active items as upserts and `deleted: true` items as deletes by their key (`title_ref` for
   favorites; `id` for categories/progress).

`updated_since` is inclusive so a row sharing a microsecond with the previous activity timestamp is
never missed. Clients may receive the boundary row again; upsert it. Tombstones are retained while
the user exists. Re-creating a deleted favorite replaces its tombstone so active and tombstoned
records never coexist for one favorite. Category and progress IDs are never reused. Deleting a
category emits its tombstone and bumps the `updated_at` of affected favorites so their memberships
also converge.

## 5. Idempotency keys

`POST` requests accept an optional `Idempotency-Key` header: 1–128 characters from
`[A-Za-z0-9._:-]`. It is supported on `POST /categories` and `POST /progress/batch`. Bad format is
400 `INVALID_IDEMPOTENCY_KEY`.

- Keys are scoped to the user, method and path. The request body is hashed.
- A retry with the same key and identical body within 24 hours returns the stored successful
  response with header `Idempotency-Replayed: true`. A different body for the same key returns 409
  `IDEMPOTENCY_CONFLICT`. A currently running duplicate returns 409 `IDEMPOTENCY_IN_PROGRESS` with
  `Retry-After: 1` (retry after a short delay).
- Only successful responses are stored; validation failures can be corrected and retried with the
  same key. Do not reuse one key for different operations.

## 6. Errors, limits, rate limits and CORS

Every error uses one envelope:

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "message": "Request validation failed",
    "details": { "field": "expires_in_days" }
  }
}
```

`code` is stable; `message` is an English developer fallback and is not localizable UI copy.
`details` may be null, an object or field errors. `X-Request-Id` is returned as a header.

| HTTP | Stable codes |
|---|---|
| 400 | `INVALID_REQUEST`, `INVALID_QUERY`, `INVALID_CURSOR`, `TITLE_REF_INVALID`, `INVALID_IDEMPOTENCY_KEY` |
| 401 | `TOKEN_MISSING`, `TOKEN_INVALID`, `TOKEN_EXPIRED`, `TOKEN_REVOKED` |
| 403 | `API_ACCESS_DISABLED`, `USER_DISABLED`, `INSUFFICIENT_SCOPE`, `ORIGIN_NOT_ALLOWED`, `CATEGORY_DEFAULT_IMMUTABLE` |
| 404 | `NOT_FOUND`, `FAVORITE_NOT_FOUND`, `CATEGORY_NOT_FOUND`, `PROGRESS_NOT_FOUND` |
| 405 | `METHOD_NOT_ALLOWED` |
| 409 | `TITLE_TYPE_CONFLICT`, `CATEGORY_NAME_CONFLICT`, `CATEGORY_LIMIT_REACHED`, `IDEMPOTENCY_CONFLICT`, `IDEMPOTENCY_IN_PROGRESS` |
| 413 | `PAYLOAD_TOO_LARGE` |
| 415 | `UNSUPPORTED_MEDIA_TYPE` |
| 422 | `VALIDATION_ERROR`, `CLIENT_TIMESTAMP_FUTURE` |
| 429 | `RATE_LIMITED` (with `Retry-After`) |
| 500 | `INTERNAL_ERROR` |

Internal errors never expose SQL, stack traces or secrets. Error responses contain no tokens.
Requests reject unknown JSON fields. Request bodies are `application/json` (415 otherwise).

Fixed limits:

- body: 64 KiB per request; `POST /progress/batch`: 256 KiB
- URL/query: 2048 bytes; header block: 16 KiB
- `title_ref`: up to 64 bytes; category/token names: up to 50 Unicode code points
- `category_ids` per favorite: up to 100; batch items: 1–100; active categories: up to 100 including
  Default; active tokens per user: up to 5
- batch item payloads follow the same progress validation rules as `PUT /progress`

Rate limits (configurable on the server; defaults shown):

- Each request is checked against both a **per-token** and a **per-user** limit.
- Reads (`GET`, `HEAD`): **60 per minute** per token and **60 per minute** per user.
- Writes (`POST`, `PUT`, `PATCH`, `DELETE`): **20 per minute** per token and **20 per minute** per user.
- Failed token attempts are additionally limited per client IP: **20 per minute**.
- Exceeding a limit returns HTTP 429 with integer `Retry-After` seconds and code `RATE_LIMITED`.
  Dashboard/website session traffic has a separate login limiter and does not consume these buckets.

CORS for `/api/v1`:

- Allowed browser origins are configured by the operator with `PUBLIC_API_CORS_ORIGINS` (exact
  origins; default none). Wildcards are rejected; credentials are never allowed
  (`Access-Control-Allow-Credentials` is never sent). Cookies are never read or issued.
- Allowed CORS headers: `Authorization`, `Content-Type`, `Idempotency-Key`; exposed headers:
  `Retry-After`, `Idempotency-Replayed`. `OPTIONS` preflight does not require a token. An unlisted
  `Origin` returns 403 `ORIGIN_NOT_ALLOWED`. Requests without `Origin` are for non-browser clients.
- If a browser needs this API, ask the host to add the exact origin to `PUBLIC_API_CORS_ORIGINS`
  (and in sync-only mode also in `backend/.env`). Never use a wildcard.

## 7. Endpoint reference

All relative paths below are under `/api/v1`. Every endpoint requires a valid bearer token. Common
auth/scope/rate-limit errors apply to every endpoint and are not repeated in each row.

### `GET /server`

No scope. Returns version, active server mode and limits. This endpoint also requires a token.

```bash
curl -fsS -H "Authorization: Bearer $TOSMERL_TOKEN" https://api.example.com/api/v1/server
```

```json
{
  "name": "TosMerl",
  "version": "0.1.0",
  "mode": "full",
  "features": {
    "website": true,
    "simkl": true,
    "providers": true,
    "admin_dashboard": true,
    "external_api": true
  },
  "scopes": [
    "profile:read", "favorites:read", "favorites:write",
    "categories:read", "categories:write", "progress:read", "progress:write"
  ],
  "limits": { "limit_default": 50, "limit_max": 100, "batch_max": 100 }
}
```

In `sync-only`, `website`, `simkl`, `providers` and `admin_dashboard` are `false`; `mode` is
`"sync-only"`.

### `GET /me`

Scope: `profile:read`. `curl -fsS -H "Authorization: Bearer $TOSMERL_TOKEN"
https://api.example.com/api/v1/me` returns:

```json
{
  "user": { "id": "00000000-0000-4000-8000-000000000001", "username": "alice", "locale": "en" },
  "token": {
    "id": "00000000-0000-4000-8000-000000000004",
    "name": "sync-client",
    "scopes": ["profile:read", "favorites:read", "favorites:write"],
    "expires_at": "2027-03-22T12:00:00.000Z"
  }
}
```

Admin role is not shown or useful here; only token scopes apply.

### `GET /activities`

Scope: any valid token; at least one read scope is not required. Returns last-changed timestamps
(including tombstones). Only sections for read scopes held are included; a write-only token receives
`server_time` only.

```bash
curl -fsS -H "Authorization: Bearer $TOSMERL_TOKEN" \
  https://api.example.com/api/v1/activities
```

```json
{
  "server_time": "2026-12-22T12:00:00.000Z",
  "favorites": { "updated_at": "2026-12-22T11:59:10.125Z" },
  "categories": { "updated_at": "2026-12-21T18:00:00.000Z" },
  "progress": { "updated_at": null }
}
```

### `GET /favorites`

Scope: `favorites:read`. Query: `type` (`movie|tv|anime`), `category` (category UUID), `uncategorized`
(`true|false`), `updated_since`, `limit`, `cursor`. `category` and `uncategorized=true` cannot be
combined (400 `INVALID_QUERY`). A category id that is not owned/active returns 404
`CATEGORY_NOT_FOUND`. With `updated_since`, items can be active favorites or tombstones.

```bash
curl -fsS -G -H "Authorization: Bearer $TOSMERL_TOKEN" \
  --data-urlencode "type=movie" --data-urlencode "limit=50" \
  "https://api.example.com/api/v1/favorites"
```

```json
{
  "items": [
    {
      "title_ref": "simkl:1959961",
      "type": "movie",
      "ids": { "simkl": "1959961", "imdb": "tt21357150", "tmdb": "1003596" },
      "category_ids": ["00000000-0000-4000-8000-000000000012"],
      "created_at": "2026-12-20T10:00:00.000Z",
      "updated_at": "2026-12-20T10:00:00.000Z"
    }
  ],
  "next_cursor": null,
  "has_more": false
}
```

Tombstone item:

```json
{
  "title_ref": "simkl:1959961",
  "type": "movie",
  "deleted": true,
  "deleted_at": "2026-12-22T11:59:10.125Z",
  "updated_at": "2026-12-22T11:59:10.125Z"
}
```

### `PUT /favorites/{title_ref}`

Scope: `favorites:write`. Body `{ "type": "movie" | "tv" | "anime" }`. Creates the favorite with the
Default category if absent, or returns the existing favorite without resetting categories; 200
`Favorite`. Invalid `title_ref` is 400 `TITLE_REF_INVALID`; conflicting existing type is 409
`TITLE_TYPE_CONFLICT`.

```bash
curl -fsS -X PUT -H "Authorization: Bearer $TOSMERL_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"type":"movie"}' \
  https://api.example.com/api/v1/favorites/simkl:1959961
```

### `DELETE /favorites/{title_ref}`

Scope: `favorites:write`. Deletes the favorite and its category memberships, keeps categories, and
records a tombstone. Returns 204 on success; 404 `FAVORITE_NOT_FOUND` if it is not present.

```bash
curl -fsS -o /dev/null -X DELETE -H "Authorization: Bearer $TOSMERL_TOKEN" \
  https://api.example.com/api/v1/favorites/simkl:1959961
```

### `PUT /favorites/{title_ref}/categories`

Scope: `favorites:write`. Body `{ "category_ids": ["<category-uuid>", "<category-uuid>"] }` (0–100
unique ids of the user's active categories). Replaces all memberships atomically; `[]` makes the
favorite uncategorized. The favorite must exist (404 `FAVORITE_NOT_FOUND`); any unknown/foreign
category returns 404 `CATEGORY_NOT_FOUND` and applies no changes. Returns 200 `Favorite` with updated
`category_ids` and `updated_at`.

```bash
curl -fsS -X PUT -H "Authorization: Bearer $TOSMERL_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"category_ids":["00000000-0000-4000-8000-000000000012","00000000-0000-4000-8000-000000000013"]}' \
  https://api.example.com/api/v1/favorites/simkl:1959961/categories
```

### `GET /categories`

Scope: `categories:read`. Query: `updated_since`, `limit`, `cursor`. Returns active categories and,
when `updated_since` is supplied, tombstones. Includes Default (`is_default: true`).

```bash
curl -fsS -H "Authorization: Bearer $TOSMERL_TOKEN" \
  https://api.example.com/api/v1/categories
```

```json
{
  "items": [
    {
      "id": "00000000-0000-4000-8000-000000000011", "name": "Default", "is_default": true, "sort_order": 0,
      "created_at": "2026-12-20T09:00:00.000Z", "updated_at": "2026-12-20T09:00:00.000Z"
    },
    {
      "id": "00000000-0000-4000-8000-000000000012", "name": "Watch later", "is_default": false, "sort_order": 1,
      "created_at": "2026-12-20T10:00:00.000Z", "updated_at": "2026-12-20T10:00:00.000Z"
    }
  ],
  "next_cursor": null,
  "has_more": false
}
```

### `POST /categories`

Scope: `categories:write`. Body `{ "name": "Watch later" }`. Supports `Idempotency-Key`. Returns 201
`Category`. Trimmed/NFC name 1–50 characters; case-insensitive uniqueness; Default cannot be
duplicated or modified. Errors: 409 `CATEGORY_NAME_CONFLICT`, 409 `CATEGORY_LIMIT_REACHED`, 422
`VALIDATION_ERROR`.

```bash
curl -fsS -X POST -H "Authorization: Bearer $TOSMERL_TOKEN" \
  -H "Content-Type: application/json" \
  -H "Idempotency-Key: category-watch-later-2026-12-22" \
  -d '{"name":"Watch later"}' \
  https://api.example.com/api/v1/categories
```

### `PATCH /categories/{id}`

Scope: `categories:write`. Body `{ "name"?: string, "sort_order"?: integer }` with at least one
field; unknown fields rejected. Sort order is `0..100000`. Default is immutable (403
`CATEGORY_DEFAULT_IMMUTABLE`). Returns 200 `Category`. Errors: 404 `CATEGORY_NOT_FOUND`, 409
`CATEGORY_NAME_CONFLICT`, 422 `VALIDATION_ERROR`.

```bash
curl -fsS -X PATCH -H "Authorization: Bearer $TOSMERL_TOKEN" \
  -H "Content-Type: application/json" -d '{"name":"Later","sort_order":2}' \
  https://api.example.com/api/v1/categories/00000000-0000-4000-8000-000000000012
```

### `DELETE /categories/{id}`

Scope: `categories:write`. Returns 204. Removes category memberships, bumps affected favorites,
writes a category tombstone and leaves favorites intact. Default is 403 `CATEGORY_DEFAULT_IMMUTABLE`;
unknown/foreign id is 404 `CATEGORY_NOT_FOUND`.

```bash
curl -fsS -o /dev/null -X DELETE -H "Authorization: Bearer $TOSMERL_TOKEN" \
  https://api.example.com/api/v1/categories/00000000-0000-4000-8000-000000000012
```

### `GET /progress`

Scope: `progress:read`. Query: `type`, `title_ref`, `watched` (`true|false`), `updated_since`,
`limit`, `cursor`. Filters combine with AND. Returns active rows and, with `updated_since`,
tombstones.

```bash
curl -fsS -G -H "Authorization: Bearer $TOSMERL_TOKEN" \
  --data-urlencode "title_ref=simkl:12345" --data-urlencode "watched=false" \
  "https://api.example.com/api/v1/progress"
```

```json
{
  "items": [
    {
      "id": "00000000-0000-4000-8000-000000000034",
      "title_ref": "simkl:12345",
      "type": "tv",
      "ids": { "simkl": "12345" },
      "season": 1,
      "episode": 2,
      "position_seconds": 1234.5,
      "duration_seconds": 2700,
      "watched": false,
      "client_updated_at": "2026-12-22T11:58:00.000Z",
      "created_at": "2026-12-21T20:00:00.000Z",
      "updated_at": "2026-12-22T11:58:00.250Z"
    }
  ],
  "next_cursor": null,
  "has_more": false
}
```

Tombstone item has `id`, `title_ref`, `type`, `ids`, `season`, `episode`, `deleted: true`,
`deleted_at` and `updated_at`.

### `PUT /progress`

Scope: `progress:write`. Creates or updates one item keyed by `(title_ref, season, episode)`.

Request:

```json
{
  "title_ref": "simkl:12345",
  "type": "tv",
  "season": 1,
  "episode": 2,
  "position_seconds": 1234.5,
  "duration_seconds": 2700,
  "watched": false,
  "client_updated_at": "2026-12-22T11:58:00.000Z"
}
```

Response 200:

```json
{
  "applied": true,
  "progress": {
    "id": "00000000-0000-4000-8000-000000000034",
    "title_ref": "simkl:12345",
    "type": "tv",
    "ids": { "simkl": "12345" },
    "season": 1,
    "episode": 2,
    "position_seconds": 1234.5,
    "duration_seconds": 2700,
    "watched": false,
    "client_updated_at": "2026-12-22T11:58:00.000Z",
    "created_at": "2026-12-21T20:00:00.000Z",
    "updated_at": "2026-12-22T11:58:00.250Z"
  }
}
```

Stale update response is HTTP 200 with `{"applied": false, "progress": <current>}`; inspect
`applied`. Errors: 400 `TITLE_REF_INVALID`, 409 `TITLE_TYPE_CONFLICT`, 422 `VALIDATION_ERROR`,
422 `CLIENT_TIMESTAMP_FUTURE`. For a movie use `"season": null, "episode": null` (or omit both).

```bash
curl -fsS -X PUT -H "Authorization: Bearer $TOSMERL_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "title_ref":"simkl:12345","type":"tv","season":1,"episode":2,
    "position_seconds":1234.5,"duration_seconds":2700,
    "client_updated_at":"2026-12-22T11:58:00.000Z"
  }' \
  https://api.example.com/api/v1/progress
```

### `POST /progress/batch`

Scope: `progress:write`. Body `{ "items": [ <ProgressInput>, ... ] }` with 1–100 items; body limit
256 KiB; supports `Idempotency-Key`. Each valid item applies independently; invalid items are
reported per item and do not roll back valid items. A stale item yields `ignored_stale`. Structural
errors (not an object/array, missing `items`, more than 100) are whole-request 400/422 errors; item
payload errors are inside `results`.

```bash
curl -fsS -X POST -H "Authorization: Bearer $TOSMERL_TOKEN" \
  -H "Content-Type: application/json" \
  -H "Idempotency-Key: batch-2026-12-22-001" \
  -d '{
    "items":[
      {"title_ref":"simkl:12345","type":"tv","season":1,"episode":2,"position_seconds":1234.5,"duration_seconds":2700,"client_updated_at":"2026-12-22T11:58:00.000Z"},
      {"title_ref":"simkl:1959961","type":"movie","position_seconds":10,"duration_seconds":7200,"client_updated_at":"2999-01-01T00:00:00.000Z"}
    ]
  }' \
  https://api.example.com/api/v1/progress/batch
```

```json
{
  "results": [
    {
      "index": 0, "outcome": "applied",
      "progress": { "id": "00000000-0000-4000-8000-000000000034", "title_ref": "simkl:12345", "type": "tv", "season": 1, "episode": 2, "position_seconds": 1234.5, "duration_seconds": 2700, "watched": false, "client_updated_at": "2026-12-22T11:58:00.000Z", "ids": { "simkl": "12345" }, "created_at": "2026-12-21T20:00:00.000Z", "updated_at": "2026-12-22T11:58:00.250Z" }
    },
    {
      "index": 1, "outcome": "invalid",
      "error": {
        "code": "CLIENT_TIMESTAMP_FUTURE",
        "message": "The client timestamp is more than five minutes in the future",
        "details": { "field": "client_updated_at" }
      }
    }
  ],
  "summary": { "total": 2, "applied": 1, "ignored": 0, "invalid": 1 }
}
```

`outcome` is `applied`, `ignored_stale` (with current `progress`) or `invalid` (with `error`).
`summary` contains total/applied/ignored/invalid counts.

### `DELETE /progress/{id}`

Scope: `progress:write`. Deletes the caller's one progress item, records a tombstone and returns 204.
A missing id or another user's id returns 404 `PROGRESS_NOT_FOUND`.

```bash
curl -fsS -o /dev/null -X DELETE -H "Authorization: Bearer $TOSMERL_TOKEN" \
  https://api.example.com/api/v1/progress/00000000-0000-4000-8000-000000000034
```

## 8. JavaScript examples

Using the `api()` helper from section 1, every endpoint maps to one call:

```javascript
const server = await api('/server');
const me = await api('/me');
const activities = await api('/activities');

const created = await api('/categories', {
  method: 'POST',
  idempotencyKey: 'category-later-2026-12-22',
  body: { name: 'Watch later' },
});
await api(`/categories/${created.id}`, { method: 'PATCH', body: { sort_order: 2 } });

await api('/favorites/simkl:12345', { method: 'PUT', body: { type: 'tv' } });
await api('/favorites/simkl:12345/categories', {
  method: 'PUT',
  body: { category_ids: [created.id] },
});
const favoritesPage = await api('/favorites?type=tv&limit=50');
const categoriesPage = await api('/categories?limit=50');

const progressResult = await api('/progress', {
  method: 'PUT',
  body: {
    title_ref: 'simkl:12345', type: 'tv', season: 1, episode: 2,
    position_seconds: 1250, duration_seconds: 2700,
    client_updated_at: new Date().toISOString(),
  },
});
const progressPage = await api('/progress?title_ref=simkl%3A12345&watched=false');

const batchResult = await api('/progress/batch', {
  method: 'POST',
  idempotencyKey: 'sync-batch-2026-12-22T12-00-00Z',
  body: { items: [{
    title_ref: 'simkl:12345', type: 'tv', season: 1, episode: 2,
    position_seconds: 1260, duration_seconds: 2700,
    client_updated_at: new Date().toISOString(),
  }] },
});

await api(`/progress/${progressResult.progress.id}`, { method: 'DELETE' });
await api('/favorites/simkl:12345', { method: 'DELETE' });
await api(`/categories/${created.id}`, { method: 'DELETE' });
```

## 9. JavaScript sync example

```javascript
// Assumes api() from section 1 and a token with all read/write scopes, used in a private tool.
async function fullSync() {
  const activities = await api('/activities');
  const since = activities.favorites.updated_at ?? undefined;

  // Pull changed favorites with tombstones.
  const params = new URLSearchParams({ limit: '50' });
  if (since) params.set('updated_since', since);
  let page = await api(`/favorites?${params.toString()}`);
  while (page !== null) {
    for (const item of page.items) {
      if (item.deleted) console.log('remove favorite', item.title_ref);
      else console.log('upsert favorite', item.title_ref, item.category_ids);
    }
    if (!page.next_cursor) break;
    params.set('cursor', page.next_cursor);
    page = await api(`/favorites?${params.toString()}`);
  }

  // Replace memberships of one favorite.
  const updated = await api('/favorites/simkl:12345/categories', {
    method: 'PUT',
    body: { category_ids: ['00000000-0000-4000-8000-000000000012'] },
  });
  console.log('categories now', updated.category_ids);

  // Batch progress with an idempotency key for safe retries.
  const batch = await api('/progress/batch', {
    method: 'POST',
    idempotencyKey: 'sync-batch-2026-12-22T12-00-00Z',
    body: {
      items: [{
        title_ref: 'simkl:12345', type: 'tv', season: 1, episode: 2,
        position_seconds: 1250, duration_seconds: 2700,
        client_updated_at: new Date().toISOString(),
      }],
    },
  });
  console.log(batch.summary);
}
```

Never ship a real token in public frontend JavaScript. For user-facing apps, ask the user for a
token at runtime and keep it in memory or an OS keychain; for server-to-server integrations keep it
in a server-side secret store.

## 10. OpenAPI and in-app docs

- `docs/openapi.yaml` is the OpenAPI 3.1 machine-readable contract for all 15 endpoints, with
  schemas, security scheme, scopes, limits, error envelope, and cURL/JavaScript
  `x-codeSamples` for the in-app docs page.
- `./tosmerl-server openapi` prints the same document to stdout (JSON) without needing a database;
  no logs or secrets are printed.
- Full mode has an authenticated docs page at `/api/docs/openapi.json`; the docs page requires login.
- `sync-only` has no HTTP docs route (only `/health` and `/api/v1` are registered); use this file,
  `docs/openapi.yaml`, and the `openapi` command.
- All examples use placeholders. Never copy a real Simkl client ID, admin password, database password
  or API token into documentation, screenshots, issues or commits.
