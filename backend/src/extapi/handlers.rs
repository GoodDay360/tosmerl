//! `/api/v1` endpoint handlers. Each handler depends only on the authenticated
//! `ApiPrincipal`, scope checks and the shared service layer.

use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, Extension, Path, State},
    http::{HeaderMap, StatusCode, Uri},
    response::Response,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::{
    error::ApiError,
    services::{
        categories::{self, CategoryPatch},
        favorites, progress,
        sync::{self, CategorySyncFilter, FavoriteSyncFilter, ProgressSyncFilter},
        tokens::{ApiPrincipal, ALL_SCOPES},
        ServiceError,
    },
    state::AppState,
    time::format_timestamp,
};

use super::{
    auth::require_scope,
    idempotency::{self, IdempotencyClaim},
    parse::{
        empty_response, json_response, parse_body_map, parse_category_create, parse_category_ids,
        parse_category_update, parse_favorite_input, parse_progress_input_map, parse_query,
        query_bool, query_cursor, query_limit, query_media_type, query_title_ref,
        query_updated_since, reject_unknown_fields, validate_title_ref_path, ItemError,
    },
};

// `/me` and `/activities` use `ProgressWebsiteFilter`/`ProgressView` re-exports
// kept available for website handlers through the service module.

fn page_json(items: Vec<Value>, next_cursor: Option<String>, has_more: bool) -> Value {
    json!({
        "items": items,
        "next_cursor": next_cursor,
        "has_more": has_more,
    })
}

pub async fn get_server(
    State(state): State<AppState>,
    Extension(_principal): Extension<ApiPrincipal>,
) -> Result<Response, ApiError> {
    let full = state.config.mode.is_full();
    let body = json!({
        "name": "TosMerl",
        "version": env!("CARGO_PKG_VERSION"),
        "mode": state.config.mode.as_str(),
        "features": {
            "website": full,
            "simkl": full,
            "providers": full,
            "admin_dashboard": full,
            "external_api": true,
        },
        "scopes": ALL_SCOPES,
        "limits": {
            "limit_default": 50,
            "limit_max": 100,
            "batch_max": 100,
        },
    });
    Ok(json_response(StatusCode::OK, body))
}

pub async fn get_me(Extension(principal): Extension<ApiPrincipal>) -> Result<Response, ApiError> {
    require_scope(&principal, "profile:read")?;
    let body = json!({
        "user": {
            "id": principal.user_id.to_string(),
            "username": principal.username,
            "locale": principal.locale,
        },
        "token": {
            "id": principal.token_id().to_string(),
            "name": principal.token_name,
            "scopes": principal.scopes,
            "expires_at": format_timestamp(principal.expires_at),
        },
    });
    Ok(json_response(StatusCode::OK, body))
}

pub async fn get_activities(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
) -> Result<Response, ApiError> {
    let activities = sync::get_activities(&state.pool, principal.user_id).await?;
    let mut body = Map::new();
    body.insert(
        "server_time".to_string(),
        json!(format_timestamp(activities.server_time)),
    );
    if principal.has_scope("favorites:read") {
        body.insert(
            "favorites".to_string(),
            json!({ "updated_at": activities.favorites.map(format_timestamp) }),
        );
    }
    if principal.has_scope("categories:read") {
        body.insert(
            "categories".to_string(),
            json!({ "updated_at": activities.categories.map(format_timestamp) }),
        );
    }
    if principal.has_scope("progress:read") {
        body.insert(
            "progress".to_string(),
            json!({ "updated_at": activities.progress.map(format_timestamp) }),
        );
    }
    Ok(json_response(StatusCode::OK, Value::Object(body)))
}

pub async fn list_favorites(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    uri: Uri,
) -> Result<Response, ApiError> {
    require_scope(&principal, "favorites:read")?;
    let params = parse_query(
        &uri,
        &[
            "type",
            "category",
            "uncategorized",
            "updated_since",
            "limit",
            "cursor",
        ],
    )?;
    let limit = query_limit(&params)?;
    let cursor = query_cursor(&params).map(str::to_string);
    let media_type = query_media_type(&params)?;
    let uncategorized = query_bool(&params, "uncategorized")?.unwrap_or(false);
    let category_raw = params.get("category").cloned();
    if category_raw.is_some() && uncategorized {
        return Err(ItemError::invalid_query("uncategorized").into());
    }
    let category_id = match category_raw {
        Some(raw) => Some(
            Uuid::parse_str(&raw).map_err(|_| ApiError::from(ServiceError::CategoryNotFound))?,
        ),
        None => None,
    };
    let updated_since = query_updated_since(&params)?;

    let filter = FavoriteSyncFilter {
        media_type,
        category_id,
        uncategorized,
        updated_since,
    };
    let page = sync::list_favorites_sync(
        &state.pool,
        principal.user_id,
        &filter,
        cursor.as_deref(),
        limit,
    )
    .await?;
    let items: Vec<Value> = page
        .items
        .iter()
        .map(|item| item.to_external_json())
        .collect();
    Ok(json_response(
        StatusCode::OK,
        page_json(items, page.next_cursor, page.has_more),
    ))
}

