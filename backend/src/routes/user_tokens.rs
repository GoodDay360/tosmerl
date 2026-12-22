//! Website API token management and in-app API docs route (full mode only).
//! Everyone authenticates with the website session cookie + CSRF; these routes
//! never accept a bearer token.

use axum::{
    body::Body,
    extract::{rejection::JsonRejection, Extension, Path, State},
    http::{header, HeaderValue, StatusCode},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::{get, patch},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    auth::middleware::{require_ready_session, AuthContext},
    client_ip::ClientIp,
    error::{ApiError, ApiResult},
    services::{
        tokens::{self, CreatedToken, TokenActor},
        ServiceError,
    },
    state::AppState,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenCreateBody {
    name: String,
    #[serde(default)]
    scopes: Option<Vec<String>>,
    expires_in_days: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenRenameBody {
    name: String,
}

fn token_json(token: &CreatedToken) -> Value {
    json!({
        "token": token.token,
        "token_meta": token.meta.to_website_json(),
    })
}

fn with_no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn parse_token_id(raw: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(raw).map_err(|_| ApiError::from(ServiceError::TokenNotFound))
}

/// GET /api/user/api-access
async fn get_api_access(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> ApiResult<Response> {
    let enabled = tokens::get_api_access_enabled(&state.pool, context.user_id).await?;
    Ok(with_no_store(
        Json(json!({ "enabled": enabled })).into_response(),
    ))
}

/// GET /api/user/tokens
async fn list_tokens(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> ApiResult<Response> {
    let items: Vec<Value> = tokens::list_tokens(&state.pool, context.user_id)
        .await?
        .iter()
        .map(|record| record.to_website_json())
        .collect();
    Ok(with_no_store(
        Json(json!({ "items": items })).into_response(),
    ))
}

/// POST /api/user/tokens — returns the full token exactly once.
async fn create_token(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<TokenCreateBody>, JsonRejection>,
) -> ApiResult<Response> {
    let body = payload
        .map(|Json(value)| value)
        .map_err(ApiError::from_json_rejection)?;
    let actor = TokenActor {
        actor_type: "user",
        actor_user_id: Some(context.user_id),
        actor_label: &context.username,
        ip: Some(client_ip.0),
    };
    let created = tokens::create_token(
        &state.pool,
        context.user_id,
        &body.name,
        body.scopes,
        body.expires_in_days,
        state.config.public_api_enabled,
        &actor,
        "user.token.create",
    )
    .await?;
    let response = (StatusCode::CREATED, Json(token_json(&created))).into_response();
    Ok(with_no_store(response))
}

/// PATCH /api/user/tokens/{id}
async fn rename_token(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Extension(client_ip): Extension<ClientIp>,
    Path(token_id_raw): Path<String>,
    payload: Result<Json<TokenRenameBody>, JsonRejection>,
) -> ApiResult<Response> {
    let token_id = parse_token_id(&token_id_raw)?;
    let body = payload
        .map(|Json(value)| value)
        .map_err(ApiError::from_json_rejection)?;
    let actor = TokenActor {
        actor_type: "user",
        actor_user_id: Some(context.user_id),
        actor_label: &context.username,
        ip: Some(client_ip.0),
    };
    let meta = tokens::rename_token(
        &state.pool,
        context.user_id,
        token_id,
        &body.name,
        &actor,
        "user.token.rename",
    )
    .await?;
    Ok(with_no_store(Json(meta.to_website_json()).into_response()))
}

/// DELETE /api/user/tokens/{id} — revokes immediately (idempotent).
async fn revoke_token(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Extension(client_ip): Extension<ClientIp>,
    Path(token_id_raw): Path<String>,
) -> ApiResult<Response> {
    let token_id = parse_token_id(&token_id_raw)?;
    let actor = TokenActor {
        actor_type: "user",
        actor_user_id: Some(context.user_id),
        actor_label: &context.username,
        ip: Some(client_ip.0),
    };
    tokens::revoke_own_token(
        &state.pool,
        context.user_id,
        token_id,
        &actor,
        "user.token.revoke",
    )
    .await?;
    Ok(with_no_store(StatusCode::NO_CONTENT.into_response()))
}

/// GET /api/docs/openapi.json — full OpenAPI 3.1 document, login required.
async fn get_openapi() -> ApiResult<Response> {
    let spec = crate::openapi::spec_json();
    let mut response = Body::from(spec).into_response();
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// Router for the website token management and docs paths, relative to `/api`
/// (so merge it into the website API router).
pub fn router(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/user/api-access", get(get_api_access))
        .route("/user/tokens", get(list_tokens).post(create_token))
        .route(
            "/user/tokens/{id}",
            patch(rename_token).delete(revoke_token),
        )
        .route("/docs/openapi.json", get(get_openapi))
        .route_layer(from_fn_with_state(state.clone(), require_ready_session))
}
