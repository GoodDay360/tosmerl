use std::path::{Path, PathBuf};

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use percent_encoding::percent_decode_str;

use crate::{
    crypto::random_nonce,
    provider_origins::{build_csp, enabled_provider_origins},
    state::AppState,
};

fn not_found_response() -> Response {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::NOT_FOUND.into_response())
}

fn is_api_or_health_path(path: &str) -> bool {
    path == "/api"
        || path.starts_with("/api/")
        || path == "/api/v1"
        || path.starts_with("/api/v1/")
        || path == "/health"
        || path.starts_with("/health/")
}

fn accepts_html(headers: &axum::http::HeaderMap) -> bool {
    match headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) {
        None => true,
        Some(value) => {
            let lower = value.to_ascii_lowercase();
            lower.contains("text/html") || lower.contains("*/*")
        }
    }
}

fn decode_safe_path(uri: &Uri) -> Option<String> {
    let decoded = percent_decode_str(uri.path()).decode_utf8().ok()?;
    let decoded = decoded.into_owned();
    if decoded.is_empty() || !decoded.starts_with('/') {
        return None;
    }
    if decoded.contains('\0') || decoded.contains('\\') {
        return None;
    }
    for segment in decoded.split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == "." || segment == ".." || segment.starts_with('.') {
            return None;
        }
    }
    Some(decoded)
}

fn inject_nonce(html: &str, nonce: &str) -> String {
    let mut out = html
        .replace("__CSP_NONCE__", nonce)
        .replace("%CSP_NONCE%", nonce)
        .replace("{{CSP_NONCE}}", nonce);
    let lower = out.to_ascii_lowercase();
    let has_meta = lower.contains("name=\"csp-nonce\"") || lower.contains("name='csp-nonce'");
    if !has_meta {
        if let Some(head_pos) = lower.find("<head") {
            if let Some(close_rel) = lower[head_pos..].find('>') {
                let insert_at = head_pos + close_rel + 1;
                let meta = format!("<meta name=\"csp-nonce\" content=\"{nonce}\">");
                out.insert_str(insert_at, &meta);
            }
        } else {
            let meta = format!("<meta name=\"csp-nonce\" content=\"{nonce}\">");
            out = format!("{meta}{out}");
        }
    }
    out
}

async fn serve_index(state: &AppState, dist: &Path, head_only: bool) -> Response {
    let index_path = dist.join("index.html");
    let html = match tokio::fs::read_to_string(&index_path).await {
        Ok(html) => html,
        Err(error) => {
            tracing::error!(error = %error, "could not read index.html");
            return not_found_response();
        }
    };
    let nonce = random_nonce();
    let frame_origins = match enabled_provider_origins(&state.pool).await {
        Ok(origins) => origins,
        Err(error) => {
            tracing::error!(error = %error, "could not load enabled provider origins for CSP");
            Vec::new()
        }
    };
    let csp = build_csp(&nonce, &frame_origins);
    let csp_value = HeaderValue::from_str(&csp)
        .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'"));
    let body = inject_nonce(&html, &nonce);
    let body_len = body.len();
    let response_body = if head_only {
        Body::empty()
    } else {
        Body::from(body)
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("content-security-policy", csp_value)
        .header(header::CONTENT_LENGTH, body_len.to_string())
        .body(response_body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn safe_candidate(dist: &Path, decoded_path: &str) -> Option<PathBuf> {
    let relative = decoded_path.trim_start_matches('/');
    if relative.is_empty() {
        return None;
    }
    if relative
        .split('/')
        .any(|segment| segment == ".." || segment.starts_with('.'))
    {
        return None;
    }
    Some(dist.join(relative))
}

async fn canonical_file_inside(dist: &Path, candidate: &Path) -> Option<(PathBuf, u64)> {
    let canonical = tokio::fs::canonicalize(candidate).await.ok()?;
    if !canonical.starts_with(dist) {
        return None;
    }
    let metadata = tokio::fs::metadata(&canonical).await.ok()?;
    if !metadata.is_file() {
        return None;
    }
    Some((canonical, metadata.len()))
}

/// Fallback handler used only when full production has a static frontend.
pub async fn handler(
    State(state): State<AppState>,
    method: Method,
    uri: Uri,
    headers: axum::http::HeaderMap,
) -> Response {
    let Some(dist) = state.config.frontend_dist.as_deref() else {
        return not_found_response();
    };
    if method != Method::GET && method != Method::HEAD {
        return not_found_response();
    }
    let head_only = method == Method::HEAD;
    let raw_path = uri.path();
    if is_api_or_health_path(raw_path) {
        return not_found_response();
    }
    let Some(decoded_path) = decode_safe_path(&uri) else {
        return not_found_response();
    };
    if decoded_path == "/" || decoded_path == "/index.html" {
        return serve_index(&state, dist, head_only).await;
    }

    let last_segment = decoded_path.rsplit('/').next().unwrap_or("");
    let has_extension = last_segment.contains('.');

    if let Some(candidate) = safe_candidate(dist, &decoded_path) {
        if let Some((canonical, len)) = canonical_file_inside(dist, &candidate).await {
            let content_type = if decoded_path == "/sw.js" {
                "text/javascript; charset=utf-8".to_string()
            } else if decoded_path.ends_with(".webmanifest") {
                "application/manifest+json".to_string()
            } else {
                mime_guess::from_path(&canonical)
                    .first_or_octet_stream()
                    .to_string()
            };
            let cache_control = if decoded_path.starts_with("/assets/") {
                "public, max-age=31536000, immutable"
            } else if decoded_path == "/sw.js"
                || decoded_path.ends_with(".webmanifest")
                || decoded_path == "/theme-boot.js"
                || decoded_path == "/theme-boot.css"
            {
                "no-cache"
            } else {
                "public, max-age=3600"
            };
            let body = if head_only {
                Body::empty()
            } else {
                match tokio::fs::read(&canonical).await {
                    Ok(bytes) => Body::from(bytes),
                    Err(error) => {
                        tracing::error!(error = %error, "could not read static asset");
                        return not_found_response();
                    }
                }
            };
            let mut response = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::CACHE_CONTROL, cache_control)
                .header(header::CONTENT_LENGTH, len.to_string())
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            if decoded_path == "/sw.js" {
                response
                    .headers_mut()
                    .insert("service-worker-allowed", HeaderValue::from_static("/"));
            }
            return response;
        }
    }

    if !has_extension && accepts_html(&headers) {
        serve_index(&state, dist, head_only).await
    } else {
        not_found_response()
    }
}
