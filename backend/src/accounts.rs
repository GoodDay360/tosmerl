use std::fmt;

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    audit::{self, AuditEntry},
    crypto::{generate_api_token, hash_password, password_policy_error},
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

pub const DEFAULT_SCOPES: [&str; 4] = [
    "profile:read",
    "favorites:read",
    "categories:read",
    "progress:read",
];

#[derive(Debug)]
pub enum AccountsError {
    Database(sqlx::Error),
    UsernameInvalid(String),
    UsernameConflict(String),
    UserNotFound(String),
    UserDisabled(String),
    PasswordPolicy(String),
    Hash(String),
    PublicApiDisabled,
    ApiAccessDisabled(String),
    TokenLimitReached(String),
    TokenNotFound(String),
    TokenNameInvalid(String),
    InvalidScopes(String),
    InvalidExpiry(String),
    LastAdminProtected(String),
}

impl fmt::Display for AccountsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => write!(f, "database error: {error}"),
            Self::UsernameInvalid(reason) => write!(f, "invalid username: {reason}"),
            Self::UsernameConflict(username) => write!(f, "username already exists: {username}"),
            Self::UserNotFound(username) => write!(f, "user not found: {username}"),
            Self::UserDisabled(username) => write!(f, "user is disabled: {username}"),
            Self::PasswordPolicy(reason) => write!(f, "password policy failed: {reason}"),
            Self::Hash(reason) => write!(f, "password hashing failed: {reason}"),
            Self::PublicApiDisabled => {
                write!(f, "external API is disabled (PUBLIC_API_ENABLED=false)")
            }
            Self::ApiAccessDisabled(username) => {
                write!(f, "API access is disabled for user: {username}")
            }
            Self::TokenLimitReached(username) => {
                write!(f, "user already has 5 active API tokens: {username}")
            }
            Self::TokenNotFound(id) => write!(f, "token not found: {id}"),
            Self::TokenNameInvalid(reason) => write!(f, "invalid token name: {reason}"),
            Self::InvalidScopes(reason) => write!(f, "invalid scopes: {reason}"),
            Self::InvalidExpiry(reason) => write!(f, "invalid expiry: {reason}"),
            Self::LastAdminProtected(username) => {
                write!(
                    f,
                    "cannot remove or disable the last active admin: {username}"
                )
            }
        }
    }
}

impl std::error::Error for AccountsError {}

impl From<sqlx::Error> for AccountsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

fn map_trigger_error(error: sqlx::Error, username: &str) -> AccountsError {
    if let sqlx::Error::Database(db_error) = &error {
        let message = db_error.message();
        if message.contains("LAST_ACTIVE_ADMIN") {
            return AccountsError::LastAdminProtected(username.to_string());
        }
        if message.contains("TOKEN_LIMIT_REACHED") {
            return AccountsError::TokenLimitReached(username.to_string());
        }
        if message.contains("CATEGORY_DEFAULT_IMMUTABLE")
            || message.contains("CATEGORY_LIMIT_REACHED")
        {
            return AccountsError::Database(error);
        }
    }
    AccountsError::Database(error)
}

pub fn is_email_username(username: &str) -> bool {
    let mut parts = username.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
    {
        return false;
    }
    if domain.is_empty() || domain.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let Some(tld) = labels.last() else {
        return false;
    };
    if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

pub fn validate_username(username: &str) -> Result<(), String> {
    if username != username.trim() {
        return Err("must not have leading or trailing whitespace".to_string());
    }
    let length = username.chars().count();
    if !(3..=254).contains(&length) {
        return Err("must be 3..254 characters".to_string());
    }
    let legacy = length <= 32
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if !legacy && !is_email_username(username) {
        return Err("must be a valid email address".to_string());
    }
    Ok(())
}

#[derive(Clone)]
pub struct CreatedUser {
    pub id: Uuid,
    pub username: String,
    pub password_set: bool,
}

pub async fn create_user(
    pool: &PgPool,
    actor_label: &str,
    username: &str,
    password: Option<&str>,
) -> Result<CreatedUser, AccountsError> {
    validate_username(username).map_err(AccountsError::UsernameInvalid)?;

    let password_hash = match password {
        None => None,
        Some(password) => {
            if let Some(reason) = password_policy_error(password, Some(username)) {
                return Err(AccountsError::PasswordPolicy(reason.to_string()));
            }
            Some(hash_password(password).map_err(|error| AccountsError::Hash(error.to_string()))?)
        }
    };
    let password_set = password_hash.is_some();

    let mut tx = pool.begin().await?;

    let collision: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE lower(username) = lower($1) LIMIT 1")
            .bind(username)
            .fetch_optional(&mut *tx)
            .await?;
    if collision.is_some() {
        return Err(AccountsError::UsernameConflict(username.to_string()));
    }

    let user_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO users
            (username, role, api_access_enabled, password_hash, must_change_password)
        VALUES ($1, 'user', false, $2, false)
        RETURNING id
        "#,
    )
    .bind(username)
    .bind(&password_hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| {
        if let sqlx::Error::Database(db_error) = &error {
            if db_error.is_unique_violation() {
                return AccountsError::UsernameConflict(username.to_string());
            }
        }
        AccountsError::Database(error)
    })?;

    let target_id = user_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action: "cli.user.create",
            target_type: Some("user"),
            target_user_id: Some(user_id),
            target_label: Some(username),
            target_id: Some(&target_id),
            metadata: json!({
                "role": "user",
                "password_set": password_set,
                "api_access_enabled": false
            }),
            ip: None,
        },
    )
    .await?;

    tx.commit().await?;
    Ok(CreatedUser {
        id: user_id,
        username: username.to_string(),
        password_set,
    })
}

