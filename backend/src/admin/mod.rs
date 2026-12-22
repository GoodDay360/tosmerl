mod audit_logs;
mod users;

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
};

use axum::{
    extract::{
        rejection::{JsonRejection, QueryRejection},
        FromRequestParts, Query, Request,
    },
    http::{header, request::Parts, HeaderMap, StatusCode},
    middleware::{from_fn, Next},
    response::Response,
    routing::{delete, get, patch, put},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    accounts,
    audit::{self, AuditEntry},
    auth::middleware::{authenticate_request, is_unsafe_method, verify_csrf, AuthContext},
    client_ip::ClientIp,
    crypto::{hash_password, password_policy_error},
    error::{ApiError, ApiResult},
    state::AppState,
};

type QueryMap = HashMap<String, String>;

/// Routes are relative to the admin mount point. Mount with
/// `.nest("/admin", admin::router())` inside the full-mode `/api` router (or
/// `.nest("/api/admin", admin::router())` at the root).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/stats", get(users::get_stats))
        .route("/users", get(users::list_users).post(users::create_user))
        .route(
            "/users/{id}",
            patch(users::update_user).delete(users::delete_user),
        )
        .route("/users/{id}/password", put(users::reset_password))
        .route("/api-controls", get(users::list_api_controls))
        .route("/users/{id}/tokens", get(users::list_user_tokens))
        .route("/users/{id}/api-access", put(users::set_api_access))
        .route("/tokens/{id}", delete(users::revoke_token))
        .route("/audit-logs", get(audit_logs::list_audit_logs))
        .layer(from_fn(ensure_client_ip))
}

async fn ensure_client_ip(mut request: Request, next: Next) -> Response {
    if request.extensions().get::<ClientIp>().is_none() {
        request
            .extensions_mut()
            .insert(ClientIp(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    }
    next.run(request).await
}

fn single_origin(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::ORIGIN).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return Some(String::new());
    }
    Some(first.to_str().unwrap_or("").to_string())
}

/// Admin-session extractor: active DB admin session, forced-password-change
/// block, exact Origin and CSRF on unsafe methods. It works without a
/// state-capturing layer so `router()` can stay state-free for S2 to mount.
pub struct AdminContext(pub AuthContext);

impl FromRequestParts<AppState> for AdminContext {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let context = authenticate_request(state, &parts.headers).await?;

        if !context.is_admin() {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "ROLE_REQUIRED",
                "Admin role required",
            ));
        }
        if context.must_change_password {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "PASSWORD_CHANGE_REQUIRED",
                "Password change is required before using this endpoint",
            ));
        }
        if is_unsafe_method(&parts.method) {
            let Some(expected_origin) = state.config.frontend_url.as_deref() else {
                return Err(ApiError::internal("frontend URL missing in full mode"));
            };
            if single_origin(&parts.headers).as_deref() != Some(expected_origin) {
                return Err(ApiError::invalid_origin());
            }
            verify_csrf(&parts.headers, &context.csrf_token)?;
        }

        Ok(Self(context))
    }
}

fn parse_body<T: DeserializeOwned>(payload: Result<Json<T>, JsonRejection>) -> ApiResult<T> {
    payload
        .map(|Json(value)| value)
        .map_err(ApiError::from_json_rejection)
}

fn parse_query(payload: Result<Query<QueryMap>, QueryRejection>) -> ApiResult<QueryMap> {
    payload
        .map(|Query(map)| map)
        .map_err(|_| invalid_query(None))
}

fn invalid_query(field: Option<&str>) -> ApiError {
    let mut error = ApiError::new(
        StatusCode::BAD_REQUEST,
        "INVALID_QUERY",
        "One or more query parameters are invalid",
    );
    if let Some(field) = field {
        error = error.with_details(json!({"field": field}));
    }
    error
}

fn reject_unknown_query(params: &QueryMap, allowed: &[&str]) -> ApiResult<()> {
    for key in params.keys() {
        if !allowed.iter().any(|allowed_key| *allowed_key == key) {
            return Err(invalid_query(Some(key)));
        }
    }
    Ok(())
}

fn optional_query_text(
    params: &QueryMap,
    key: &str,
    max_chars: usize,
) -> ApiResult<Option<String>> {
    let Some(raw) = params.get(key) else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(invalid_query(Some(key)));
    }
    Ok(Some(trimmed.to_string()))
}

struct Pagination {
    page: i64,
    limit: i64,
    offset: i64,
}

