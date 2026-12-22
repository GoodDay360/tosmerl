use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::middleware::AuthContext,
    error::{ApiError, ApiResult},
    routes::{invalid_query, load_title_cards, parse_query, progress_view, require_simkl},
    services::{self, format_title_ref, progress::ProgressView, progress::ProgressWebsiteFilter},
    simkl::{RecommendationsResponse, TitleCard},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/trending", get(get_trending))
        .route("/browse", get(get_browse))
        .route("/airing", get(get_airing))
        .route("/genres", get(get_genres))
        .route("/search", get(get_search))
        .route("/titles/{media_type}/{simkl_id}", get(get_title))
        .route(
            "/titles/{media_type}/{simkl_id}/episodes",
            get(get_episodes),
        )
        .route("/recommendations", get(get_recommendations))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrendingQuery {
    #[serde(rename = "type")]
    media_type: String,
    window: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowseQuery {
    #[serde(rename = "type")]
    media_type: String,
    genre: Option<String>,
    country: Option<String>,
    network: Option<String>,
    year: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AiringQuery {
    #[serde(rename = "type")]
    media_type: String,
    date: Option<String>,
    sort: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GenresQuery {
    #[serde(rename = "type")]
    media_type: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchQuery {
    q: String,
    #[serde(rename = "type")]
    media_type: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EpisodesQuery {
    season: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecommendationsQuery {
    limit: Option<u32>,
}

async fn get_trending(
    State(state): State<AppState>,
    payload: Result<Query<TrendingQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let service = require_simkl(&state)?;
    let response = service
        .trending(query.media_type.trim(), query.window.as_deref())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!(response)))
}

async fn get_browse(
    State(state): State<AppState>,
    payload: Result<Query<BrowseQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let (page, limit, _) = crate::routes::page_limit(query.page, query.limit, 24, 50)?;
    let service = require_simkl(&state)?;
    let response = service
        .browse(
            query.media_type.trim(),
            query.genre.as_deref(),
            query.country.as_deref(),
            query.network.as_deref(),
            query.year.as_deref(),
            query.sort.as_deref(),
            page as u32,
            limit as u32,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!(response)))
}

async fn get_airing(
    State(state): State<AppState>,
    payload: Result<Query<AiringQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let service = require_simkl(&state)?;
    let response = service
        .airing(
            query.media_type.trim(),
            query.date.as_deref(),
            query.sort.as_deref(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!(response)))
}

async fn get_genres(
    State(state): State<AppState>,
    payload: Result<Query<GenresQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let _ = require_simkl(&state)?;
    let response =
        crate::simkl::SimklService::genres(query.media_type.trim()).map_err(ApiError::from)?;
    Ok(Json(json!(response)))
}

async fn get_search(
    State(state): State<AppState>,
    payload: Result<Query<SearchQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let (page, limit, _) = crate::routes::page_limit(query.page, query.limit, 24, 50)?;
    let service = require_simkl(&state)?;
    let response = service
        .search(
            &query.q,
            query.media_type.as_deref(),
            query.sort.as_deref(),
            page as u32,
            limit as u32,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!(response)))
}

async fn get_title(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path((media_type_raw, simkl_id_raw)): Path<(String, String)>,
) -> ApiResult<ResponseJson> {
    let media_type = crate::routes::parse_media_type(media_type_raw.trim(), "type")?;
    let simkl_id = parse_simkl_id_path(&simkl_id_raw)?;
    let service = require_simkl(&state)?;
    let mut detail = service
        .title_detail(media_type, simkl_id)
        .await
        .map_err(ApiError::from)?;

    let favorite_id: Option<Uuid> = sqlx::query_scalar(
        r#"
        SELECT f.id
        FROM favorites f
        JOIN titles t ON t.id = f.title_id
        WHERE f.user_id = $1 AND t.type = $2 AND t.simkl_id = $3
        LIMIT 1
        "#,
    )
    .bind(context.user_id)
    .bind(media_type)
    .bind(simkl_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let favorited = favorite_id.is_some();
    let favorite_category_ids: Vec<String> = match favorite_id {
        Some(favorite_id) => {
            let ids: Vec<Uuid> = sqlx::query_scalar(
                r#"
                SELECT fc.id
                FROM favorite_category_items fci
                JOIN favorite_categories fc ON fc.id = fci.category_id
                WHERE fci.user_id = $1 AND fci.favorite_id = $2
                ORDER BY fc.is_default DESC, fc.sort_order ASC, lower(fc.name) ASC, fc.id ASC
                "#,
            )
            .bind(context.user_id)
            .bind(favorite_id)
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::internal)?;
            ids.into_iter().map(|id| id.to_string()).collect()
        }
        None => Vec::new(),
    };

    let title_ref = format_title_ref(simkl_id);
    let progress_filter = ProgressWebsiteFilter {
        view: ProgressView::History,
        media_type: Some(media_type.to_string()),
        title_ref: Some(title_ref.clone()),
    };
    let (progress_rows, _) = services::progress::list_progress_website(
        &state.pool,
        context.user_id,
        &progress_filter,
        1,
        0,
    )
    .await?;
    let progress_json = match progress_rows.first() {
        Some(record) => {
            let cards = load_title_cards(&state.pool, &[record.title_id]).await?;
            progress_view(record, &cards)
        }
        None => Value::Null,
    };

    detail.user_state = Some(json!({
        "favorited": favorited,
        "favorite_category_ids": favorite_category_ids,
        "progress": progress_json,
    }));
    Ok(Json(json!(detail)))
}

async fn get_episodes(
    State(state): State<AppState>,
    Path((media_type_raw, simkl_id_raw)): Path<(String, String)>,
    payload: Result<Query<EpisodesQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let media_type = crate::routes::parse_media_type(media_type_raw.trim(), "type")?;
    if media_type == "movie" {
        return Err(crate::routes::validation_error(
            "type",
            "episodes are only available for tv and anime",
        ));
    }
    if let Some(season) = query.season {
        if !(0..=9999).contains(&season) {
            return Err(invalid_query(Some("season")));
        }
    }
    let simkl_id = parse_simkl_id_path(&simkl_id_raw)?;
    let service = require_simkl(&state)?;
    let mut response = service
        .episodes(media_type, simkl_id)
        .await
        .map_err(ApiError::from)?;
    if let Some(season) = query.season {
        response.items.retain(|episode| episode.season == season);
        if response.items.is_empty() {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "SEASON_NOT_FOUND",
                "Season not found",
            ));
        }
    }
    Ok(Json(json!(response)))
}

