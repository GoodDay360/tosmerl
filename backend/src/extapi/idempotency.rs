//! `Idempotency-Key` support for POST endpoints: token/user/path-scoped keys,
//! raw-body SHA-256 fingerprint, pending/completed states, replay header and
//! 24-hour expiry.

use std::time::Duration as StdDuration;

use axum::{
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{Duration, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::{crypto::sha256_bytes, error::ApiError};

pub const IDEMPOTENCY_TTL_SECONDS: i64 = 24 * 60 * 60;

pub enum IdempotencyClaim {
    /// This caller owns the pending row and must execute the operation.
    Execute(Uuid),
    /// A completed response was stored: return it with the replay header.
    Replay(Response),
}

#[derive(Debug, FromRow)]
struct IdempotencyRow {
    id: Uuid,
    request_fingerprint: Vec<u8>,
    state: String,
    response_status: Option<i16>,
    response_body: Option<Value>,
    expired: bool,
}

fn invalid_key() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "INVALID_IDEMPOTENCY_KEY",
        "Idempotency-Key must be 1..128 characters of [A-Za-z0-9._:-]",
    )
}

pub fn parse_idempotency_key(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let mut values = headers.get_all("idempotency-key").iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(invalid_key());
    }
    let Ok(text) = first.to_str() else {
        return Err(invalid_key());
    };
    if text.is_empty()
        || text.len() > 128
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
    {
        return Err(invalid_key());
    }
    Ok(Some(text.to_string()))
}

fn replayed_response(status: i16, body: Value) -> Response {
    let status = u16::try_from(status)
        .ok()
        .and_then(|code| StatusCode::from_u16(code).ok())
        .unwrap_or(StatusCode::OK);
    let mut response = (status, Json(body)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("idempotency-replayed"),
        HeaderValue::from_static("true"),
    );
    response
}

/// Claim an `Idempotency-Key` for `POST <request_path>`. Returns `None` when no
/// key header was supplied. Validation failures before this call never create
/// a row; failures after claiming must call [`release`].
pub async fn claim(
    pool: &PgPool,
    user_id: Uuid,
    token_id: Uuid,
    headers: &HeaderMap,
    request_path: &str,
    raw_body: &[u8],
) -> Result<Option<IdempotencyClaim>, ApiError> {
    let Some(key) = parse_idempotency_key(headers)? else {
        return Ok(None);
    };
    let fingerprint = sha256_bytes(raw_body).to_vec();

    // Opportunistic per-user cleanup of expired keys.
    let _ = sqlx::query("DELETE FROM idempotency_keys WHERE user_id = $1 AND expires_at <= now()")
        .bind(user_id)
        .execute(pool)
        .await;

    for _ in 0..2 {
        let inserted: Option<Uuid> = sqlx::query_scalar(
            r#"
            INSERT INTO idempotency_keys
                (user_id, api_token_id, idempotency_key, method, request_path,
                 request_fingerprint, state, expires_at)
            VALUES ($1, $2, $3, 'POST', $4, $5, 'pending', now() + interval '24 hours')
            ON CONFLICT (user_id, method, request_path, idempotency_key) DO NOTHING
            RETURNING id
            "#,
        )
        .bind(user_id)
        .bind(token_id)
        .bind(&key)
        .bind(request_path)
        .bind(&fingerprint)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::internal)?;

        if let Some(id) = inserted {
            return Ok(Some(IdempotencyClaim::Execute(id)));
        }

        let existing = sqlx::query_as::<_, IdempotencyRow>(
            r#"
            SELECT id, request_fingerprint, state, response_status,
                   response_body, (expires_at <= now()) AS expired
            FROM idempotency_keys
            WHERE user_id = $1 AND method = 'POST'
              AND request_path = $2 AND idempotency_key = $3
            "#,
        )
        .bind(user_id)
        .bind(request_path)
        .bind(&key)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::internal)?;

        let Some(row) = existing else {
            continue;
        };
        if row.expired {
            sqlx::query("DELETE FROM idempotency_keys WHERE id = $1 AND expires_at <= now()")
                .bind(row.id)
                .execute(pool)
                .await
                .map_err(ApiError::internal)?;
            continue;
        }
        if row.request_fingerprint != fingerprint {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "IDEMPOTENCY_CONFLICT",
                "Idempotency-Key was already used with a different request body",
            ));
        }
        if row.state == "pending" {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "IDEMPOTENCY_IN_PROGRESS",
                "A request with this Idempotency-Key is already in progress",
            )
            .with_retry_after(1));
        }
        let status = row.response_status.unwrap_or(200);
        let body = row.response_body.unwrap_or(Value::Null);
        return Ok(Some(IdempotencyClaim::Replay(replayed_response(
            status, body,
        ))));
    }

    Err(ApiError::internal(
        "idempotency claim contention could not be resolved",
    ))
}

/// Mark a claimed row completed with the 2xx response.
pub async fn complete(
    pool: &PgPool,
    row_id: Uuid,
    status: StatusCode,
    body: &Value,
) -> Result<(), ApiError> {
    let status_code = i16::try_from(status.as_u16())
        .map_err(|_| ApiError::internal("response status out of range"))?;
    sqlx::query(
        r#"
        UPDATE idempotency_keys
        SET state = 'completed',
            response_status = $2,
            response_body = $3,
            completed_at = now()
        WHERE id = $1 AND state = 'pending'
        "#,
    )
    .bind(row_id)
    .bind(status_code)
    .bind(body)
    .execute(pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(())
}

/// Release a claimed key after a failed (non-2xx) operation so the client can
/// fix the request and retry with the same key.
pub async fn release(pool: &PgPool, row_id: Uuid) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM idempotency_keys WHERE id = $1 AND state = 'pending'")
        .bind(row_id)
        .execute(pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(())
}

/// Delete all expired idempotency rows. Intended for a periodic cleanup job;
/// expired rows are also ignored/replaced lazily on access.
pub async fn cleanup_expired(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM idempotency_keys WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// Compute the 24h expiry instant used for tests and documentation.
pub fn expiry_timestamp(now: chrono::DateTime<Utc>) -> chrono::DateTime<Utc> {
    now + Duration::seconds(IDEMPOTENCY_TTL_SECONDS)
}

/// Default background cleanup interval (15 minutes).
pub const CLEANUP_INTERVAL: StdDuration = StdDuration::from_secs(15 * 60);

/// Spawn the periodic expired-idempotency-key cleanup worker with the default
/// interval. The caller owns the handle and must abort it during shutdown.
pub fn spawn_cleanup_worker(pool: PgPool) -> JoinHandle<()> {
    spawn_cleanup_worker_with_interval(pool, CLEANUP_INTERVAL)
}

/// Same worker with a caller-supplied interval (used by tests). The first tick
/// runs after one interval, then repeats; failures are logged and retried on
/// the next tick.
pub fn spawn_cleanup_worker_with_interval(pool: PgPool, interval: StdDuration) -> JoinHandle<()> {
    let interval = interval.max(StdDuration::from_millis(1));
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match cleanup_expired(&pool).await {
                Ok(removed) if removed > 0 => {
                    tracing::info!(removed, "cleaned expired idempotency keys");
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(error = %error, "idempotency key cleanup failed");
                }
            }
        }
    })
}
