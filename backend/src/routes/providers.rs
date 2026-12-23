use axum::{
    extract::{Query, State},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    error::{ApiError, ApiResult},
    providers::{self, parse_resolve_target},
    routes::parse_query,
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(list_providers))
        .route("/providers/resolve", get(resolve_provider))
}

async fn list_providers(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let items = providers::list_enabled_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveQuery {
    title_ref: String,
    #[serde(rename = "type")]
    media_type: String,
    season: Option<String>,
    episode: Option<String>,
    audio: Option<String>,
    start_at: Option<String>,
    provider_id: Option<String>,
}

async fn resolve_provider(
    State(state): State<AppState>,
    payload: Result<Query<ResolveQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<Value>> {
    let query = parse_query(payload)?;
    let target = parse_resolve_target(
        &query.title_ref,
        &query.media_type,
        query.season.as_deref(),
        query.episode.as_deref(),
        query.audio.as_deref(),
        query.start_at.as_deref(),
        query.provider_id.as_deref(),
    )?;
    let response =
        providers::resolve_providers(&state.pool, state.config.frontend_url.as_deref(), target)
            .await?;
    Ok(Json(json!(response)))
}
