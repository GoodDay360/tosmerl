//! Website API route modules.
pub mod admin_providers;
pub mod admin_simkl;
pub mod api_v1;
pub mod catalog;
pub mod categories;
pub mod favorites;
pub mod progress;
pub mod providers;
pub mod user_tokens;

use std::{collections::HashMap, net::IpAddr, sync::Arc};

use axum::{
    extract::{
        rejection::{JsonRejection, QueryRejection},
        Json, Query,
    },
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    audit::{self, AuditEntry},
    auth::middleware::AuthContext,
    error::{ApiError, ApiResult},
    services::{favorites::FavoriteRecord, format_title_ref, progress::ProgressRecord},
    simkl::{SimklError, SimklService},
    state::AppState,
    time::format_timestamp,
};

pub fn invalid_query(field: Option<&str>) -> ApiError {
    let mut error = ApiError::new(
        StatusCode::BAD_REQUEST,
        "INVALID_QUERY",
        "One or more query parameters are invalid",
    );
    if let Some(field) = field {
        error = error.with_details(json!({"field": field}));
    }
    error
}

pub fn parse_json<T: DeserializeOwned>(payload: Result<Json<T>, JsonRejection>) -> ApiResult<T> {
    payload
        .map(|Json(value)| value)
        .map_err(ApiError::from_json_rejection)
}

pub fn parse_query<T: DeserializeOwned>(payload: Result<Query<T>, QueryRejection>) -> ApiResult<T> {
    payload
        .map(|Query(value)| value)
        .map_err(|_| invalid_query(None))
}

pub fn validation_error(field: &str, reason: impl Into<String>) -> ApiError {
    ApiError::validation("Request validation failed").with_details(json!({
        "field": field,
        "reason": reason.into()
    }))
}

pub fn parse_media_type(raw: &str, field: &str) -> ApiResult<&'static str> {
    crate::simkl::parse::normalize_media_type(raw).ok_or_else(|| {
        invalid_query(Some(field))
            .with_details(json!({"field": field, "reason": "must be movie, tv, or anime"}))
    })
}

pub fn page_limit(
    page: Option<u32>,
    limit: Option<u32>,
    default_limit: u32,
    max_limit: u32,
) -> ApiResult<(i64, i64, i64)> {
    let page = page.unwrap_or(1);
    if page < 1 {
        return Err(invalid_query(Some("page")));
    }
    let limit = limit.unwrap_or(default_limit);
    if limit < 1 || limit > max_limit {
        return Err(invalid_query(Some("limit")));
    }
    let page_i64 = i64::from(page);
    let limit_i64 = i64::from(limit);
    let offset = (page_i64 - 1)
        .checked_mul(limit_i64)
        .ok_or_else(|| invalid_query(Some("page")))?;
    Ok((page_i64, limit_i64, offset))
}

pub fn parse_uuid_path(raw: &str, not_found: ApiError) -> ApiResult<Uuid> {
    Uuid::parse_str(raw).map_err(|_| not_found)
}

pub fn require_simkl(state: &AppState) -> ApiResult<Arc<SimklService>> {
    state
        .simkl
        .clone()
        .ok_or_else(|| ApiError::from(SimklError::NotConfigured))
}

pub fn map_simkl_error(error: SimklError) -> ApiError {
    error.into()
}

#[derive(FromRow)]
struct TitleCardRow {
    id: Uuid,
    media_type: String,
    simkl_id: i64,
    title: Option<String>,
    overview: Option<String>,
    poster_url: Option<String>,
    fanart_url: Option<String>,
    release_year: Option<i16>,
    genres: Value,
    rating: Option<f64>,
    status: Option<String>,
    simkl_url: Option<String>,
}

