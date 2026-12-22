use std::time::Duration;

use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    middleware::{from_fn, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::json;

use crate::{
    admin, auth,
    auth::middleware::require_ready_session,
    error::ApiError,
    middleware::{
        external_api_cors, insert_client_ip, request_id_middleware, security_headers,
        website_origin_cors,
    },
    routes,
    state::AppState,
    static_files,
};

const API_BODY_LIMIT_BYTES: usize = 64 * 1024;

async fn health(State(state): State<AppState>) -> Response {
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.pool),
    )
    .await;
    match result {
        Ok(Ok(_)) => (StatusCode::OK, Json(json!({"status": "ok"}))).into_response(),
        Ok(Err(error)) => {
            tracing::warn!(error = %error, "health check database query failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "unavailable"})),
            )
                .into_response()
        }
        Err(_) => {
            tracing::warn!("health check database query timed out");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "unavailable"})),
            )
                .into_response()
        }
    }
}

async fn api_not_found() -> ApiError {
    ApiError::not_found()
}

async fn api_method_not_allowed() -> ApiError {
    ApiError::method_not_allowed()
}

pub fn build_router(state: AppState) -> Router {
    let mut app = Router::new().route("/health", get(health));

    if state.config.mode.is_full() {
        let protected_website = Router::new()
            .merge(routes::catalog::router())
            .merge(routes::providers::router())
            .merge(routes::categories::router())
            .merge(routes::favorites::router())
            .merge(routes::progress::router())
            .route_layer(from_fn_with_state(state.clone(), require_ready_session));

        let admin_routes = admin::router()
            .merge(routes::admin_providers::router())
            .merge(routes::admin_simkl::router());

        let website_api = Router::new()
            .merge(auth::routes::router(&state))
            .merge(protected_website)
            .merge(routes::user_tokens::router(&state))
            .nest("/admin", admin_routes)
            .fallback(api_not_found)
            .method_not_allowed_fallback(api_method_not_allowed)
            .layer(from_fn_with_state(state.clone(), website_origin_cors))
            .layer(DefaultBodyLimit::max(API_BODY_LIMIT_BYTES));
        app = app.nest("/api", website_api);

        if state.config.public_api_enabled {
            let external_api = Router::new()
                .merge(routes::api_v1::router(&state))
                .fallback(api_not_found)
                .method_not_allowed_fallback(api_method_not_allowed)
                .layer(from_fn_with_state(state.clone(), external_api_cors))
                .layer(DefaultBodyLimit::max(API_BODY_LIMIT_BYTES));
            app = app.nest("/api/v1", external_api);
        }
    } else {
        // sync-only: only /health and /api/v1 exist.
        let external_api = Router::new()
            .merge(routes::api_v1::router(&state))
            .fallback(api_not_found)
            .method_not_allowed_fallback(api_method_not_allowed)
            .layer(from_fn_with_state(state.clone(), external_api_cors))
            .layer(DefaultBodyLimit::max(API_BODY_LIMIT_BYTES));
        app = app.nest("/api/v1", external_api);
    }

    if state.config.frontend_dist.is_some()
        && state.config.mode.is_full()
        && state.config.app_env.is_production()
    {
        app = app.fallback(static_files::handler);
    }

    app.layer(from_fn_with_state(state.clone(), security_headers))
        .layer(from_fn_with_state(state.clone(), insert_client_ip))
        .layer(from_fn(request_id_middleware))
        .with_state(state)
}
