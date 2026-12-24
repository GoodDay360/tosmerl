use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
    Extension, Json, Router,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    auth::middleware::AuthContext,
    error::{ApiError, ApiResult},
    routes::{
        invalid_query, load_title_cards, page_limit, parse_json, parse_media_type, parse_query,
        progress_view,
    },
    services::{
        progress::{self, ProgressInput, ProgressView, ProgressWebsiteFilter},
        ServiceError,
    },
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/progress", get(list_progress).put(put_progress))
        .route("/progress/{id}", axum::routing::delete(delete_progress))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgressQuery {
    view: Option<String>,
    #[serde(rename = "type")]
    media_type: Option<String>,
    title_ref: Option<String>,
    page: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutProgressBody {
    title_ref: String,
    #[serde(rename = "type")]
    media_type: String,
    #[serde(default)]
    season: Option<i32>,
    #[serde(default)]
    episode: Option<i32>,
    #[serde(default)]
    position_seconds: Option<f64>,
    #[serde(default)]
    duration_seconds: Option<f64>,
    #[serde(default)]
    watched: Option<bool>,
    #[serde(default)]
    client_updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    is_trailer: Option<bool>,
    #[serde(default)]
    base_updated_at: Option<DateTime<Utc>>,
}

async fn list_progress(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Query<ProgressQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<Value>> {
    let query = parse_query(payload)?;
    let view = match query.view.as_deref().map(str::trim) {
        None | Some("") | Some("history") => ProgressView::History,
        Some("continue") => ProgressView::Continue,
        _ => return Err(invalid_query(Some("view"))),
    };
    let media_type = match query.media_type.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_media_type(raw, "type")?.to_string()),
        _ => None,
    };
    let title_ref = query
        .title_ref
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let (page, limit, offset) = page_limit(query.page, query.limit, 24, 100)?;
    let filter = ProgressWebsiteFilter {
        view,
        media_type,
        title_ref,
    };
    let (records, has_more) =
        progress::list_progress_website(&state.pool, context.user_id, &filter, limit, offset)
            .await?;
    let title_ids: Vec<Uuid> = records.iter().map(|record| record.title_id).collect();
    let cards = load_title_cards(&state.pool, &title_ids).await?;
    let items: Vec<Value> = records
        .iter()
        .map(|record| progress_view(record, &cards))
        .collect();
    Ok(Json(json!({
        "items": items,
        "page": page,
        "limit": limit,
        "has_more": has_more,
    })))
}

async fn put_progress(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<PutProgressBody>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = parse_json(payload)?;
    if body.is_trailer == Some(true) {
        return Err(ApiError::validation(
            "Trailer playback must not be saved as progress",
        ));
    }
    if let Some(provider_id) = body.provider_id.as_deref().map(str::trim) {
        // Provider IDs may come from the runtime provider catalog, so only the
        // storage format is validated here rather than the built-in registry.
        if !provider_id.is_empty()
            && (provider_id.len() > 64
                || !provider_id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')))
        {
            return Err(ApiError::validation("Request validation failed")
                .with_details(json!({"field": "provider_id", "reason": "invalid provider"})));
        }
    }
    let input = ProgressInput {
        title_ref: body.title_ref,
        media_type: body.media_type,
        season: body.season,
        episode: body.episode,
        position_seconds: body.position_seconds,
        duration_seconds: body.duration_seconds,
        watched: body.watched,
        client_updated_at: body.client_updated_at,
        provider_id: body.provider_id,
        base_updated_at: body.base_updated_at,
    };
    let Some(result) =
        progress::put_progress_favorite_only(&state.pool, context.user_id, input).await?
    else {
        return Ok(Json(json!({
            "applied": false,
            "progress": null,
        })));
    };
    let cards = load_title_cards(&state.pool, &[result.progress.title_id]).await?;
    Ok(Json(json!({
        "applied": result.applied,
        "progress": progress_view(&result.progress, &cards),
    })))
}

async fn delete_progress(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(progress_id_raw): Path<String>,
) -> ApiResult<StatusCode> {
    let progress_id = Uuid::parse_str(&progress_id_raw)
        .map_err(|_| ApiError::from(ServiceError::ProgressNotFound))?;
    progress::delete_progress(&state.pool, context.user_id, progress_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
