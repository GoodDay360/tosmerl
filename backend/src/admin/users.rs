use axum::{
    extract::{
        rejection::{JsonRejection, QueryRejection},
        Extension, Path, Query, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::{
    insert_admin_audit, invalid_query, map_user_write_error, optional_query_text, pagination,
    parse_body, parse_query, parse_uuid_token, parse_uuid_user, password_hash_for,
    password_policy_error_api, reject_unknown_query, token_not_found, user_not_found,
    username_conflict, validate_role_api, validate_username_api, validation_error,
    AdminAuditTarget, AdminContext, QueryMap,
};
use crate::{
    client_ip::ClientIp,
    error::{ApiError, ApiResult},
    state::AppState,
    time::format_timestamp,
};

fn format_optional(value: Option<DateTime<Utc>>) -> Option<String> {
    value.map(format_timestamp)
}

#[derive(FromRow, Clone)]
struct AdminUserRow {
    id: Uuid,
    username: String,
    role: String,
    disabled_at: Option<DateTime<Utc>>,
    password_set: bool,
    must_change_password: bool,
    api_access_enabled: bool,
    active_tokens: i64,
    created_at: DateTime<Utc>,
    last_login_at: Option<DateTime<Utc>>,
}

impl AdminUserRow {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id.to_string(),
            "username": self.username,
            "role": self.role,
            "disabled_at": format_optional(self.disabled_at),
            "password_set": self.password_set,
            "must_change_password": self.must_change_password,
            "api_access_enabled": self.api_access_enabled,
            "active_tokens": self.active_tokens,
            "created_at": format_timestamp(self.created_at),
            "last_login_at": format_optional(self.last_login_at)
        })
    }
}

