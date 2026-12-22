//! Bearer-token authentication boundary for `/api/v1`.
//!
//! Handlers depend only on `ApiPrincipal` and the scope helper, never on the
//! Authorization header or token tables directly, so a future OAuth 2.0 + PKCE
//! authenticator can plug in behind `ApiAuthenticator`.

use std::{future::Future, net::IpAddr, pin::Pin, sync::Arc};

use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{
    client_ip::ClientIp,
    error::ApiError,
    services::tokens::{self, ApiPrincipal},
    state::AppState,
};

use super::rate_limit::{rate_limit_error, ExternalRateLimits, LimitScope};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Pluggable external-API authentication boundary (personal token now, OAuth
/// 2.0 + PKCE later).
pub trait ApiAuthenticator: Send + Sync {
    fn authenticate<'a>(
        &'a self,
        state: &'a AppState,
        headers: &'a HeaderMap,
    ) -> BoxFuture<'a, Result<ApiPrincipal, ApiError>>;
}

/// Current authenticator: personal tokens parsed from exactly one
/// `Authorization: Bearer <token>` header and checked in PostgreSQL.
pub struct PersonalTokenAuthenticator;

impl ApiAuthenticator for PersonalTokenAuthenticator {
    fn authenticate<'a>(
        &'a self,
        state: &'a AppState,
        headers: &'a HeaderMap,
    ) -> BoxFuture<'a, Result<ApiPrincipal, ApiError>> {
        Box::pin(async move {
            let raw_token = parse_bearer_token(headers)?;
            tokens::authenticate_token(&state.pool, &raw_token)
                .await
                .map_err(ApiError::from)
        })
    }
}

fn parse_bearer_token(headers: &HeaderMap) -> Result<String, ApiError> {
    let missing = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "TOKEN_MISSING",
            "Bearer token required",
        )
    };
    let invalid = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "TOKEN_INVALID",
            "Bearer token is invalid",
        )
    };

    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let Some(first) = values.next() else {
        return Err(missing());
    };
    if values.next().is_some() {
        return Err(invalid());
    }
    let Ok(text) = first.to_str() else {
        return Err(invalid());
    };
    let Some((scheme, credentials)) = text.split_once(' ') else {
        return Err(invalid());
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Err(invalid());
    }
    if credentials.is_empty() || credentials.chars().any(char::is_whitespace) {
        return Err(invalid());
    }
    Ok(credentials.to_string())
}

fn is_failed_auth_code(code: &str) -> bool {
    matches!(
        code,
        "TOKEN_MISSING" | "TOKEN_INVALID" | "TOKEN_REVOKED" | "TOKEN_EXPIRED"
    )
}

#[derive(Clone)]
pub struct ApiAuthState {
    pub app: AppState,
    pub limits: Arc<ExternalRateLimits>,
    pub authenticator: Arc<dyn ApiAuthenticator>,
}

/// Every `/api/v1` route passes through here: failed-auth per-IP check,
/// token authentication, per-token/per-user rate limits, then token use
/// counters.
pub async fn require_api_principal(
    State(auth): State<ApiAuthState>,
    mut request: Request,
    next: Next,
) -> Response {
    let ip = request
        .extensions()
        .get::<ClientIp>()
        .map(|client| client.0)
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));

    if let Err(retry_after) = auth.limits.check_failed_auth(ip) {
        return rate_limit_error(retry_after, LimitScope::Ip).into_response();
    }

    let method = request.method().clone();
    match auth
        .authenticator
        .authenticate(&auth.app, request.headers())
        .await
    {
        Ok(principal) => {
            let is_write = matches!(
                method,
                Method::POST | Method::PUT | Method::PATCH | Method::DELETE
            );
            if let Err((scope, retry_after)) =
                auth.limits
                    .check_request(principal.token_id(), principal.user_id, is_write)
            {
                return rate_limit_error(retry_after, scope).into_response();
            }
            if let Err(error) = tokens::record_token_use(&auth.app.pool, principal.token_id()).await
            {
                return ApiError::internal(error).into_response();
            }
            request.extensions_mut().insert(principal);
            next.run(request).await
        }
        Err(error) => {
            if is_failed_auth_code(error.code()) {
                auth.limits.record_failed_auth(ip);
            }
            error.into_response()
        }
    }
}

/// Enforce one canonical scope; missing scope is 403 `INSUFFICIENT_SCOPE`
/// with `details.required_scope`. Admin role grants nothing here.
pub fn require_scope(principal: &ApiPrincipal, scope: &'static str) -> Result<(), ApiError> {
    if principal.has_scope(scope) {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "INSUFFICIENT_SCOPE",
            "Token does not have the required scope",
        )
        .with_details(json!({ "required_scope": scope })))
    }
}
