use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    auth::middleware::AuthContext,
    error::{ApiError, ApiResult},
    routes::{category_view, load_category_counts, parse_json, parse_uuid_path},
    services::{
        categories::{self, CategoryPatch},
        ServiceError,
    },
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/categories", get(list_categories).post(create_category))
        .route(
            "/categories/{id}",
            patch(update_category).delete(delete_category),
        )
        .route("/categories/reorder", put(reorder_categories))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCategoryBody {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateCategoryBody {
    name: Option<String>,
    sort_order: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReorderBody {
    category_ids: Vec<String>,
}

async fn list_categories(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> ApiResult<Json<Value>> {
    let records = categories::list_categories(&state.pool, context.user_id).await?;
    let counts = load_category_counts(&state.pool, context.user_id).await?;
    let items: Vec<Value> = records
        .iter()
        .map(|record| category_view(record, counts.get(&record.id).copied().unwrap_or(0)))
        .collect();
    Ok(Json(json!({ "items": items })))
}

async fn create_category(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<CreateCategoryBody>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let body = parse_json(payload)?;
    let record = categories::create_category(&state.pool, context.user_id, &body.name).await?;
    Ok((StatusCode::CREATED, Json(category_view(&record, 0))))
}

async fn update_category(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(category_id_raw): Path<String>,
    payload: Result<Json<UpdateCategoryBody>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let category_id = parse_uuid_path(
        &category_id_raw,
        ApiError::from(ServiceError::CategoryNotFound),
    )?;
    let body = parse_json(payload)?;
    let record = categories::update_category(
        &state.pool,
        context.user_id,
        category_id,
        CategoryPatch {
            name: body.name,
            sort_order: body.sort_order,
        },
    )
    .await?;
    let counts = load_category_counts(&state.pool, context.user_id).await?;
    let count = counts.get(&record.id).copied().unwrap_or(0);
    Ok(Json(category_view(&record, count)))
}

async fn delete_category(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Path(category_id_raw): Path<String>,
) -> ApiResult<StatusCode> {
    let category_id = parse_uuid_path(
        &category_id_raw,
        ApiError::from(ServiceError::CategoryNotFound),
    )?;
    categories::delete_category(&state.pool, context.user_id, category_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reorder_categories(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<ReorderBody>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = parse_json(payload)?;
    let mut ids = Vec::with_capacity(body.category_ids.len());
    for raw in &body.category_ids {
        let id = Uuid::parse_str(raw).map_err(|_| {
            ApiError::from(ServiceError::CategoryOrderInvalid(
                "category_ids contains an invalid id".to_string(),
            ))
        })?;
        ids.push(id);
    }
    let records = categories::reorder_categories(&state.pool, context.user_id, &ids).await?;
    let counts = load_category_counts(&state.pool, context.user_id).await?;
    let items: Vec<Value> = records
        .iter()
        .map(|record| category_view(record, counts.get(&record.id).copied().unwrap_or(0)))
        .collect();
    Ok(Json(json!({ "items": items })))
}
