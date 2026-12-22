//! Personal API tokens shared by the website management routes and the
//! external `/api/v1` authenticator. Only the SHA-256 hash and a short display
//! prefix are stored; the full token is returned once at creation.

use std::{collections::HashMap, net::IpAddr};

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    audit::{self, AuditEntry},
    crypto::{generate_api_token, hash_token},
    services::{map_db_error, normalize_token_name, ServiceError, MAX_ACTIVE_TOKENS},
    time::format_timestamp,
};

pub const ALL_SCOPES: [&str; 7] = [
    "profile:read",
    "favorites:read",
    "favorites:write",
    "categories:read",
    "categories:write",
    "progress:read",
    "progress:write",
];

pub const READ_ONLY_SCOPES: [&str; 4] = [
    "profile:read",
    "favorites:read",
    "categories:read",
    "progress:read",
];

pub const TOKEN_PREFIX: &str = "tml_";
pub const TOKEN_TOTAL_LENGTH: usize = 47;
pub const VALID_EXPIRY_DAYS: [u16; 3] = [30, 90, 365];

#[derive(Debug, Clone)]
pub struct ApiTokenRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub prefix: String,
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub request_count: i64,
    pub status: String,
}

impl ApiTokenRecord {
    /// Website `TokenMeta` shape (never includes the token or its hash).
    pub fn to_website_json(&self) -> Value {
        json!({
            "id": self.id.to_string(),
            "name": self.name,
            "prefix": self.prefix,
            "scopes": self.scopes,
            "created_at": format_timestamp(self.created_at),
            "expires_at": format_timestamp(self.expires_at),
            "last_used_at": self.last_used_at.map(format_timestamp),
            "revoked_at": self.revoked_at.map(format_timestamp),
            "status": self.status,
        })
    }
}

#[derive(Debug, Clone)]
pub struct CreatedToken {
    pub token: String,
    pub meta: ApiTokenRecord,
}

/// Audit actor for token mutations (website session user or admin).
pub struct TokenActor<'a> {
    pub actor_type: &'a str,
    pub actor_user_id: Option<Uuid>,
    pub actor_label: &'a str,
    pub ip: Option<IpAddr>,
}

#[derive(Debug, Clone)]
pub struct ApiPrincipal {
    pub user_id: Uuid,
    pub username: String,
    pub locale: String,
    pub credential_id: Uuid,
    pub token_name: String,
    pub scopes: Vec<String>,
    pub auth_kind: &'static str,
    pub expires_at: DateTime<Utc>,
}

impl ApiPrincipal {
    pub fn token_id(&self) -> Uuid {
        self.credential_id
    }

    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|held| held == scope)
    }
}

pub fn status_for(
    revoked_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> &'static str {
    if revoked_at.is_some() {
        "revoked"
    } else if expires_at <= now {
        "expired"
    } else {
        "active"
    }
}