async fn fetch_admin_user(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<AdminUserRow>, sqlx::Error> {
    sqlx::query_as::<_, AdminUserRow>(
        r#"
        SELECT u.id, u.username, u.role, u.disabled_at,
               (u.password_hash IS NOT NULL) AS password_set,
               u.must_change_password, u.api_access_enabled,
               (SELECT count(*)::bigint FROM api_tokens t
                 WHERE t.user_id = u.id
                   AND t.revoked_at IS NULL
                   AND t.expires_at > now()) AS active_tokens,
               u.created_at, u.last_login_at
        FROM users u
        WHERE u.id = $1
        "#,
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await
}

#[derive(FromRow)]
struct StatsRow {
    users_total: i64,
    users_active: i64,
    users_admins: i64,
    favorites_total: i64,
    progress_total: i64,
    active_tokens: i64,
    api_requests_today: i64,
}

pub(super) async fn get_stats(
    _admin: AdminContext,
    State(state): State<AppState>,
) -> ApiResult<Response> {
    let stats = sqlx::query_as::<_, StatsRow>(
        r#"
        SELECT
            (SELECT count(*)::bigint FROM users) AS users_total,
            (SELECT count(*)::bigint FROM users WHERE disabled_at IS NULL) AS users_active,
            (SELECT count(*)::bigint FROM users
              WHERE role = 'admin' AND disabled_at IS NULL) AS users_admins,
            (SELECT count(*)::bigint FROM favorites) AS favorites_total,
            (SELECT count(*)::bigint FROM watch_progress) AS progress_total,
            (SELECT count(*)::bigint FROM api_tokens
              WHERE revoked_at IS NULL AND expires_at > now()) AS active_tokens,
            COALESCE((
                SELECT sum(request_count) FROM api_tokens
                WHERE last_used_at >=
                    (date_trunc('day', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')
            ), 0)::bigint AS api_requests_today
        "#,
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    Ok(Json(json!({
        "users": {
            "total": stats.users_total,
            "active": stats.users_active,
            "admins": stats.users_admins
        },
        "favorites_total": stats.favorites_total,
        "progress_total": stats.progress_total,
        "active_tokens": stats.active_tokens,
        "api_requests_today": stats.api_requests_today
    }))
    .into_response())
}

pub(super) async fn list_users(
    _admin: AdminContext,
    State(state): State<AppState>,
    query: Result<Query<QueryMap>, QueryRejection>,
) -> ApiResult<Response> {
    let params = parse_query(query)?;
    reject_unknown_query(&params, &["query", "role", "status", "page", "limit"])?;

    let search = optional_query_text(&params, "query", 100)?;
    let role = optional_query_text(&params, "role", 16)?;
    if let Some(role) = &role {
        if !matches!(role.as_str(), "user" | "admin") {
            return Err(invalid_query(Some("role")));
        }
    }
    let status = optional_query_text(&params, "status", 16)?;
    if let Some(status) = &status {
        if !matches!(status.as_str(), "active" | "disabled") {
            return Err(invalid_query(Some("status")));
        }
    }
    let page = pagination(&params)?;
    let fetch_limit = page
        .limit
        .checked_add(1)
        .ok_or_else(|| invalid_query(Some("limit")))?;

    let mut rows = sqlx::query_as::<_, AdminUserRow>(
        r#"
        SELECT u.id, u.username, u.role, u.disabled_at,
               (u.password_hash IS NOT NULL) AS password_set,
               u.must_change_password, u.api_access_enabled,
               (SELECT count(*)::bigint FROM api_tokens t
                 WHERE t.user_id = u.id
                   AND t.revoked_at IS NULL
                   AND t.expires_at > now()) AS active_tokens,
               u.created_at, u.last_login_at
        FROM users u
        WHERE ($1::text IS NULL OR position(lower($1) in lower(u.username)) > 0)
          AND ($2::text IS NULL OR u.role = $2)
          AND ($3::text IS NULL
               OR ($3 = 'active' AND u.disabled_at IS NULL)
               OR ($3 = 'disabled' AND u.disabled_at IS NOT NULL))
        ORDER BY u.created_at, u.id
        LIMIT $4 OFFSET $5
        "#,
    )
    .bind(&search)
    .bind(&role)
    .bind(&status)
    .bind(fetch_limit)
    .bind(page.offset)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let has_more = rows.len() as i64 > page.limit;
    if has_more {
        rows.truncate(page.limit as usize);
    }
    let items: Vec<Value> = rows.iter().map(AdminUserRow::to_json).collect();

    Ok(Json(json!({
        "items": items,
        "page": page.page,
        "limit": page.limit,
        "has_more": has_more
    }))
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateUserRequest {
    username: String,
    role: String,
    password: Option<String>,
}

pub(super) async fn create_user(
    admin: AdminContext,
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<CreateUserRequest>, JsonRejection>,
) -> ApiResult<Response> {
    let actor = admin.0;
    let request = parse_body(payload)?;
    validate_username_api(&request.username)?;
    validate_role_api(&request.role)?;

    let password_hash = match &request.password {
        Some(password) => Some(password_hash_for(password, &request.username)?),
        None => None,
    };
    let password_set = password_hash.is_some();
    let must_change_password = password_set;

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;

    let collision: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE lower(username) = lower($1) LIMIT 1")
            .bind(&request.username)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    if collision.is_some() {
        return Err(username_conflict());
    }

    let user_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO users
            (username, role, api_access_enabled, password_hash, must_change_password)
        VALUES ($1, $2, false, $3, $4)
        RETURNING id
        "#,
    )
    .bind(&request.username)
    .bind(&request.role)
    .bind(&password_hash)
    .bind(must_change_password)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_user_write_error)?;

    let target_id = user_id.to_string();
    insert_admin_audit(
        &mut tx,
        &actor,
        "admin.user.create",
        AdminAuditTarget::user(user_id, &request.username, &target_id),
        json!({
            "role": request.role,
            "password_set": password_set,
            "must_change_password": must_change_password,
            "api_access_enabled": false
        }),
        client_ip.0,
    )
    .await?;

    let row = fetch_admin_user(&mut tx, user_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::internal("created admin user row missing"))?;
    tx.commit().await.map_err(ApiError::internal)?;

    Ok((StatusCode::CREATED, Json(row.to_json())).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateUserRequest {
    username: Option<String>,
    role: Option<String>,
    disabled: Option<bool>,
}

#[derive(FromRow)]
struct UserForUpdate {
    username: String,
    role: String,
    disabled_at: Option<DateTime<Utc>>,
}

pub(super) async fn update_user(
    admin: AdminContext,
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    Path(id_raw): Path<String>,
    payload: Result<Json<UpdateUserRequest>, JsonRejection>,
) -> ApiResult<Response> {
    let actor = admin.0;
    let request = parse_body(payload)?;
    if request.username.is_none() && request.role.is_none() && request.disabled.is_none() {
        return Err(validation_error(
            "body",
            "at least one of username, role, or disabled is required",
        ));
    }
    if let Some(username) = &request.username {
        validate_username_api(username)?;
    }
    if let Some(role) = &request.role {
        validate_role_api(role)?;
    }
    let user_id = parse_uuid_user(&id_raw)?;

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let old = sqlx::query_as::<_, UserForUpdate>(
        "SELECT username, role, disabled_at FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?
    .ok_or_else(user_not_found)?;

    let new_username = request
        .username
        .clone()
        .unwrap_or_else(|| old.username.clone());
    let new_role = request.role.clone().unwrap_or_else(|| old.role.clone());

    if request.username.is_some() {
        let conflict: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM users WHERE lower(username) = lower($1) AND id <> $2 LIMIT 1",
        )
        .bind(&new_username)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
        if conflict.is_some() {
            return Err(username_conflict());
        }
    }

    sqlx::query(
        r#"
        UPDATE users
        SET username = $2,
            role = $3,
            disabled_at = CASE
                WHEN $4::boolean IS NULL THEN disabled_at
                WHEN $4::boolean THEN COALESCE(disabled_at, clock_timestamp())
                ELSE NULL
            END
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .bind(&new_username)
    .bind(&new_role)
    .bind(request.disabled)
    .execute(&mut *tx)
    .await
    .map_err(map_user_write_error)?;

    if request.disabled == Some(true) {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    }

    let target_id = user_id.to_string();
    if request.username.is_some() || request.role.is_some() {
        insert_admin_audit(
            &mut tx,
            &actor,
            "admin.user.update",
            AdminAuditTarget::user(user_id, &new_username, &target_id),
            json!({
                "username_before": old.username,
                "username_after": new_username,
                "role_before": old.role,
                "role_after": new_role
            }),
            client_ip.0,
        )
        .await?;
    }
    if let Some(disabled) = request.disabled {
        let action = if disabled {
            "admin.user.disable"
        } else {
            "admin.user.enable"
        };
        insert_admin_audit(
            &mut tx,
            &actor,
            action,
            AdminAuditTarget::user(user_id, &new_username, &target_id),
            json!({
                "disabled": disabled,
                "was_disabled": old.disabled_at.is_some(),
                "sessions_revoked": disabled
            }),
            client_ip.0,
        )
        .await?;
    }

    let row = fetch_admin_user(&mut tx, user_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::internal("updated admin user row missing"))?;
    tx.commit().await.map_err(ApiError::internal)?;

    Ok(Json(row.to_json()).into_response())
}

pub(super) async fn delete_user(
    admin: AdminContext,
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    Path(id_raw): Path<String>,
) -> ApiResult<Response> {
    let actor = admin.0;
    let user_id = parse_uuid_user(&id_raw)?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let existing: Option<(String, String)> =
        sqlx::query_as("SELECT username, role FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    let Some((username, role)) = existing else {
        return Err(user_not_found());
    };

    let target_id = user_id.to_string();
    insert_admin_audit(
        &mut tx,
        &actor,
        "admin.user.delete",
        AdminAuditTarget::user(user_id, &username, &target_id),
        json!({"role": role}),
        client_ip.0,
    )
    .await?;

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(map_user_write_error)?;

    tx.commit().await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResetPasswordRequest {
    new_password: String,
}

pub(super) async fn reset_password(
    admin: AdminContext,
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    Path(id_raw): Path<String>,
    payload: Result<Json<ResetPasswordRequest>, JsonRejection>,
) -> ApiResult<Response> {
    let actor = admin.0;
    let request = parse_body(payload)?;
    let user_id = parse_uuid_user(&id_raw)?;

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let username: Option<String> =
        sqlx::query_scalar("SELECT username FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    let Some(username) = username else {
        return Err(user_not_found());
    };

    if let Some(reason) =
        crate::crypto::password_policy_error(&request.new_password, Some(&username))
    {
        return Err(password_policy_error_api(reason));
    }
    let password_hash =
        crate::crypto::hash_password(&request.new_password).map_err(ApiError::internal)?;

    sqlx::query("UPDATE users SET password_hash = $2, must_change_password = true WHERE id = $1")
        .bind(user_id)
        .bind(&password_hash)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;

    let sessions_revoked = sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?
        .rows_affected();

    let target_id = user_id.to_string();
    insert_admin_audit(
        &mut tx,
        &actor,
        "admin.user.password_reset",
        AdminAuditTarget::user(user_id, &username, &target_id),
        json!({
            "must_change_password": true,
            "sessions_revoked": sessions_revoked
        }),
        client_ip.0,
    )
    .await?;

    tx.commit().await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(FromRow)]
struct ApiControlRow {
    user_id: Uuid,
    username: String,
    api_access_enabled: bool,
    active_tokens: i64,
    total_requests: i64,
    last_used_at: Option<DateTime<Utc>>,
}

pub(super) async fn list_api_controls(
    _admin: AdminContext,
    State(state): State<AppState>,
    query: Result<Query<QueryMap>, QueryRejection>,
) -> ApiResult<Response> {
    let params = parse_query(query)?;
    reject_unknown_query(&params, &["query", "page", "limit"])?;
    let search = optional_query_text(&params, "query", 100)?;
    let page = pagination(&params)?;
    let fetch_limit = page
        .limit
        .checked_add(1)
        .ok_or_else(|| invalid_query(Some("limit")))?;

    let mut rows = sqlx::query_as::<_, ApiControlRow>(
        r#"
        SELECT u.id AS user_id, u.username, u.api_access_enabled,
               (SELECT count(*)::bigint FROM api_tokens t
                 WHERE t.user_id = u.id
                   AND t.revoked_at IS NULL
                   AND t.expires_at > now()) AS active_tokens,
               (SELECT COALESCE(sum(t.request_count), 0)::bigint FROM api_tokens t
                 WHERE t.user_id = u.id) AS total_requests,
               (SELECT max(t.last_used_at) FROM api_tokens t
                 WHERE t.user_id = u.id) AS last_used_at
        FROM users u
        WHERE ($1::text IS NULL OR position(lower($1) in lower(u.username)) > 0)
        ORDER BY u.created_at, u.id
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(&search)
    .bind(fetch_limit)
    .bind(page.offset)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let has_more = rows.len() as i64 > page.limit;
    if has_more {
        rows.truncate(page.limit as usize);
    }
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "user_id": row.user_id.to_string(),
                "username": row.username,
                "api_access_enabled": row.api_access_enabled,
                "active_tokens": row.active_tokens,
                "total_requests": row.total_requests,
                "last_used_at": format_optional(row.last_used_at)
            })
        })
        .collect();

    Ok(Json(json!({
        "items": items,
        "page": page.page,
        "limit": page.limit,
        "has_more": has_more
    }))
    .into_response())
}

#[derive(FromRow)]
struct AdminTokenRow {
    id: Uuid,
    name: String,
    display_prefix: String,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
    request_count: i64,
}

pub(super) async fn list_user_tokens(
    _admin: AdminContext,
    State(state): State<AppState>,
    Path(id_raw): Path<String>,
) -> ApiResult<Response> {
    let user_id = parse_uuid_user(&id_raw)?;
    let user_exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if user_exists.is_none() {
        return Err(user_not_found());
    }

    let tokens = sqlx::query_as::<_, AdminTokenRow>(
        r#"
        SELECT id, name, display_prefix, created_at, expires_at,
               revoked_at, last_used_at, request_count
        FROM api_tokens
        WHERE user_id = $1
        ORDER BY created_at DESC, id DESC
        "#,
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let scope_rows: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT s.token_id, s.scope
        FROM api_token_scopes s
        JOIN api_tokens t ON t.id = s.token_id
        WHERE t.user_id = $1
        ORDER BY s.token_id, s.scope
        "#,
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let now = Utc::now();
    let items: Vec<Value> = tokens
        .iter()
        .map(|token| {
            let scopes: Vec<String> = scope_rows
                .iter()
                .filter(|(token_id, _)| *token_id == token.id)
                .map(|(_, scope)| scope.clone())
                .collect();
            let status = if token.revoked_at.is_some() {
                "revoked"
            } else if token.expires_at <= now {
                "expired"
            } else {
                "active"
            };
            json!({
                "id": token.id.to_string(),
                "name": token.name,
                "prefix": token.display_prefix,
                "scopes": scopes,
                "created_at": format_timestamp(token.created_at),
                "expires_at": format_timestamp(token.expires_at),
                "last_used_at": format_optional(token.last_used_at),
                "request_count": token.request_count,
                "status": status
            })
        })
        .collect();

    Ok(Json(json!({"items": items})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ApiAccessRequest {
    enabled: bool,
}

pub(super) async fn set_api_access(
    admin: AdminContext,
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    Path(id_raw): Path<String>,
    payload: Result<Json<ApiAccessRequest>, JsonRejection>,
) -> ApiResult<Response> {
    let actor = admin.0;
    let request = parse_body(payload)?;
    let user_id = parse_uuid_user(&id_raw)?;

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let username: Option<String> =
        sqlx::query_scalar("SELECT username FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    let Some(username) = username else {
        return Err(user_not_found());
    };

    sqlx::query("UPDATE users SET api_access_enabled = $2 WHERE id = $1")
        .bind(user_id)
        .bind(request.enabled)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;

    let action = if request.enabled {
        "admin.api_access.enable"
    } else {
        "admin.api_access.disable"
    };
    let target_id = user_id.to_string();
    insert_admin_audit(
        &mut tx,
        &actor,
        action,
        AdminAuditTarget::user(user_id, &username, &target_id),
        json!({"enabled": request.enabled}),
        client_ip.0,
    )
    .await?;

    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(json!({
        "user_id": user_id.to_string(),
        "api_access_enabled": request.enabled
    }))
    .into_response())
}

pub(super) async fn revoke_token(
    admin: AdminContext,
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    Path(id_raw): Path<String>,
) -> ApiResult<Response> {
    let actor = admin.0;
    let token_id = parse_uuid_token(&id_raw)?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let token: Option<(Uuid, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        r#"
        SELECT t.user_id, u.username, t.revoked_at
        FROM api_tokens t
        JOIN users u ON u.id = t.user_id
        WHERE t.id = $1
        FOR UPDATE OF t
        "#,
    )
    .bind(token_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    let Some((user_id, username, revoked_at)) = token else {
        return Err(token_not_found());
    };
    let already_revoked = revoked_at.is_some();

    sqlx::query(
        "UPDATE api_tokens SET revoked_at = COALESCE(revoked_at, clock_timestamp()) WHERE id = $1",
    )
    .bind(token_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::internal)?;

    let target_id = token_id.to_string();
    insert_admin_audit(
        &mut tx,
        &actor,
        "admin.token.revoke",
        AdminAuditTarget::token(user_id, &username, &target_id),
        json!({"already_revoked": already_revoked}),
        client_ip.0,
    )
    .await?;

    tx.commit().await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