pub async fn load_title_cards(
    pool: &PgPool,
    title_ids: &[Uuid],
) -> ApiResult<HashMap<Uuid, Value>> {
    if title_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let unique: Vec<Uuid> = title_ids
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();
    let rows = sqlx::query_as::<_, TitleCardRow>(
        r#"
        SELECT id, type AS media_type, simkl_id, title, overview, poster_url,
               fanart_url, release_year, genres, rating, status, simkl_url
        FROM titles
        WHERE id = ANY($1)
        "#,
    )
    .bind(&unique)
    .fetch_all(pool)
    .await
    .map_err(ApiError::internal)?;

    let mut cards = HashMap::new();
    for row in rows {
        let genres: Vec<String> = serde_json::from_value(row.genres).unwrap_or_default();
        let title_ref = format_title_ref(row.simkl_id);
        let card = json!({
            "title_ref": title_ref,
            "type": row.media_type,
            "simkl_id": row.simkl_id.to_string(),
            "title": row.title,
            "overview": row.overview,
            "poster_url": row.poster_url,
            "fanart_url": row.fanart_url,
            "year": row.release_year.map(i32::from),
            "genres": genres,
            "rating": row.rating,
            "status": row.status,
            "simkl_url": row.simkl_url,
            "stale": false,
        });
        cards.insert(row.id, card);
    }
    Ok(cards)
}

pub fn favorite_view(record: &FavoriteRecord, cards: &HashMap<Uuid, Value>) -> Value {
    let category_ids: Vec<String> = record.category_ids.iter().map(Uuid::to_string).collect();
    json!({
        "title_ref": record.title_ref(),
        "type": record.media_type,
        "ids": Value::Object(record.ids.clone()),
        "category_ids": category_ids,
        "created_at": format_timestamp(record.created_at),
        "updated_at": format_timestamp(record.updated_at),
        "title": cards.get(&record.title_id).cloned().unwrap_or(Value::Null),
    })
}

pub fn progress_view(record: &ProgressRecord, cards: &HashMap<Uuid, Value>) -> Value {
    json!({
        "id": record.id.to_string(),
        "title_ref": record.title_ref(),
        "type": record.media_type,
        "season": record.season,
        "episode": record.episode,
        "position_seconds": record.position_seconds,
        "duration_seconds": record.duration_seconds,
        "watched": record.watched,
        "client_updated_at": format_timestamp(record.client_updated_at),
        "provider_id": record.last_provider_id,
        "created_at": format_timestamp(record.created_at),
        "updated_at": format_timestamp(record.updated_at),
        "title": cards.get(&record.title_id).cloned().unwrap_or(Value::Null),
    })
}

pub fn category_view(
    record: &crate::services::categories::CategoryRecord,
    favorite_count: i64,
) -> Value {
    json!({
        "id": record.id.to_string(),
        "name": record.name,
        "is_default": record.is_default,
        "sort_order": record.sort_order,
        "favorite_count": favorite_count,
        "created_at": format_timestamp(record.created_at),
        "updated_at": format_timestamp(record.updated_at),
    })
}

pub async fn load_category_counts(pool: &PgPool, user_id: Uuid) -> ApiResult<HashMap<Uuid, i64>> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        r#"
        SELECT category_id, count(*)::bigint
        FROM favorite_category_items
        WHERE user_id = $1
        GROUP BY category_id
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(rows.into_iter().collect())
}

#[allow(clippy::too_many_arguments)]
pub async fn audit_admin(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    actor: &AuthContext,
    action: &str,
    target_type: Option<&str>,
    target_user_id: Option<Uuid>,
    target_label: Option<&str>,
    target_id: Option<&str>,
    metadata: Value,
    ip: IpAddr,
) -> ApiResult<()> {
    audit::insert(
        &mut *tx,
        AuditEntry {
            actor_type: "user",
            actor_user_id: Some(actor.user_id),
            actor_label: &actor.username,
            action,
            target_type,
            target_user_id,
            target_label,
            target_id,
            metadata,
            ip: Some(ip),
        },
    )
    .await
    .map_err(ApiError::internal)
}

pub fn format_utc(value: DateTime<Utc>) -> String {
    format_timestamp(value)
}
