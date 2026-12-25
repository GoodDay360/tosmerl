use axum::http::{header, HeaderMap, HeaderValue};
use chrono::{DateTime, Duration, Utc};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    config::Config,
    crypto::{hash_token, random_token},
};

pub const SESSION_COOKIE: &str = "tosmerl_session";
pub const PREAUTH_COOKIE: &str = "tosmerl_preauth";
/// Header fallbacks used when third-party cookies are blocked (for example
/// Safari on iOS with a frontend and API on different sites).
pub const SESSION_TOKEN_HEADER: &str = "x-session-token";
pub const PREAUTH_TOKEN_HEADER: &str = "x-preauth-token";
pub const SESSION_MAX_AGE_SECONDS: i64 = 2_592_000; // 30 days
/// Renew an active session once it has less than this much lifetime left, so
/// signing in really lasts 30 days from the most recent activity.
pub const SESSION_RENEW_WINDOW_SECONDS: i64 = 29 * 24 * 60 * 60; // 29 days
pub const PREAUTH_MAX_AGE_SECONDS: i64 = 900; // 15 minutes

#[derive(Clone, FromRow)]
pub struct SessionAuth {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub csrf_token: String,
    pub expires_at: DateTime<Utc>,
    pub username: String,
    pub role: String,
    pub api_access_enabled: bool,
    pub locale: String,
    pub theme: String,
    pub accent: String,
    pub must_change_password: bool,
}

#[derive(Clone, FromRow)]
pub struct PreauthSession {
    pub id: Uuid,
    pub csrf_token: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, FromRow)]
pub struct NewSession {
    pub id: Uuid,
    pub csrf_token: String,
    pub expires_at: DateTime<Utc>,
}