#[derive(FromRow, Clone)]
pub struct UserListRow {
    pub id: Uuid,
    pub username: String,
    pub role: String,
    pub disabled_at: Option<DateTime<Utc>>,
    pub password_set: bool,
    pub api_access_enabled: bool,
    pub created_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
}

pub async fn list_users(
    pool: &PgPool,
    actor_label: &str,
) -> Result<Vec<UserListRow>, AccountsError> {
    let mut tx = pool.begin().await?;
    let rows = sqlx::query_as::<_, UserListRow>(
        r#"
        SELECT id, username, role, disabled_at,
               (password_hash IS NOT NULL) AS password_set,
               api_access_enabled, created_at, last_login_at
        FROM users
        ORDER BY created_at, id
        "#,
    )
    .fetch_all(&mut *tx)
    .await?;

    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action: "cli.user.list",
            target_type: None,
            target_user_id: None,
            target_label: None,
            target_id: None,
            metadata: json!({"count": rows.len()}),
            ip: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(rows)
}

pub async fn disable_user(
    pool: &PgPool,
    actor_label: &str,
    username: &str,
) -> Result<(), AccountsError> {
    let mut tx = pool.begin().await?;
    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, username FROM users WHERE lower(username) = lower($1) FOR UPDATE",
    )
    .bind(username)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((user_id, canonical_username)) = user else {
        return Err(AccountsError::UserNotFound(username.to_string()));
    };

    sqlx::query(
        "UPDATE users SET disabled_at = COALESCE(disabled_at, clock_timestamp()) WHERE id = $1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| map_trigger_error(error, &canonical_username))?;

    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    let target_id = user_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action: "cli.user.disable",
            target_type: Some("user"),
            target_user_id: Some(user_id),
            target_label: Some(&canonical_username),
            target_id: Some(&target_id),
            metadata: json!({"disabled": true}),
            ip: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn set_api_access(
    pool: &PgPool,
    actor_label: &str,
    username: &str,
    enabled: bool,
) -> Result<(), AccountsError> {
    let mut tx = pool.begin().await?;
    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, username FROM users WHERE lower(username) = lower($1) FOR UPDATE",
    )
    .bind(username)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((user_id, canonical_username)) = user else {
        return Err(AccountsError::UserNotFound(username.to_string()));
    };

    sqlx::query("UPDATE users SET api_access_enabled = $2 WHERE id = $1")
        .bind(user_id)
        .bind(enabled)
        .execute(&mut *tx)
        .await?;

    let target_id = user_id.to_string();
    let action = if enabled {
        "cli.api_access.enable"
    } else {
        "cli.api_access.disable"
    };
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action,
            target_type: Some("user"),
            target_user_id: Some(user_id),
            target_label: Some(&canonical_username),
            target_id: Some(&target_id),
            metadata: json!({"api_access_enabled": enabled}),
            ip: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Clone)]
pub struct TokenMeta {
    pub id: Uuid,
    pub name: String,
    pub prefix: String,
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub request_count: u64,
    pub status: String,
}

pub struct CreatedToken {
    pub token: String,
    pub meta: TokenMeta,
}