/// Canonical token format: `tml_` followed by 43 base64url characters.
pub fn is_valid_token_format(raw: &str) -> bool {
    if raw.len() != TOKEN_TOTAL_LENGTH {
        return false;
    }
    let Some(rest) = raw.strip_prefix(TOKEN_PREFIX) else {
        return false;
    };
    rest.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn canonical_scopes(scopes: impl IntoIterator<Item = String>) -> Vec<String> {
    let present: Vec<String> = scopes.into_iter().collect();
    ALL_SCOPES
        .iter()
        .filter(|scope| present.iter().any(|value| value == *scope))
        .map(|scope| scope.to_string())
        .collect()
}

fn normalize_scopes(raw: Option<Vec<String>>) -> Result<Vec<String>, ServiceError> {
    match raw {
        None => Ok(READ_ONLY_SCOPES.iter().map(|s| s.to_string()).collect()),
        Some(list) => {
            if list.is_empty() {
                return Err(ServiceError::validation(
                    "scopes",
                    "scopes must contain at least one canonical scope",
                ));
            }
            for scope in &list {
                if !ALL_SCOPES.contains(&scope.as_str()) {
                    return Err(ServiceError::validation(
                        "scopes",
                        "scopes contains an unknown scope",
                    ));
                }
            }
            Ok(canonical_scopes(list))
        }
    }
}

#[derive(Debug, FromRow)]
struct TokenDbRow {
    id: Uuid,
    user_id: Uuid,
    name: String,
    display_prefix: String,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
    request_count: i64,
    created_at: DateTime<Utc>,
}

const TOKEN_COLUMNS: &str = r#"
    id, user_id, name, display_prefix, expires_at, revoked_at,
    last_used_at, request_count, created_at
"#;

async fn load_scopes(conn: &mut PgConnection, token_id: Uuid) -> Result<Vec<String>, sqlx::Error> {
    let scopes: Vec<String> =
        sqlx::query_scalar("SELECT scope FROM api_token_scopes WHERE token_id = $1")
            .bind(token_id)
            .fetch_all(&mut *conn)
            .await?;
    Ok(canonical_scopes(scopes))
}

fn record_from_row(row: TokenDbRow, scopes: Vec<String>, now: DateTime<Utc>) -> ApiTokenRecord {
    ApiTokenRecord {
        id: row.id,
        user_id: row.user_id,
        name: row.name,
        prefix: row.display_prefix,
        scopes,
        created_at: row.created_at,
        expires_at: row.expires_at,
        last_used_at: row.last_used_at,
        revoked_at: row.revoked_at,
        request_count: row.request_count,
        status: status_for(row.revoked_at, row.expires_at, now).to_string(),
    }
}

/// Create a token for `owner_user_id`. Enforces mode flag, user access flag,
/// expiry choices, canonical scopes and the five-active-token limit. Writes an
/// audit record in the same transaction (never includes the raw token).
#[allow(clippy::too_many_arguments)]
pub async fn create_token(
    pool: &PgPool,
    owner_user_id: Uuid,
    raw_name: &str,
    scopes: Option<Vec<String>>,
    expires_in_days: u16,
    public_api_enabled: bool,
    actor: &TokenActor<'_>,
    action: &str,
) -> Result<CreatedToken, ServiceError> {
    if !public_api_enabled {
        return Err(ServiceError::PublicApiDisabled);
    }
    let name = normalize_token_name(raw_name)?;
    if !VALID_EXPIRY_DAYS.contains(&expires_in_days) {
        return Err(ServiceError::validation(
            "expires_in_days",
            "expires_in_days must be 30, 90 or 365",
        ));
    }
    let scopes = normalize_scopes(scopes)?;

    let mut tx = pool.begin().await?;
    let user: Option<(String, bool, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT username, api_access_enabled, disabled_at FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(owner_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((username, api_access_enabled, disabled_at)) = user else {
        return Err(ServiceError::UserNotFound);
    };
    if disabled_at.is_some() {
        return Err(ServiceError::UserDisabled);
    }
    if !api_access_enabled {
        return Err(ServiceError::ApiAccessDisabled);
    }

    let active_count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM api_tokens
        WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()
        "#,
    )
    .bind(owner_user_id)
    .fetch_one(&mut *tx)
    .await?;
    if active_count >= MAX_ACTIVE_TOKENS {
        return Err(ServiceError::TokenLimitReached);
    }

    let (raw_token, token_hash, prefix) = generate_api_token();
    let days = i32::from(expires_in_days);
    let row = sqlx::query_as::<_, TokenDbRow>(sqlx::AssertSqlSafe(format!(
        r#"
        INSERT INTO api_tokens (user_id, name, token_hash, display_prefix, expires_at)
        VALUES ($1, $2, $3, $4, now() + make_interval(days => $5::int))
        RETURNING {TOKEN_COLUMNS}
        "#
    )))
    .bind(owner_user_id)
    .bind(&name)
    .bind(&token_hash)
    .bind(&prefix)
    .bind(days)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_db_error)?;

    for scope in &scopes {
        sqlx::query("INSERT INTO api_token_scopes (token_id, scope) VALUES ($1, $2)")
            .bind(row.id)
            .bind(scope)
            .execute(&mut *tx)
            .await?;
    }

    let token_id_text = row.id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: actor.actor_type,
            actor_user_id: actor.actor_user_id,
            actor_label: actor.actor_label,
            action,
            target_type: Some("token"),
            target_user_id: Some(owner_user_id),
            target_label: Some(&username),
            target_id: Some(&token_id_text),
            metadata: json!({
                "token_id": row.id,
                "name": name,
                "scopes": scopes,
                "expires_in_days": expires_in_days
            }),
            ip: actor.ip,
        },
    )
    .await?;

    tx.commit().await?;
    let meta = record_from_row(row, scopes, Utc::now());
    Ok(CreatedToken {
        token: raw_token,
        meta,
    })
}

