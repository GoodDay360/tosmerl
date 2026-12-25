use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use tracing::Instrument;
use uuid::Uuid;

use crate::{
    client_ip::{resolve_client_ip, ClientIp},
    error::ApiError,
    state::AppState,
};

#[derive(Clone, Debug)]
pub struct RequestId(pub String);

pub async fn request_id_middleware(mut request: Request, next: Next) -> Response {
    let request_id = Uuid::new_v4().to_string();
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));

    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let span = tracing::info_span!(
        "request",
        request_id = %request_id,
        method = %method,
        path = %path
    );
    let mut response = next.run(request).instrument(span).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

pub async fn insert_client_ip(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let client_ip = resolve_client_ip(peer, request.headers(), &state.config.trusted_proxies);
    request.extensions_mut().insert(ClientIp(client_ip));
    next.run(request).await
}

fn insert_static_header(headers: &mut HeaderMap, name: HeaderName, value: &'static str) {
    headers.insert(name, HeaderValue::from_static(value));
}

pub async fn security_headers(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    insert_static_header(
        headers,
        HeaderName::from_static("x-content-type-options"),
        "nosniff",
    );
    insert_static_header(
        headers,
        HeaderName::from_static("referrer-policy"),
        "strict-origin-when-cross-origin",
    );
    insert_static_header(
        headers,
        HeaderName::from_static("permissions-policy"),
        "camera=(), microphone=(), geolocation=(), payment=()",
    );
    insert_static_header(
        headers,
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    );
    if state.config.hsts {
        insert_static_header(
            headers,
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000",
        );
    }
    if path == "/health" || path == "/api" || path.starts_with("/api/") {
        insert_static_header(headers, header::CACHE_CONTROL, "no-store");
    }

    let is_html = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false);
    if is_html {
        insert_static_header(headers, header::X_FRAME_OPTIONS, "DENY");
    }
    response
}

fn origin_header(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::ORIGIN).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return Some(String::new());
    }
    match first.to_str() {
        Ok(value) => Some(value.to_string()),
        Err(_) => Some(String::new()),
    }
}

fn set_header(headers: &mut HeaderMap, name: &'static str, value: String) {
    if let Ok(value) = HeaderValue::from_str(&value) {
        headers.insert(HeaderName::from_static(name), value);
    }
}

fn append_vary_origin(headers: &mut HeaderMap) {
    let already_present = headers
        .get_all(header::VARY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| {
            value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("origin"))
        });
    if !already_present {
        headers.append(header::VARY, HeaderValue::from_static("Origin"));
    }
}

fn add_website_cors_headers(headers: &mut HeaderMap, allowed_origin: &str) {
    set_header(
        headers,
        "access-control-allow-origin",
        allowed_origin.to_string(),
    );
    set_header(
        headers,
        "access-control-allow-credentials",
        "true".to_string(),
    );
    set_header(
        headers,
        "access-control-allow-methods",
        "GET, POST, PUT, PATCH, DELETE, OPTIONS".to_string(),
    );
    set_header(
        headers,
        "access-control-allow-headers",
        "Content-Type, X-CSRF-Token, X-Session-Token, X-Preauth-Token".to_string(),
    );
    set_header(
        headers,
        "access-control-expose-headers",
        "Retry-After, X-Request-Id".to_string(),
    );
    set_header(headers, "access-control-max-age", "600".to_string());
    append_vary_origin(headers);
}

fn website_preflight(allowed_origin: &str) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    add_website_cors_headers(response.headers_mut(), allowed_origin);
    response
}

/// Website `/api` CORS and Origin enforcement. Unsafe methods must carry the
/// exact FRONTEND_URL Origin; disallowed Origins never receive CORS headers.
pub async fn website_origin_cors(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(expected_origin) = state.config.frontend_url.clone() else {
        return ApiError::internal("website origin missing in full mode").into_response();
    };
    let origin = origin_header(request.headers());
    let method = request.method().clone();

    if let Some(origin) = &origin {
        if origin != &expected_origin {
            return ApiError::invalid_origin().into_response();
        }
        if method == Method::OPTIONS {
            return website_preflight(&expected_origin);
        }
    } else if matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return ApiError::invalid_origin().into_response();
    }

    let mut response = next.run(request).await;
    if origin.is_some() {
        add_website_cors_headers(response.headers_mut(), &expected_origin);
    }
    response
}

fn add_external_cors_headers(headers: &mut HeaderMap, origin: &str) {
    set_header(headers, "access-control-allow-origin", origin.to_string());
    set_header(
        headers,
        "access-control-allow-methods",
        "GET, POST, PUT, PATCH, DELETE, OPTIONS".to_string(),
    );
    set_header(
        headers,
        "access-control-allow-headers",
        "Authorization, Content-Type, Idempotency-Key".to_string(),
    );
    set_header(
        headers,
        "access-control-expose-headers",
        "Retry-After, Idempotency-Replayed".to_string(),
    );
    // Never Access-Control-Allow-Credentials on /api/v1.
    append_vary_origin(headers);
}

/// External `/api/v1` CORS: exact origins from PUBLIC_API_CORS_ORIGINS, no
/// credentials. Requests with no Origin are allowed for non-browser clients.
pub async fn external_api_cors(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let origin = origin_header(request.headers());
    let method = request.method().clone();

    if let Some(origin) = &origin {
        if !state
            .config
            .cors_origins
            .iter()
            .any(|allowed| allowed == origin)
        {
            return ApiError::invalid_origin().into_response();
        }
        if method == Method::OPTIONS {
            let mut response = StatusCode::NO_CONTENT.into_response();
            add_external_cors_headers(response.headers_mut(), origin);
            return response;
        }
    }

    let mut response = next.run(request).await;
    if let Some(origin) = &origin {
        add_external_cors_headers(response.headers_mut(), origin);
    }
    response
}