fn parse_scopes(raw: Option<&str>) -> Result<Vec<String>, AccountsError> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_SCOPES.iter().map(|s| s.to_string()).collect());
    };
    let mut scopes = Vec::new();
    for part in raw.split(',') {
        let scope = part.trim();
        if scope.is_empty() {
            return Err(AccountsError::InvalidScopes(
                "scope list contains an empty entry".to_string(),
            ));
        }
        if !ALL_SCOPES.contains(&scope) {
            return Err(AccountsError::InvalidScopes(format!(
                "unknown scope '{scope}'"
            )));
        }
        if !scopes.iter().any(|existing: &String| existing == scope) {
            scopes.push(scope.to_string());
        }
    }
    if scopes.is_empty() {
        return Err(AccountsError::InvalidScopes(
            "at least one scope is required".to_string(),
        ));
    }
    Ok(scopes)
}

fn validate_token_name(name: &str) -> Result<String, AccountsError> {
    let trimmed = name.trim();
    let length = trimmed.chars().count();
    if !(1..=50).contains(&length) {
        return Err(AccountsError::TokenNameInvalid(
            "name must be 1..50 characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub async fn create_token(
    pool: &PgPool,
    actor_label: &str,
    username: &str,
    name: &str,
    scopes_raw: Option<&str>,
    expires_days: u16,
    public_api_enabled: bool,
) -> Result<CreatedToken, AccountsError> {
    if !public_api_enabled {
        return Err(AccountsError::PublicApiDisabled);
    }
    if !matches!(expires_days, 30 | 90 | 365) {
        return Err(AccountsError::InvalidExpiry(
            "must be 30, 90, or 365 days".to_string(),
        ));
    }
    let name = validate_token_name(name)?;
    let scopes = parse_scopes(scopes_raw)?;

    let mut tx = pool.begin().await?;
    let user: Option<(Uuid, String, bool, Option<DateTime<Utc>>)> = sqlx::query_as(
        r#"
        SELECT id, username, api_access_enabled, disabled_at
        FROM users
        WHERE lower(username) = lower($1)
        FOR UPDATE
        "#,
    )
    .bind(username)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((user_id, canonical_username, api_access_enabled, disabled_at)) = user else {
        return Err(AccountsError::UserNotFound(username.to_string()));
    };
    if disabled_at.is_some() {
        return Err(AccountsError::UserDisabled(canonical_username));
    }
    if !api_access_enabled {
        return Err(AccountsError::ApiAccessDisabled(canonical_username));
    }

    let active_count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM api_tokens
        WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    if active_count >= 5 {
        return Err(AccountsError::TokenLimitReached(canonical_username));
    }

    let (raw_token, token_hash, prefix) = generate_api_token();
    let expires_at = Utc::now() + Duration::days(i64::from(expires_days));
    let token_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO api_tokens (user_id, name, token_hash, display_prefix, expires_at)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(user_id)
    .bind(&name)
    .bind(&token_hash)
    .bind(&prefix)
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| map_trigger_error(error, &canonical_username))?;

    for scope in &scopes {
        sqlx::query("INSERT INTO api_token_scopes (token_id, scope) VALUES ($1, $2)")
            .bind(token_id)
            .bind(scope)
            .execute(&mut *tx)
            .await?;
    }

    let token_id_text = token_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action: "cli.token.create",
            target_type: Some("token"),
            target_user_id: Some(user_id),
            target_label: Some(&canonical_username),
            target_id: Some(&token_id_text),
            metadata: json!({
                "token_id": token_id,
                "name": name,
                "scopes": scopes,
                "expires_in_days": expires_days
            }),
            ip: None,
        },
    )
    .await?;
    tx.commit().await?;

    let created_at: DateTime<Utc> = Utc::now();
    Ok(CreatedToken {
        token: raw_token,
        meta: TokenMeta {
            id: token_id,
            name,
            prefix,
            scopes,
            created_at,
            expires_at,
            last_used_at: None,
            revoked_at: None,
            request_count: 0,
            status: "active".to_string(),
        },
    })
}

#[derive(FromRow)]
struct TokenDbRow {
    id: Uuid,
    name: String,
    display_prefix: String,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
    request_count: i64,
    created_at: DateTime<Utc>,
}