pub fn parse_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE).iter() {
        let Ok(text) = value.to_str() else {
            continue;
        };
        for part in text.split(';') {
            let Some((cookie_name, cookie_value)) = part.trim().split_once('=') else {
                continue;
            };
            if cookie_name.trim() == name {
                let value = cookie_value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

pub fn single_header<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn header_token(headers: &HeaderMap, name: &'static str) -> Option<String> {
    let value = single_header(headers, name)?.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn push_unique_token(tokens: &mut Vec<String>, token: Option<String>) {
    if let Some(token) = token {
        if !tokens.iter().any(|existing| existing == &token) {
            tokens.push(token);
        }
    }
}

/// Session tokens carried by the request, cookie first then header fallback.
pub fn request_session_tokens(headers: &HeaderMap) -> Vec<String> {
    let mut tokens = Vec::new();
    push_unique_token(&mut tokens, parse_cookie(headers, SESSION_COOKIE));
    push_unique_token(&mut tokens, header_token(headers, SESSION_TOKEN_HEADER));
    tokens
}

/// Pre-auth tokens carried by the request, cookie first then header fallback.
pub fn request_preauth_tokens(headers: &HeaderMap) -> Vec<String> {
    let mut tokens = Vec::new();
    push_unique_token(&mut tokens, parse_cookie(headers, PREAUTH_COOKIE));
    push_unique_token(&mut tokens, header_token(headers, PREAUTH_TOKEN_HEADER));
    tokens
}

pub fn session_cookie(token: &str, secure: bool, same_site: &str) -> String {
    let expires = (Utc::now() + Duration::seconds(SESSION_MAX_AGE_SECONDS))
        .format("%a, %d %b %Y %H:%M:%S GMT");
    let mut value = format!(
        "{SESSION_COOKIE}={token}; Path=/; Max-Age={SESSION_MAX_AGE_SECONDS}; Expires={expires}; HttpOnly; SameSite={same_site}"
    );
    if secure {
        value.push_str("; Secure");
    }
    value
}

pub fn preauth_cookie(token: &str, secure: bool, same_site: &str) -> String {
    let mut value = format!(
        "{PREAUTH_COOKIE}={token}; Path=/api/auth; Max-Age={PREAUTH_MAX_AGE_SECONDS}; HttpOnly; SameSite={same_site}"
    );
    if secure {
        value.push_str("; Secure");
    }
    value
}

pub fn clear_session_cookie(secure: bool, same_site: &str) -> String {
    let mut value = format!(
        "{SESSION_COOKIE}=; Path=/; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite={same_site}"
    );
    if secure {
        value.push_str("; Secure");
    }
    value
}

pub fn clear_preauth_cookie(secure: bool, same_site: &str) -> String {
    let mut value = format!(
        "{PREAUTH_COOKIE}=; Path=/api/auth; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite={same_site}"
    );
    if secure {
        value.push_str("; Secure");
    }
    value
}

pub fn append_set_cookie(headers: &mut HeaderMap, value: String) {
    if let Ok(header_value) = HeaderValue::from_str(&value) {
        headers.append(header::SET_COOKIE, header_value);
    }
}

pub fn clear_cookie_header(headers: &mut HeaderMap, secure: bool, same_site: &str) {
    append_set_cookie(headers, clear_session_cookie(secure, same_site));
}

pub fn secure_cookie_for(config: &Config) -> bool {
    config.cookie_secure
}

pub fn cookie_same_site_for(config: &Config) -> &'static str {
    config.cookie_same_site.as_str()
}

pub async fn authenticate_session(
    pool: &PgPool,
    raw_token: &str,
) -> Result<Option<SessionAuth>, sqlx::Error> {
    let token_hash = hash_token(raw_token);
    sqlx::query_as::<_, SessionAuth>(
        r#"
        SELECT s.id AS session_id, u.id AS user_id, s.csrf_token, s.expires_at,
               u.username, u.role, u.api_access_enabled, u.locale, u.theme, u.accent,
               u.must_change_password
        FROM sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = $1
          AND s.kind = 'session'
          AND s.revoked_at IS NULL
          AND s.expires_at > now()
          AND u.disabled_at IS NULL
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
}

pub async fn authenticate_preauth(
    pool: &PgPool,
    raw_token: &str,
) -> Result<Option<PreauthSession>, sqlx::Error> {
    let token_hash = hash_token(raw_token);
    sqlx::query_as::<_, PreauthSession>(
        r#"
        SELECT id, csrf_token, expires_at
        FROM sessions
        WHERE token_hash = $1
          AND kind = 'preauth'
          AND revoked_at IS NULL
          AND expires_at > now()
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
}

/// Extends a live session back to a full 30 days once it is inside the renewal
/// window. Returns the new expiry when the row was updated.
pub async fn renew_session_if_due(
    pool: &PgPool,
    session_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"
        UPDATE sessions
        SET last_seen_at = now(),
            expires_at = now() + ($2 * interval '1 second')
        WHERE id = $1
          AND revoked_at IS NULL
          AND expires_at > now()
          AND expires_at <= now() + ($3 * interval '1 second')
        RETURNING expires_at
        "#,
    )
    .bind(session_id)
    .bind(SESSION_MAX_AGE_SECONDS)
    .bind(SESSION_RENEW_WINDOW_SECONDS)
    .fetch_optional(pool)
    .await
}

/// Renews the database session if due and returns a matching Set-Cookie value.
/// Database failures are logged and ignored so authenticated reads keep working.
pub async fn renewed_session_cookie(
    pool: &PgPool,
    session_id: Uuid,
    raw_token: &str,
    secure: bool,
    same_site: &str,
) -> Option<String> {
    match renew_session_if_due(pool, session_id).await {
        Ok(Some(_)) => Some(session_cookie(raw_token, secure, same_site)),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(error = %error, "session renewal failed");
            None
        }
    }
}

pub async fn create_preauth(pool: &PgPool) -> Result<(String, PreauthSession), sqlx::Error> {
    let raw_token = random_token();
    let token_hash = hash_token(&raw_token);
    let csrf_token = random_token();
    let session = sqlx::query_as::<_, PreauthSession>(
        r#"
        INSERT INTO sessions (kind, user_id, token_hash, csrf_token, expires_at)
        VALUES ('preauth', NULL, $1, $2, now() + interval '15 minutes')
        RETURNING id, csrf_token, expires_at
        "#,
    )
    .bind(&token_hash)
    .bind(&csrf_token)
    .fetch_one(pool)
    .await?;
    Ok((raw_token, session))
}

pub async fn create_session_conn(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<(String, NewSession), sqlx::Error> {
    let raw_token = random_token();
    let token_hash = hash_token(&raw_token);
    let csrf_token = random_token();
    let session = sqlx::query_as::<_, NewSession>(
        r#"
        INSERT INTO sessions (kind, user_id, token_hash, csrf_token, expires_at)
        VALUES ('session', $1, $2, $3, now() + interval '30 days')
        RETURNING id, csrf_token, expires_at
        "#,
    )
    .bind(user_id)
    .bind(&token_hash)
    .bind(&csrf_token)
    .fetch_one(&mut *conn)
    .await?;
    Ok((raw_token, session))
}

pub async fn delete_session_conn(
    conn: &mut PgConnection,
    session_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(session_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn delete_sessions_for_user_conn(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    Ok(result.rows_affected())
}
