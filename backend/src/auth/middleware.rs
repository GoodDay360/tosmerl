use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{
    auth::session::{authenticate_session, parse_cookie, single_header, SESSION_COOKIE},
    crypto::constant_time_eq,
    error::ApiError,
    state::AppState,
};

#[derive(Clone)]
pub struct AuthContext {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
    pub role: String,
    pub api_access_enabled: bool,
    pub locale: String,
    pub theme: String,
    pub accent: String,
    pub must_change_password: bool,
    pub csrf_token: String,
    pub session_expires_at: DateTime<Utc>,
}

impl AuthContext {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

pub fn is_unsafe_method(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

pub fn verify_csrf(headers: &HeaderMap, expected: &str) -> Result<(), ApiError> {
    let Some(provided) = single_header(headers, "x-csrf-token") else {
        return Err(ApiError::csrf_invalid());
    };
    if constant_time_eq(provided, expected) {
        Ok(())
    } else {
        Err(ApiError::csrf_invalid())
    }
}

pub async fn authenticate_request(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<AuthContext, ApiError> {
    let Some(raw_token) = parse_cookie(headers, SESSION_COOKIE) else {
        return Err(ApiError::auth_required());
    };
    let session = authenticate_session(&state.pool, &raw_token)
        .await
        .map_err(ApiError::internal)?;
    let Some(session) = session else {
        return Err(ApiError::auth_required());
    };
    Ok(AuthContext {
        session_id: session.session_id,
        user_id: session.user_id,
        username: session.username,
        role: session.role,
        api_access_enabled: session.api_access_enabled,
        locale: session.locale,
        theme: session.theme,
        accent: session.accent,
        must_change_password: session.must_change_password,
        csrf_token: session.csrf_token,
        session_expires_at: session.expires_at,
    })
}

pub async fn require_session(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let context = match authenticate_request(&state, request.headers()).await {
        Ok(context) => context,
        Err(error) => return error.into_response(),
    };

    if is_unsafe_method(request.method()) {
        if let Err(error) = verify_csrf(request.headers(), &context.csrf_token) {
            return error.into_response();
        }
    }

    request.extensions_mut().insert(context);
    next.run(request).await
}

pub async fn require_ready_session(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let context = match authenticate_request(&state, request.headers()).await {
        Ok(context) => context,
        Err(error) => return error.into_response(),
    };

    if context.must_change_password {
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "PASSWORD_CHANGE_REQUIRED",
            "Password change is required before using this endpoint",
        )
        .into_response();
    }

    if is_unsafe_method(request.method()) {
        if let Err(error) = verify_csrf(request.headers(), &context.csrf_token) {
            return error.into_response();
        }
    }

    request.extensions_mut().insert(context);
    next.run(request).await
}
