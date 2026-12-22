use axum::{
    extract::{rejection::JsonRejection, State},
    routing::{get, post},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    admin::AdminContext,
    client_ip::ClientIp,
    error::{ApiError, ApiResult},
    routes::{audit_admin, parse_json, parse_media_type, require_simkl, validation_error},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/simkl/status", get(get_status))
        .route("/simkl/refresh", post(refresh_title))
        .route("/simkl/cache/clear", post(clear_cache))
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SimklIdInput {
    Int(i64),
    Str(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefreshBody {
    #[serde(rename = "type")]
    media_type: String,
    simkl_id: SimklIdInput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearBody {
    scope: Option<String>,
}

fn parse_simkl_id(input: SimklIdInput) -> ApiResult<i64> {
    let parsed = match input {
        SimklIdInput::Int(value) => value,
        SimklIdInput::Str(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
                return Err(validation_error(
                    "simkl_id",
                    "simkl_id must be a positive integer",
                ));
            }
            trimmed
                .parse::<i64>()
                .map_err(|_| validation_error("simkl_id", "simkl_id must be a positive integer"))?
        }
    };
    if parsed <= 0 {
        return Err(validation_error(
            "simkl_id",
            "simkl_id must be a positive integer",
        ));
    }
    Ok(parsed)
}

async fn get_status(State(state): State<AppState>, _admin: AdminContext) -> ApiResult<Json<Value>> {
    let Some(service) = state.simkl.clone() else {
        return Ok(Json(json!({ "configured": false })));
    };
    let status = service.admin_status().await.map_err(ApiError::from)?;
    Ok(Json(status))
}

async fn refresh_title(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<RefreshBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let context = admin.0;
    let body = parse_json(payload)?;
    let media_type = parse_media_type(body.media_type.trim(), "type")?;
    let simkl_id = parse_simkl_id(body.simkl_id)?;
    let service = require_simkl(&state)?;
    let result = service
        .refresh_title(media_type, simkl_id)
        .await
        .map_err(ApiError::from)?;

    let title_ref = crate::services::format_title_ref(simkl_id);
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    audit_admin(
        &mut tx,
        &context,
        "admin.simkl.refresh",
        Some("title"),
        None,
        None,
        Some(&title_ref),
        json!({
            "type": media_type,
            "simkl_id": simkl_id,
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(result))
}

async fn clear_cache(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<ClearBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let context = admin.0;
    let body = parse_json(payload)?;
    let scope = body
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("all")
        .to_string();
    if !matches!(scope.as_str(), "all" | "expired") {
        return Err(validation_error("scope", "scope must be all or expired"));
    }
    let service = require_simkl(&state)?;
    let result = service.clear_cache(&scope).await.map_err(ApiError::from)?;

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    audit_admin(
        &mut tx,
        &context,
        "admin.simkl.cache_clear",
        Some("simkl_cache"),
        None,
        None,
        Some(&scope),
        json!({
            "scope": scope,
            "cleared": result,
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(result))
}