/// List all of a user's tokens (including expired and revoked) newest first.
pub async fn list_tokens(
    pool: &PgPool,
    owner_user_id: Uuid,
) -> Result<Vec<ApiTokenRecord>, ServiceError> {
    let mut conn = pool.acquire().await?;
    let rows = sqlx::query_as::<_, TokenDbRow>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {TOKEN_COLUMNS}
        FROM api_tokens
        WHERE user_id = $1
        ORDER BY created_at DESC, id
        "#
    )))
    .bind(owner_user_id)
    .fetch_all(&mut *conn)
    .await?;

    let scope_rows: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT s.token_id, s.scope
        FROM api_token_scopes s
        JOIN api_tokens t ON t.id = s.token_id
        WHERE t.user_id = $1
        "#,
    )
    .bind(owner_user_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut scope_map: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (token_id, scope) in scope_rows {
        scope_map.entry(token_id).or_default().push(scope);
    }
    let now = Utc::now();
    Ok(rows
        .into_iter()
        .map(|row| {
            let scopes = canonical_scopes(scope_map.remove(&row.id).unwrap_or_default());
            record_from_row(row, scopes, now)
        })
        .collect())
}

#[derive(FromRow)]
struct TokenWithUserRow {
    username: String,
    #[sqlx(flatten)]
    token: TokenDbRow,
}

/// Rename one of the owner's non-revoked tokens.
pub async fn rename_token(
    pool: &PgPool,
    owner_user_id: Uuid,
    token_id: Uuid,
    raw_name: &str,
    actor: &TokenActor<'_>,
    action: &str,
) -> Result<ApiTokenRecord, ServiceError> {
    let name = normalize_token_name(raw_name)?;

    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, TokenWithUserRow>(
        r#"
        SELECT t.id, t.user_id, t.name, t.display_prefix, t.expires_at,
               t.revoked_at, t.last_used_at, t.request_count, t.created_at,
               u.username
        FROM api_tokens t
        JOIN users u ON u.id = t.user_id
        WHERE t.id = $1 AND t.user_id = $2
        FOR UPDATE OF t
        "#,
    )
    .bind(token_id)
    .bind(owner_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = row else {
        return Err(ServiceError::TokenNotFound);
    };
    if existing.token.revoked_at.is_some() {
        return Err(ServiceError::TokenNotFound);
    }

    let updated = sqlx::query_as::<_, TokenDbRow>(sqlx::AssertSqlSafe(format!(
        r#"
        UPDATE api_tokens SET name = $2
        WHERE id = $1
        RETURNING {TOKEN_COLUMNS}
        "#
    )))
    .bind(token_id)
    .bind(&name)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_db_error)?;
    let scopes = load_scopes(&mut tx, token_id).await?;

    let token_id_text = token_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: actor.actor_type,
            actor_user_id: actor.actor_user_id,
            actor_label: actor.actor_label,
            action,
            target_type: Some("token"),
            target_user_id: Some(owner_user_id),
            target_label: Some(&existing.username),
            target_id: Some(&token_id_text),
            metadata: json!({
                "token_id": token_id,
                "name": name
            }),
            ip: actor.ip,
        },
    )
    .await?;

    tx.commit().await?;
    Ok(record_from_row(updated, scopes, Utc::now()))
}

/// Revoke one of the owner's tokens. Idempotent for an already revoked token.
pub async fn revoke_own_token(
    pool: &PgPool,
    owner_user_id: Uuid,
    token_id: Uuid,
    actor: &TokenActor<'_>,
    action: &str,
) -> Result<(), ServiceError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, TokenWithUserRow>(
        r#"
        SELECT t.id, t.user_id, t.name, t.display_prefix, t.expires_at,
               t.revoked_at, t.last_used_at, t.request_count, t.created_at,
               u.username
        FROM api_tokens t
        JOIN users u ON u.id = t.user_id
        WHERE t.id = $1 AND t.user_id = $2
        FOR UPDATE OF t
        "#,
    )
    .bind(token_id)
    .bind(owner_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = row else {
        return Err(ServiceError::TokenNotFound);
    };
    let already_revoked = existing.token.revoked_at.is_some();

    sqlx::query(
        "UPDATE api_tokens SET revoked_at = COALESCE(revoked_at, clock_timestamp()) WHERE id = $1",
    )
    .bind(token_id)
    .execute(&mut *tx)
    .await?;

    let token_id_text = token_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: actor.actor_type,
            actor_user_id: actor.actor_user_id,
            actor_label: actor.actor_label,
            action,
            target_type: Some("token"),
            target_user_id: Some(owner_user_id),
            target_label: Some(&existing.username),
            target_id: Some(&token_id_text),
            metadata: json!({
                "token_id": token_id,
                "already_revoked": already_revoked
            }),
            ip: actor.ip,
        },
    )
    .await?;

    tx.commit().await?;
    Ok(())
}

