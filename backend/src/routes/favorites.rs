use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    auth::middleware::AuthContext,
    error::{ApiError, ApiResult},
    routes::{
        favorite_view, invalid_query, load_title_cards, page_limit, parse_json, parse_media_type,
        parse_query,
    },
    services::{
        favorites::{self, FavoriteListFilter, FavoriteSort},
        ServiceError,
    },
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/favorites", get(list_favorites))
        .route(
            "/favorites/{title_ref}",
            put(put_favorite).delete(delete_favorite),
        )
        .route(
            "/favorites/{title_ref}/categories",
            put(replace_favorite_categories),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FavoritesQuery {
    #[serde(rename = "type")]
    media_type: Option<String>,
    #[serde(alias = "category")]
    category_id: Option<String>,
    uncategorized: Option<bool>,
    sort: Option<String>,
    page: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FavoritePutBody {
    #[serde(rename = "type")]
    media_type: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FavoriteCategoriesBody {
    category_ids: Vec<String>,
}

async fn list_favorites(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Query<FavoritesQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<Value>> {
    let query = parse_query(payload)?;
    let media_type = match query.media_type.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            Some(parse_media_type(raw.trim(), "type")?.to_string())
        }
        _ => None,
    };
    let category_id = match query.category_id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => {
            Some(Uuid::parse_str(raw).map_err(|_| ApiError::from(ServiceError::CategoryNotFound))?)
        }
        _ => None,
    };
    let uncategorized = query.uncategorized.unwrap_or(false);
    if uncategorized && category_id.is_some() {
        return Err(invalid_query(Some("uncategorized")));
    }
    let sort = match query.sort.as_deref().map(str::trim) {
        None | Some("") | Some("recent") => FavoriteSort::Recent,
        Some("last_watch") => FavoriteSort::LastWatch,
        Some("alphabetical") => FavoriteSort::Alphabetical,
        Some("release_date") => FavoriteSort::ReleaseDate,
        _ => return Err(invalid_query(Some("sort"))),
    };
    let (page, limit, offset) = page_limit(query.page, query.limit, 24, 100)?;

    let filter = FavoriteListFilter {
        media_type,
        category_id,
        uncategorized,
        sort,
    };
    let (records, has_more) =
        favorites::list_favorites_website(&state.pool, context.user_id, &filter, limit, offset)
            .await?;
    let title_ids: Vec<Uuid> = records.iter().map(|record| record.title_id).collect();
    let cards = load_title_cards(&state.pool, &title_ids).await?;
    let items: Vec<Value> = records
        .iter()
        .map(|record| favorite_view(record, &cards))
        .collect();
    Ok(Json(json!({
        "items": items,
        "page": page,
        "limit": limit,
        "has_more": has_more,
    })))
}

async fn put_favorite(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(title_ref): Path<String>,
    payload: Result<Json<FavoritePutBody>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = parse_json(payload)?;
    let record =
        favorites::put_favorite(&state.pool, context.user_id, &title_ref, &body.media_type).await?;
    let cards = load_title_cards(&state.pool, &[record.title_id]).await?;
    Ok(Json(favorite_view(&record, &cards)))
}

async fn delete_favorite(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(title_ref): Path<String>,
) -> ApiResult<StatusCode> {
    favorites::delete_favorite(&state.pool, context.user_id, &title_ref).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn replace_favorite_categories(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(title_ref): Path<String>,
    payload: Result<Json<FavoriteCategoriesBody>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = parse_json(payload)?;
    let mut category_ids = Vec::with_capacity(body.category_ids.len());
    for raw in &body.category_ids {
        let id =
            Uuid::parse_str(raw).map_err(|_| ApiError::from(ServiceError::CategoryNotFound))?;
        category_ids.push(id);
    }
    let record =
        favorites::set_favorite_categories(&state.pool, context.user_id, &title_ref, &category_ids)
            .await?;
    let cards = load_title_cards(&state.pool, &[record.title_id]).await?;
    Ok(Json(favorite_view(&record, &cards)))
}