fn pagination(params: &QueryMap) -> ApiResult<Pagination> {
    let page = match params.get("page") {
        None => 1,
        Some(raw) => {
            let parsed = raw
                .trim()
                .parse::<i64>()
                .map_err(|_| invalid_query(Some("page")))?;
            if parsed < 1 {
                return Err(invalid_query(Some("page")));
            }
            parsed
        }
    };
    let limit = match params.get("limit") {
        None => 24,
        Some(raw) => {
            let parsed = raw
                .trim()
                .parse::<i64>()
                .map_err(|_| invalid_query(Some("limit")))?;
            if !(1..=100).contains(&parsed) {
                return Err(invalid_query(Some("limit")));
            }
            parsed
        }
    };
    let offset = (page - 1)
        .checked_mul(limit)
        .ok_or_else(|| invalid_query(Some("page")))?;
    Ok(Pagination {
        page,
        limit,
        offset,
    })
}

fn parse_time_filter(params: &QueryMap, key: &str) -> ApiResult<Option<DateTime<Utc>>> {
    let Some(raw) = params.get(key) else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed = DateTime::parse_from_rfc3339(trimmed)
        .map_err(|_| invalid_query(Some(key)))?
        .with_timezone(&Utc);
    Ok(Some(parsed))
}

fn validation_error(field: &str, reason: impl Into<String>) -> ApiError {
    ApiError::validation("Request validation failed").with_details(json!({
        "field": field,
        "reason": reason.into()
    }))
}

fn password_policy_error_api(reason: &str) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "PASSWORD_POLICY_FAILED",
        "Password does not meet policy",
    )
    .with_details(json!({"reason": reason}))
}

fn validate_username_api(username: &str) -> ApiResult<()> {
    accounts::validate_username(username).map_err(|reason| validation_error("username", reason))
}

fn validate_role_api(role: &str) -> ApiResult<()> {
    if matches!(role, "user" | "admin") {
        Ok(())
    } else {
        Err(validation_error("role", "role must be user or admin"))
    }
}

fn password_hash_for(password: &str, username: &str) -> ApiResult<String> {
    if let Some(reason) = password_policy_error(password, Some(username)) {
        return Err(password_policy_error_api(reason));
    }
    hash_password(password).map_err(ApiError::internal)
}

fn username_conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "USERNAME_CONFLICT",
        "Username already exists",
    )
}

fn user_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "USER_NOT_FOUND", "User not found")
}

fn token_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "TOKEN_NOT_FOUND", "Token not found")
}

fn last_admin_protected() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "LAST_ADMIN_PROTECTED",
        "The last active admin cannot be demoted, disabled, or deleted",
    )
}

fn parse_uuid_user(id_raw: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(id_raw).map_err(|_| user_not_found())
}

fn parse_uuid_token(id_raw: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(id_raw).map_err(|_| token_not_found())
}

fn map_user_write_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(db_error) = &error {
        let message = db_error.message();
        if message.contains("LAST_ACTIVE_ADMIN") {
            return last_admin_protected();
        }
        if db_error.is_unique_violation() {
            return username_conflict();
        }
    }
    ApiError::internal(error)
}

pub(super) struct AdminAuditTarget<'a> {
    target_type: &'a str,
    target_user_id: Uuid,
    target_label: &'a str,
    target_id: &'a str,
}

impl<'a> AdminAuditTarget<'a> {
    pub(super) fn user(user_id: Uuid, label: &'a str, id_text: &'a str) -> Self {
        Self {
            target_type: "user",
            target_user_id: user_id,
            target_label: label,
            target_id: id_text,
        }
    }

    pub(super) fn token(user_id: Uuid, label: &'a str, id_text: &'a str) -> Self {
        Self {
            target_type: "token",
            target_user_id: user_id,
            target_label: label,
            target_id: id_text,
        }
    }
}

pub(super) async fn insert_admin_audit(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    actor: &AuthContext,
    action: &str,
    target: AdminAuditTarget<'_>,
    metadata: Value,
    ip: IpAddr,
) -> ApiResult<()> {
    audit::insert(
        &mut *tx,
        AuditEntry {
            actor_type: "user",
            actor_user_id: Some(actor.user_id),
            actor_label: &actor.username,
            action,
            target_type: Some(target.target_type),
            target_user_id: Some(target.target_user_id),
            target_label: Some(target.target_label),
            target_id: Some(target.target_id),
            metadata,
            ip: Some(ip),
        },
    )
    .await
    .map_err(ApiError::internal)
}