async fn get_recommendations(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Query<RecommendationsQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<ResponseJson> {
    let query = parse_query(payload)?;
    let limit = query.limit.unwrap_or(20);
    if !(1..=50).contains(&limit) {
        return Err(invalid_query(Some("limit")));
    }

    let rows = sqlx::query_as::<_, RecommendationRow>(
        r#"
        WITH seen AS (
            SELECT title_id FROM favorites WHERE user_id = $1
            UNION
            SELECT title_id FROM watch_progress WHERE user_id = $1
        ),
        user_genres AS (
            SELECT DISTINCT g.genre
            FROM titles t
            CROSS JOIN LATERAL jsonb_array_elements_text(t.genres) AS g(genre)
            WHERE t.id IN (SELECT title_id FROM seen)
        )
        SELECT t.type AS media_type, t.simkl_id, t.title, t.overview,
               t.poster_url, t.fanart_url, t.release_year, t.genres,
               t.rating, t.status, t.simkl_url,
               CASE
                   WHEN NOT EXISTS (SELECT 1 FROM user_genres) THEN 0
                   ELSE (
                       SELECT count(*)
                       FROM jsonb_array_elements_text(t.genres) AS g(genre)
                       WHERE g.genre IN (SELECT genre FROM user_genres)
                   )
               END AS genre_overlap
        FROM titles t
        WHERE t.title IS NOT NULL
          AND NOT (t.id IN (SELECT title_id FROM seen))
          AND (
              NOT EXISTS (SELECT 1 FROM user_genres)
              OR EXISTS (
                  SELECT 1
                  FROM jsonb_array_elements_text(t.genres) AS g(genre)
                  WHERE g.genre IN (SELECT genre FROM user_genres)
              )
          )
        ORDER BY genre_overlap DESC, t.rating DESC NULLS LAST,
                 t.updated_at DESC, t.simkl_id ASC
        LIMIT $2
        "#,
    )
    .bind(context.user_id)
    .bind(i64::from(limit))
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let items: Vec<TitleCard> = rows
        .into_iter()
        .map(|row| {
            let _ = row.genre_overlap;
            let genres: Vec<String> = serde_json::from_value(row.genres).unwrap_or_default();
            TitleCard {
                title_ref: format_title_ref(row.simkl_id),
                media_type: row.media_type,
                simkl_id: row.simkl_id.to_string(),
                title: row.title.unwrap_or_default(),
                overview: row.overview,
                poster_url: row.poster_url,
                fanart_url: row.fanart_url,
                year: row.release_year.map(i32::from),
                genres,
                rating: row.rating,
                status: row.status,
                simkl_url: row.simkl_url,
                stale: false,
            }
        })
        .collect();

    let response = RecommendationsResponse {
        items,
        source: "local".to_string(),
    };
    Ok(Json(json!(response)))
}

#[derive(FromRow)]
struct RecommendationRow {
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
    genre_overlap: i64,
}

fn parse_simkl_id_path(raw: &str) -> ApiResult<i64> {
    let value = raw.trim();
    if value.is_empty() || !value.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(invalid_query(Some("simkl_id")));
    }
    let id = value
        .parse::<i64>()
        .map_err(|_| invalid_query(Some("simkl_id")))?;
    if id <= 0 {
        return Err(invalid_query(Some("simkl_id")));
    }
    Ok(id)
}

type ResponseJson = Json<Value>;