fn token_status(
    revoked_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> String {
    if revoked_at.is_some() {
        "revoked".to_string()
    } else if expires_at <= now {
        "expired".to_string()
    } else {
        "active".to_string()
    }
}

pub async fn list_tokens(
    pool: &PgPool,
    actor_label: &str,
    username: &str,
) -> Result<Vec<TokenMeta>, AccountsError> {
    let mut tx = pool.begin().await?;
    let user: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, username FROM users WHERE lower(username) = lower($1)")
            .bind(username)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((user_id, canonical_username)) = user else {
        return Err(AccountsError::UserNotFound(username.to_string()));
    };

    let rows = sqlx::query_as::<_, TokenDbRow>(
        r#"
        SELECT id, name, display_prefix, expires_at, revoked_at, last_used_at,
               request_count, created_at
        FROM api_tokens
        WHERE user_id = $1
        ORDER BY created_at DESC, id
        "#,
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;

    let scope_rows: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT s.token_id, s.scope
        FROM api_token_scopes s
        JOIN api_tokens t ON t.id = s.token_id
        WHERE t.user_id = $1
        ORDER BY s.token_id, s.scope
        "#,
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;

    let now = Utc::now();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut scopes: Vec<String> = scope_rows
            .iter()
            .filter(|(token_id, _)| *token_id == row.id)
            .map(|(_, scope)| scope.clone())
            .collect();
        scopes.sort();
        out.push(TokenMeta {
            id: row.id,
            name: row.name,
            prefix: row.display_prefix,
            scopes,
            created_at: row.created_at,
            expires_at: row.expires_at,
            last_used_at: row.last_used_at,
            revoked_at: row.revoked_at,
            request_count: u64::try_from(row.request_count).unwrap_or(0),
            status: token_status(row.revoked_at, row.expires_at, now),
        });
    }

    let target_id = user_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action: "cli.token.list",
            target_type: Some("user"),
            target_user_id: Some(user_id),
            target_label: Some(&canonical_username),
            target_id: Some(&target_id),
            metadata: json!({"count": out.len()}),
            ip: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(out)
}

#[derive(FromRow)]
struct TokenRevokeRow {
    id: Uuid,
    username: String,
    name: String,
    display_prefix: String,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
}

pub async fn revoke_token(
    pool: &PgPool,
    actor_label: &str,
    token_id_raw: &str,
) -> Result<TokenMeta, AccountsError> {
    let token_id = Uuid::parse_str(token_id_raw)
        .map_err(|_| AccountsError::TokenNotFound(token_id_raw.to_string()))?;

    let mut tx = pool.begin().await?;
    let token = sqlx::query_as::<_, TokenRevokeRow>(
        r#"
            SELECT t.id, u.username, t.name, t.display_prefix, t.created_at,
                   t.expires_at, t.revoked_at, t.last_used_at
            FROM api_tokens t
            JOIN users u ON u.id = t.user_id
            WHERE t.id = $1
            FOR UPDATE OF t
            "#,
    )
    .bind(token_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(token) = token else {
        return Err(AccountsError::TokenNotFound(token_id_raw.to_string()));
    };

    let already_revoked = token.revoked_at.is_some();
    let revoked_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "UPDATE api_tokens SET revoked_at = COALESCE(revoked_at, clock_timestamp()) WHERE id = $1 RETURNING revoked_at",
    )
    .bind(token.id)
    .fetch_one(&mut *tx)
    .await?;

    let scopes: Vec<String> =
        sqlx::query_scalar("SELECT scope FROM api_token_scopes WHERE token_id = $1 ORDER BY scope")
            .bind(token.id)
            .fetch_all(&mut *tx)
            .await?;

    let token_id_text = token.id.to_string();
    let target_user_id: Option<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM api_tokens WHERE id = $1")
            .bind(token.id)
            .fetch_one(&mut *tx)
            .await?;
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "cli",
            actor_user_id: None,
            actor_label,
            action: "cli.token.revoke",
            target_type: Some("token"),
            target_user_id,
            target_label: Some(&token.username),
            target_id: Some(&token_id_text),
            metadata: json!({"already_revoked": already_revoked}),
            ip: None,
        },
    )
    .await?;
    tx.commit().await?;

    Ok(TokenMeta {
        id: token.id,
        name: token.name,
        prefix: token.display_prefix,
        scopes,
        created_at: token.created_at,
        expires_at: token.expires_at,
        last_used_at: token.last_used_at,
        revoked_at,
        request_count: 0,
        status: "revoked".to_string(),
    })
}

/// Internal helper reused by auth handlers when changing a password.
pub async fn update_user_password(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    new_password: &str,
    username: &str,
) -> Result<(), AccountsError> {
    if let Some(reason) = password_policy_error(new_password, Some(username)) {
        return Err(AccountsError::PasswordPolicy(reason.to_string()));
    }
    let hash =
        hash_password(new_password).map_err(|error| AccountsError::Hash(error.to_string()))?;
    sqlx::query("UPDATE users SET password_hash = $2, must_change_password = false WHERE id = $1")
        .bind(user_id)
        .bind(hash)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