pub async fn put_favorite(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    Path(title_ref_raw): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "favorites:write")?;
    let title_ref = validate_title_ref_path(&title_ref_raw)?;
    let (_raw, map) = parse_body_map(body, &headers)?;
    let media_type = parse_favorite_input(&map)?;
    let favorite =
        favorites::put_favorite(&state.pool, principal.user_id, &title_ref, &media_type).await?;
    Ok(json_response(StatusCode::OK, favorite.to_external_json()))
}

pub async fn delete_favorite(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    Path(title_ref_raw): Path<String>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "favorites:write")?;
    let title_ref = validate_title_ref_path(&title_ref_raw)?;
    favorites::delete_favorite(&state.pool, principal.user_id, &title_ref).await?;
    Ok(empty_response(StatusCode::NO_CONTENT))
}

pub async fn replace_favorite_categories(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    Path(title_ref_raw): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "favorites:write")?;
    let title_ref = validate_title_ref_path(&title_ref_raw)?;
    let (_raw, map) = parse_body_map(body, &headers)?;
    let category_ids = parse_category_ids(&map)?;
    let favorite = favorites::set_favorite_categories(
        &state.pool,
        principal.user_id,
        &title_ref,
        &category_ids,
    )
    .await?;
    Ok(json_response(StatusCode::OK, favorite.to_external_json()))
}

pub async fn list_categories(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    uri: Uri,
) -> Result<Response, ApiError> {
    require_scope(&principal, "categories:read")?;
    let params = parse_query(&uri, &["updated_since", "limit", "cursor"])?;
    let limit = query_limit(&params)?;
    let cursor = query_cursor(&params).map(str::to_string);
    let updated_since = query_updated_since(&params)?;
    let filter = CategorySyncFilter { updated_since };
    let page = sync::list_categories_sync(
        &state.pool,
        principal.user_id,
        &filter,
        cursor.as_deref(),
        limit,
    )
    .await?;
    let items: Vec<Value> = page
        .items
        .iter()
        .map(|item| item.to_external_json())
        .collect();
    Ok(json_response(
        StatusCode::OK,
        page_json(items, page.next_cursor, page.has_more),
    ))
}

pub async fn create_category(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    headers: HeaderMap,
    uri: Uri,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "categories:write")?;
    let (raw_body, map) = parse_body_map(body, &headers)?;
    let name = parse_category_create(&map)?;
    let claim = idempotency::claim(
        &state.pool,
        principal.user_id,
        principal.token_id(),
        &headers,
        uri.path(),
        &raw_body,
    )
    .await?;

    match claim {
        None => {
            let category =
                categories::create_category(&state.pool, principal.user_id, &name).await?;
            Ok(json_response(
                StatusCode::CREATED,
                category.to_external_json(),
            ))
        }
        Some(IdempotencyClaim::Replay(response)) => Ok(response),
        Some(IdempotencyClaim::Execute(row_id)) => {
            match categories::create_category(&state.pool, principal.user_id, &name).await {
                Ok(category) => {
                    let value = category.to_external_json();
                    idempotency::complete(&state.pool, row_id, StatusCode::CREATED, &value).await?;
                    Ok(json_response(StatusCode::CREATED, value))
                }
                Err(error) => {
                    if let Err(release_error) = idempotency::release(&state.pool, row_id).await {
                        tracing::warn!(
                            error = %release_error.code(),
                            "failed to release idempotency key after error"
                        );
                    }
                    Err(error.into())
                }
            }
        }
    }
}

pub async fn update_category(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    Path(category_id_raw): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "categories:write")?;
    let category_id = Uuid::parse_str(&category_id_raw)
        .map_err(|_| ApiError::from(ServiceError::CategoryNotFound))?;
    let (_raw, map) = parse_body_map(body, &headers)?;
    let patch: CategoryPatch = parse_category_update(&map)?;
    let category =
        categories::update_category(&state.pool, principal.user_id, category_id, patch).await?;
    Ok(json_response(StatusCode::OK, category.to_external_json()))
}

pub async fn delete_category(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    Path(category_id_raw): Path<String>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "categories:write")?;
    let category_id = Uuid::parse_str(&category_id_raw)
        .map_err(|_| ApiError::from(ServiceError::CategoryNotFound))?;
    categories::delete_category(&state.pool, principal.user_id, category_id).await?;
    Ok(empty_response(StatusCode::NO_CONTENT))
}

pub async fn list_progress(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    uri: Uri,
) -> Result<Response, ApiError> {
    require_scope(&principal, "progress:read")?;
    let params = parse_query(
        &uri,
        &[
            "type",
            "title_ref",
            "watched",
            "updated_since",
            "limit",
            "cursor",
        ],
    )?;
    let limit = query_limit(&params)?;
    let cursor = query_cursor(&params).map(str::to_string);
    let media_type = query_media_type(&params)?;
    let title_ref = query_title_ref(&params)?;
    let watched = query_bool(&params, "watched")?;
    let updated_since = query_updated_since(&params)?;

    let filter = ProgressSyncFilter {
        media_type,
        title_ref,
        watched,
        updated_since,
    };
    let page = sync::list_progress_sync(
        &state.pool,
        principal.user_id,
        &filter,
        cursor.as_deref(),
        limit,
    )
    .await?;
    let items: Vec<Value> = page
        .items
        .iter()
        .map(|item| item.to_external_json())
        .collect();
    Ok(json_response(
        StatusCode::OK,
        page_json(items, page.next_cursor, page.has_more),
    ))
}

