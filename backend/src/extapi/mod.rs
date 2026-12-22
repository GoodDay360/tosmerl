//! External user-data API (`/api/v1`). Mounted in full mode when
//! `PUBLIC_API_ENABLED=true` and always in sync-only mode.

pub mod auth;
pub mod handlers;
pub mod idempotency;
pub mod parse;
pub mod rate_limit;

use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    middleware::{from_fn, from_fn_with_state},
    routing::{delete, get, patch, post, put},
    Router,
};

use crate::state::AppState;

use self::{
    auth::{require_api_principal, ApiAuthState, ApiAuthenticator, PersonalTokenAuthenticator},
    parse::{transport_limits, API_BODY_LIMIT_BYTES, BATCH_BODY_LIMIT_BYTES},
    rate_limit::ExternalRateLimits,
};

/// Build the `/api/v1` routes (relative paths, no `/api/v1` prefix). The
/// caller nests this under `/api/v1` and supplies the fallback,
/// method-not-allowed fallback, CORS layer and security middleware.
///
/// The per-process rate limiters and authenticator are owned by this router
/// instance, so it must be built once per server state.
pub fn router(state: &AppState) -> Router<AppState> {
    let limits = Arc::new(ExternalRateLimits::new(
        state.config.api_read_limit_per_minute,
        state.config.api_write_limit_per_minute,
        state.config.api_failed_auth_limit_per_minute,
    ));
    let authenticator: Arc<dyn ApiAuthenticator> = Arc::new(PersonalTokenAuthenticator);
    let auth_state = ApiAuthState {
        app: state.clone(),
        limits,
        authenticator,
    };

    Router::new()
        .route("/server", get(handlers::get_server))
        .route("/me", get(handlers::get_me))
        .route("/activities", get(handlers::get_activities))
        .route("/favorites", get(handlers::list_favorites))
        .route(
            "/favorites/{title_ref}",
            put(handlers::put_favorite).delete(handlers::delete_favorite),
        )
        .route(
            "/favorites/{title_ref}/categories",
            put(handlers::replace_favorite_categories),
        )
        .route(
            "/categories",
            get(handlers::list_categories).post(handlers::create_category),
        )
        .route(
            "/categories/{id}",
            patch(handlers::update_category).delete(handlers::delete_category),
        )
        .route(
            "/progress",
            get(handlers::list_progress).put(handlers::put_progress),
        )
        .route(
            "/progress/batch",
            post(handlers::batch_progress).layer(DefaultBodyLimit::max(BATCH_BODY_LIMIT_BYTES)),
        )
        .route("/progress/{id}", delete(handlers::delete_progress))
        .route_layer(from_fn_with_state(auth_state, require_api_principal))
        .layer(DefaultBodyLimit::max(API_BODY_LIMIT_BYTES))
        .layer(from_fn(transport_limits))
}
