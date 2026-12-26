use std::collections::HashSet;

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
        progress::{self, ProgressInput, ProgressRecord, ProgressView, ProgressWebsiteFilter},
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

fn episode_sort_key(season: i32, episode: i32) -> (i32, i32) {
    // Specials (season 0) sort after numbered seasons, matching the frontend.
    (if season == 0 { i32::MAX } else { season }, episode)
}

fn next_unwatched_episode(
    episodes: &[(i32, i32)],
    current: (i32, i32),
    watched: &HashSet<(i32, i32)>,
) -> Option<(i32, i32)> {
    let current_key = episode_sort_key(current.0, current.1);
    episodes
        .iter()
        .copied()
        .filter(|&(season, episode)| {
            episode_sort_key(season, episode) > current_key && !watched.contains(&(season, episode))
        })
        .min_by_key(|&(season, episode)| episode_sort_key(season, episode))
}

/// Continue watching resolves a watched series episode to the show's next
/// unwatched episode. Finished series and watched movies drop out.
async fn resolve_continue_record(
    state: &AppState,
    record: ProgressRecord,
) -> ApiResult<Option<ProgressRecord>> {
    if !record.watched {
        return Ok(Some(record));
    }
    if !matches!(record.media_type.as_str(), "tv" | "anime") {
        return Ok(None);
    }
    let (Some(season), Some(episode)) = (record.season, record.episode) else {
        return Ok(None);
    };
    let Some(service) = state.simkl.as_ref() else {
        return Ok(None);
    };
    let episodes = match service.episodes(&record.media_type, record.simkl_id).await {
        Ok(response) => response,
        Err(_) => return Ok(None),
    };
    let slots: Vec<(i32, i32)> = episodes
        .items
        .iter()
        .map(|item| (item.season, item.episode))
        .collect();
    let watched =
        progress::watched_episode_slots(&state.pool, record.user_id, record.title_id).await?;
    let Some((next_season, next_episode)) =
        next_unwatched_episode(&slots, (season, episode), &watched)
    else {
        return Ok(None);
    };
    Ok(Some(ProgressRecord {
        season: Some(next_season),
        episode: Some(next_episode),
        position_seconds: None,
        duration_seconds: None,
        watched: false,
        watched_at: None,
        ..record
    }))
}

async fn list_continue_records(
    state: &AppState,
    user_id: Uuid,
    filter: &ProgressWebsiteFilter,
    limit: i64,
    offset: i64,
) -> ApiResult<(Vec<ProgressRecord>, bool)> {
    let mut resolved: Vec<ProgressRecord> = Vec::new();
    let mut cursor = offset;
    let mut has_more;
    loop {
        let (batch, more) =
            progress::list_progress_website(&state.pool, user_id, filter, limit, cursor).await?;
        has_more = more;
        if batch.is_empty() {
            break;
        }
        let fetched = batch.len() as i64;
        let mut stopped_early = false;
        for record in batch {
            if resolved.len() as i64 >= limit {
                stopped_early = true;
                break;
            }
            if let Some(item) = resolve_continue_record(state, record).await? {
                resolved.push(item);
            }
        }
        if stopped_early {
            has_more = true;
            break;
        }
        if resolved.len() as i64 >= limit || !has_more {
            break;
        }
        cursor += fetched;
    }
    Ok((resolved, has_more))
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
    let (records, has_more) = if filter.view == ProgressView::Continue {
        list_continue_records(&state, context.user_id, &filter, limit, offset).await?
    } else {
        progress::list_progress_website(&state.pool, context.user_id, &filter, limit, offset)
            .await?
    };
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