pub async fn put_progress(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "progress:write")?;
    let (_raw, map) = parse_body_map(body, &headers)?;
    let input = parse_progress_input_map(&map).map_err(ApiError::from)?;
    let result = progress::put_progress(&state.pool, principal.user_id, input).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({
            "applied": result.applied,
            "progress": result.progress.to_external_json(),
        }),
    ))
}

struct BatchOutcome {
    results: Vec<Value>,
    applied: i64,
    ignored: i64,
    invalid: i64,
}

async fn run_progress_batch(state: &AppState, user_id: Uuid, items: &[Value]) -> BatchOutcome {
    let mut results = Vec::with_capacity(items.len());
    let mut applied = 0_i64;
    let mut ignored = 0_i64;
    let mut invalid = 0_i64;

    for (index, item) in items.iter().enumerate() {
        let Value::Object(map) = item else {
            // Structural item shape is checked before the batch runs.
            continue;
        };
        match parse_progress_input_map(map) {
            Err(item_error) => {
                invalid += 1;
                results.push(json!({
                    "index": index,
                    "outcome": "invalid",
                    "error": item_error.to_json(),
                }));
            }
            Ok(input) => match progress::put_progress(&state.pool, user_id, input).await {
                Ok(outcome) => {
                    let progress_json = outcome.progress.to_external_json();
                    if outcome.applied {
                        applied += 1;
                        results.push(json!({
                            "index": index,
                            "outcome": "applied",
                            "progress": progress_json,
                        }));
                    } else {
                        ignored += 1;
                        results.push(json!({
                            "index": index,
                            "outcome": "ignored_stale",
                            "progress": progress_json,
                        }));
                    }
                }
                Err(error) => {
                    invalid += 1;
                    let item_error = ItemError::from_service(error);
                    results.push(json!({
                        "index": index,
                        "outcome": "invalid",
                        "error": item_error.to_json(),
                    }));
                }
            },
        }
    }

    BatchOutcome {
        results,
        applied,
        ignored,
        invalid,
    }
}

pub async fn batch_progress(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    headers: HeaderMap,
    uri: Uri,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "progress:write")?;
    let (raw_body, map) = parse_body_map(body, &headers)?;
    reject_unknown_fields(&map, &["items"]).map_err(ApiError::from)?;

    let Some(items_value) = map.get("items") else {
        return Err(ItemError::validation("items", "items is required").into());
    };
    let Value::Array(items) = items_value else {
        return Err(ItemError::validation("items", "items must be an array").into());
    };
    if items.is_empty() || items.len() > 100 {
        return Err(
            ItemError::validation("items", "items must contain between 1 and 100 entries").into(),
        );
    }
    for (index, item) in items.iter().enumerate() {
        if !item.is_object() {
            return Err(ItemError::invalid_request_field(
                "Each batch item must be a JSON object",
                format!("items[{index}]"),
            )
            .into());
        }
    }

    let claim = idempotency::claim(
        &state.pool,
        principal.user_id,
        principal.token_id(),
        &headers,
        uri.path(),
        &raw_body,
    )
    .await?;

    match claim {
        None => {
            let outcome = run_progress_batch(&state, principal.user_id, items).await;
            let total = items.len() as i64;
            Ok(json_response(
                StatusCode::OK,
                json!({
                    "results": outcome.results,
                    "summary": {
                        "total": total,
                        "applied": outcome.applied,
                        "ignored": outcome.ignored,
                        "invalid": outcome.invalid,
                    }
                }),
            ))
        }
        Some(IdempotencyClaim::Replay(response)) => Ok(response),
        Some(IdempotencyClaim::Execute(row_id)) => {
            let outcome = run_progress_batch(&state, principal.user_id, items).await;
            let total = items.len() as i64;
            let value = json!({
                "results": outcome.results,
                "summary": {
                    "total": total,
                    "applied": outcome.applied,
                    "ignored": outcome.ignored,
                    "invalid": outcome.invalid,
                }
            });
            idempotency::complete(&state.pool, row_id, StatusCode::OK, &value).await?;
            Ok(json_response(StatusCode::OK, value))
        }
    }
}

pub async fn delete_progress(
    State(state): State<AppState>,
    Extension(principal): Extension<ApiPrincipal>,
    Path(progress_id_raw): Path<String>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "progress:write")?;
    let progress_id = Uuid::parse_str(&progress_id_raw)
        .map_err(|_| ApiError::from(ServiceError::ProgressNotFound))?;
    progress::delete_progress(&state.pool, principal.user_id, progress_id).await?;
    Ok(empty_response(StatusCode::NO_CONTENT))
}