/// Admin revoke helper: revoke any user's token by id and audit it.
pub async fn revoke_token_admin(
    pool: &PgPool,
    token_id: Uuid,
    actor: &TokenActor<'_>,
    action: &str,
) -> Result<ApiTokenRecord, ServiceError> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query_as::<_, TokenWithUserRow>(
        r#"
        SELECT t.id, t.user_id, t.name, t.display_prefix, t.expires_at,
               t.revoked_at, t.last_used_at, t.request_count, t.created_at,
               u.username
        FROM api_tokens t
        JOIN users u ON u.id = t.user_id
        WHERE t.id = $1
        FOR UPDATE OF t
        "#,
    )
    .bind(token_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = row else {
        return Err(ServiceError::TokenNotFound);
    };
    let already_revoked = existing.token.revoked_at.is_some();

    let updated = sqlx::query_as::<_, TokenDbRow>(sqlx::AssertSqlSafe(format!(
        r#"
        UPDATE api_tokens
        SET revoked_at = COALESCE(revoked_at, clock_timestamp())
        WHERE id = $1
        RETURNING {TOKEN_COLUMNS}
        "#
    )))
    .bind(token_id)
    .fetch_one(&mut *tx)
    .await?;
    let scopes = load_scopes(&mut tx, token_id).await?;

    let token_id_text = token_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: actor.actor_type,
            actor_user_id: actor.actor_user_id,
            actor_label: actor.actor_label,
            action,
            target_type: Some("token"),
            target_user_id: Some(existing.token.user_id),
            target_label: Some(&existing.username),
            target_id: Some(&token_id_text),
            metadata: json!({
                "token_id": token_id,
                "already_revoked": already_revoked
            }),
            ip: actor.ip,
        },
    )
    .await?;

    tx.commit().await?;
    Ok(record_from_row(updated, scopes, Utc::now()))
}

pub async fn get_api_access_enabled(pool: &PgPool, user_id: Uuid) -> Result<bool, ServiceError> {
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT api_access_enabled FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    enabled.ok_or(ServiceError::UserNotFound)
}

#[derive(FromRow)]
struct AuthRow {
    token_id: Uuid,
    user_id: Uuid,
    token_name: String,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    username: String,
    locale: String,
    api_access_enabled: bool,
    disabled_at: Option<DateTime<Utc>>,
    expired: bool,
}

/// Authenticate a raw bearer token against PostgreSQL on every request.
/// Order: unknown token, then revoked, expired, disabled user, API access.
pub async fn authenticate_token(
    pool: &PgPool,
    raw_token: &str,
) -> Result<ApiPrincipal, ServiceError> {
    if !is_valid_token_format(raw_token) {
        return Err(ServiceError::TokenInvalid);
    }
    let token_hash = hash_token(raw_token);
    let row = sqlx::query_as::<_, AuthRow>(
        r#"
        SELECT t.id AS token_id, t.user_id, t.name AS token_name, t.expires_at,
               t.revoked_at, u.username, u.locale, u.api_access_enabled,
               u.disabled_at,
               (t.expires_at <= now()) AS expired
        FROM api_tokens t
        JOIN users u ON u.id = t.user_id
        WHERE t.token_hash = $1
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Err(ServiceError::TokenInvalid);
    };
    if row.revoked_at.is_some() {
        return Err(ServiceError::TokenRevoked);
    }
    if row.expired {
        return Err(ServiceError::TokenExpired);
    }
    if row.disabled_at.is_some() {
        return Err(ServiceError::UserDisabled);
    }
    if !row.api_access_enabled {
        return Err(ServiceError::ApiAccessDisabled);
    }

    let mut conn = pool.acquire().await?;
    let scopes = load_scopes(&mut conn, row.token_id).await?;
    Ok(ApiPrincipal {
        user_id: row.user_id,
        username: row.username,
        locale: row.locale,
        credential_id: row.token_id,
        token_name: row.token_name,
        scopes,
        auth_kind: "personal_token",
        expires_at: row.expires_at,
    })
}

/// Increment the token request counter and update `last_used_at`, throttled
/// to at most once per 60 seconds.
pub async fn record_token_use(pool: &PgPool, token_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        UPDATE api_tokens
        SET request_count = request_count + 1,
            last_used_at = CASE
                WHEN last_used_at IS NULL
                  OR last_used_at <= clock_timestamp() - interval '60 seconds'
                THEN clock_timestamp()
                ELSE last_used_at
            END
        WHERE id = $1
        "#,
    )
    .bind(token_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Validate expiry days helper for site handlers/tests.
pub fn expires_at_from_days(now: DateTime<Utc>, days: u16) -> DateTime<Utc> {
    now + Duration::days(i64::from(days))
}
