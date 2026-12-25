use axum::{
    extract::{rejection::JsonRejection, Extension, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    accounts::{self, AccountsError},
    audit::{self, AuditEntry},
    auth::{
        middleware::{require_ready_session, require_session, verify_csrf, AuthContext},
        session::{
            append_set_cookie, authenticate_preauth, authenticate_session, clear_preauth_cookie,
            clear_session_cookie, cookie_same_site_for, create_preauth, create_session_conn,
            delete_session_conn, delete_sessions_for_user_conn, preauth_cookie,
            renewed_session_cookie, request_preauth_tokens, request_session_tokens,
            secure_cookie_for, session_cookie,
        },
    },
    client_ip::ClientIp,
    crypto::{password_policy_error, verify_password},
    error::{ApiError, ApiResult},
    state::AppState,
    time::format_timestamp,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct CsrfQuery {
    flow: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsPatch {
    locale: Option<String>,
    theme: Option<String>,
    accent: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PasswordChangeRequest {
    current_password: String,
    new_password: String,
}

#[derive(Serialize, Clone)]
struct UserPublic {
    id: Uuid,
    username: String,
    role: String,
    locale: String,
    theme: String,
    accent: String,
    api_access_enabled: bool,
}

fn user_public_from_session(session: &crate::auth::session::SessionAuth) -> UserPublic {
    UserPublic {
        id: session.user_id,
        username: session.username.clone(),
        role: session.role.clone(),
        locale: session.locale.clone(),
        theme: session.theme.clone(),
        accent: session.accent.clone(),
        api_access_enabled: session.api_access_enabled,
    }
}

fn user_public_from_context(context: &AuthContext) -> UserPublic {
    UserPublic {
        id: context.user_id,
        username: context.username.clone(),
        role: context.role.clone(),
        locale: context.locale.clone(),
        theme: context.theme.clone(),
        accent: context.accent.clone(),
        api_access_enabled: context.api_access_enabled,
    }
}

fn user_public_from_row(user: &crate::models::UserRow) -> UserPublic {
    UserPublic {
        id: user.id,
        username: user.username.clone(),
        role: user.role.clone(),
        locale: user.locale.clone(),
        theme: user.theme.clone(),
        accent: user.accent.clone(),
        api_access_enabled: user.api_access_enabled,
    }
}

/// True when the browser Origin host differs from the request Host. Those
/// deployments need header tokens when third-party cookies are blocked.
fn request_is_cross_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Ok(origin_url) = url::Url::parse(origin) else {
        return false;
    };
    let Some(origin_host) = origin_url.host_str() else {
        return false;
    };
    let host = headers
        .get(header::HOST)
        .or_else(|| headers.get("x-forwarded-host"))
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(',').next().unwrap_or("").trim())
        .filter(|value| !value.is_empty());
    let Some(host) = host else {
        return false;
    };
    let Ok(host_url) = url::Url::parse(&format!("http://{host}")) else {
        return false;
    };
    host_url
        .host_str()
        .map(|host| !host.eq_ignore_ascii_case(origin_host))
        .unwrap_or(false)
}

fn json_response(body: serde_json::Value) -> Response {
    Json(body).into_response()
}

fn json_with_cookies(status: StatusCode, body: serde_json::Value, cookies: &[String]) -> Response {
    let mut response = (status, Json(body)).into_response();
    for cookie in cookies {
        append_set_cookie(response.headers_mut(), cookie.clone());
    }
    response
}

fn parse_body<T>(payload: Result<Json<T>, JsonRejection>) -> ApiResult<T> {
    payload
        .map(|Json(value)| value)
        .map_err(ApiError::from_json_rejection)
}

fn accounts_error_to_api(error: AccountsError) -> ApiError {
    match error {
        AccountsError::PasswordPolicy(reason) => ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "PASSWORD_POLICY_FAILED",
            "Password does not meet policy",
        )
        .with_details(json!({"reason": reason})),
        AccountsError::Database(db_error) => ApiError::internal(db_error),
        AccountsError::Hash(reason) => ApiError::internal(reason),
        other => ApiError::internal(other),
    }
}

/// GET /api/auth/csrf (public; creates a pre-auth session when anonymous).
/// `?flow=login` always issues/returns the pre-auth CSRF token even when a
/// session cookie is present, so the login page can replace an existing session.
async fn csrf(
    State(state): State<AppState>,
    Query(query): Query<CsrfQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let login_flow = query.flow.as_deref() == Some("login");
    if !login_flow {
        for token in request_session_tokens(&headers) {
            if let Some(session) = authenticate_session(&state.pool, &token)
                .await
                .map_err(ApiError::internal)?
            {
                return Ok(json_response(json!({
                    "csrf_token": session.csrf_token,
                    "expires_at": format_timestamp(session.expires_at)
                })));
            }
        }
    }

    for token in request_preauth_tokens(&headers) {
        if let Some(preauth) = authenticate_preauth(&state.pool, &token)
            .await
            .map_err(ApiError::internal)?
        {
            return Ok(json_response(json!({
                "csrf_token": preauth.csrf_token,
                "expires_at": format_timestamp(preauth.expires_at),
                "preauth_token": token
            })));
        }
    }

    let (raw_token, preauth) = create_preauth(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let cookie = preauth_cookie(
        &raw_token,
        secure_cookie_for(&state.config),
        cookie_same_site_for(&state.config),
    );
    let mut response = json_response(json!({
        "csrf_token": preauth.csrf_token,
        "expires_at": format_timestamp(preauth.expires_at),
        "preauth_token": raw_token
    }));
    append_set_cookie(response.headers_mut(), cookie);
    Ok(response)
}

/// POST /api/auth/login (public; Origin + pre-auth cookie + CSRF header)
async fn login(
    State(state): State<AppState>,
    Extension(client_ip): Extension<ClientIp>,
    headers: HeaderMap,
    payload: Result<Json<LoginRequest>, JsonRejection>,
) -> ApiResult<Response> {
    let request = parse_body(payload)?;

    let mut authenticated_preauth = None;
    for token in request_preauth_tokens(&headers) {
        if let Some(preauth) = authenticate_preauth(&state.pool, &token)
            .await
            .map_err(ApiError::internal)?
        {
            authenticated_preauth = Some(preauth);
            break;
        }
    }
    let Some(preauth) = authenticated_preauth else {
        return Err(ApiError::csrf_invalid());
    };
    verify_csrf(&headers, &preauth.csrf_token)?;

    let limiter = state
        .login_limiter
        .as_ref()
        .ok_or_else(|| ApiError::internal("login limiter is not initialized"))?;
    let lookup_username = request.username.trim();
    let normalized_username = lookup_username.to_lowercase();

    if let Err(retry_after) = limiter.check(client_ip.0, &normalized_username) {
        return Err(ApiError::rate_limited(retry_after));
    }

    let user = crate::db::find_user_by_username(&state.pool, lookup_username)
        .await
        .map_err(ApiError::internal)?;

    let verified_user = match user {
        Some(user) => {
            let password_ok = match user.password_hash.as_deref() {
                Some(hash) => verify_password(&request.password, hash),
                None => {
                    let _ = verify_password(&request.password, &state.dummy_password_hash);
                    false
                }
            };
            if !password_ok {
                None
            } else if user.disabled_at.is_some() {
                limiter.clear_after_success(client_ip.0, &normalized_username);
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    "ACCOUNT_DISABLED",
                    "Account is disabled",
                ));
            } else {
                Some(user)
            }
        }
        None => {
            let _ = verify_password(&request.password, &state.dummy_password_hash);
            None
        }
    };

    let Some(user) = verified_user else {
        limiter.record_failure(client_ip.0, &normalized_username);
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "AUTH_INVALID_LOGIN",
            "Invalid username or password",
        ));
    };

    limiter.clear_after_success(client_ip.0, &normalized_username);

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    delete_session_conn(&mut tx, preauth.id)
        .await
        .map_err(ApiError::internal)?;
    for existing_token in request_session_tokens(&headers) {
        if let Some(existing) = authenticate_session(&state.pool, &existing_token)
            .await
            .map_err(ApiError::internal)?
        {
            delete_session_conn(&mut tx, existing.session_id)
                .await
                .map_err(ApiError::internal)?;
        }
    }
    let (raw_session_token, new_session) = create_session_conn(&mut tx, user.id)
        .await
        .map_err(ApiError::internal)?;
    sqlx::query("UPDATE users SET last_login_at = clock_timestamp() WHERE id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;

    let secure = secure_cookie_for(&state.config);
    let same_site = cookie_same_site_for(&state.config);
    let cookies = [
        clear_preauth_cookie(secure, same_site),
        session_cookie(&raw_session_token, secure, same_site),
    ];
    let mut payload_json = json!({
        "user": user_public_from_row(&user),
        "csrf_token": new_session.csrf_token,
        "must_change_password": user.must_change_password
    });
    if request_is_cross_origin(&headers) {
        payload_json["session_token"] = json!(raw_session_token);
    }
    Ok(json_with_cookies(StatusCode::OK, payload_json, &cookies))
}

/// GET /api/auth/session (public; reads a session cookie or header token if present)
async fn session_status(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    for token in request_session_tokens(&headers) {
        if let Some(session) = authenticate_session(&state.pool, &token)
            .await
            .map_err(ApiError::internal)?
        {
            let mut response = json_response(json!({
                "authenticated": true,
                "user": user_public_from_session(&session),
                "csrf_token": session.csrf_token,
                "must_change_password": session.must_change_password
            }));
            if let Some(cookie) = renewed_session_cookie(
                &state.pool,
                session.session_id,
                &token,
                secure_cookie_for(&state.config),
                cookie_same_site_for(&state.config),
            )
            .await
            {
                append_set_cookie(response.headers_mut(), cookie);
            }
            return Ok(response);
        }
    }
    Ok(json_response(json!({"authenticated": false})))
}

/// POST /api/auth/logout (session + CSRF)
async fn logout(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
) -> ApiResult<Response> {
    let mut conn = state.pool.acquire().await.map_err(ApiError::internal)?;
    delete_session_conn(&mut conn, context.session_id)
        .await
        .map_err(ApiError::internal)?;
    drop(conn);

    let mut response = StatusCode::NO_CONTENT.into_response();
    let secure = secure_cookie_for(&state.config);
    let same_site = cookie_same_site_for(&state.config);
    append_set_cookie(
        response.headers_mut(),
        clear_session_cookie(secure, same_site),
    );
    Ok(response)
}

/// GET /api/auth/me (session; allowed during forced password change)
async fn me(Extension(context): Extension<AuthContext>) -> ApiResult<Response> {
    Ok(json_response(json!({
        "user": user_public_from_context(&context),
        "permissions": {"can_admin": context.role == "admin"},
        "api_access_enabled": context.api_access_enabled,
        "must_change_password": context.must_change_password
    })))
}

fn settings_json(
    locale: &str,
    theme: &str,
    accent: &str,
    role: &str,
    api_access_enabled: bool,
    must_change_password: bool,
) -> serde_json::Value {
    json!({
        "locale": locale,
        "theme": theme,
        "accent": accent,
        "role": role,
        "api_access_enabled": api_access_enabled,
        "must_change_password": must_change_password
    })
}

/// GET /api/user/settings (session; blocked during forced password change)
async fn get_settings(Extension(context): Extension<AuthContext>) -> ApiResult<Response> {
    Ok(json_response(settings_json(
        &context.locale,
        &context.theme,
        &context.accent,
        &context.role,
        context.api_access_enabled,
        context.must_change_password,
    )))
}

/// PATCH /api/user/settings (session + CSRF; blocked during forced change)
async fn patch_settings(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    payload: Result<Json<SettingsPatch>, JsonRejection>,
) -> ApiResult<Response> {
    let patch = parse_body(payload)?;
    if patch.locale.is_none() && patch.theme.is_none() && patch.accent.is_none() {
        return Err(ApiError::validation(
            "At least one of locale, theme or accent is required",
        ));
    }
    if let Some(locale) = &patch.locale {
        if !matches!(locale.as_str(), "en" | "km") {
            return Err(ApiError::validation("locale must be en or km")
                .with_details(json!({"field": "locale"})));
        }
    }
    if let Some(theme) = &patch.theme {
        if !matches!(
            theme.as_str(),
            "latte" | "frappe" | "macchiato" | "mocha" | "system"
        ) {
            return Err(
                ApiError::validation("theme must be latte, frappe, macchiato, mocha, or system")
                    .with_details(json!({"field": "theme"})),
            );
        }
    }
    if let Some(accent) = &patch.accent {
        if !matches!(
            accent.as_str(),
            "rosewater"
                | "flamingo"
                | "pink"
                | "mauve"
                | "red"
                | "peach"
                | "yellow"
                | "green"
                | "teal"
                | "sky"
                | "blue"
                | "lavender"
        ) {
            return Err(ApiError::validation("accent is not a supported color")
                .with_details(json!({"field": "accent"})));
        }
    }

    let row: (String, String, String) = sqlx::query_as(
        r#"
        UPDATE users
        SET locale = COALESCE($2, locale),
            theme = COALESCE($3, theme),
            accent = COALESCE($4, accent)
        WHERE id = $1
        RETURNING locale, theme, accent
        "#,
    )
    .bind(context.user_id)
    .bind(&patch.locale)
    .bind(&patch.theme)
    .bind(&patch.accent)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    Ok(json_response(settings_json(
        &row.0,
        &row.1,
        &row.2,
        &context.role,
        context.api_access_enabled,
        context.must_change_password,
    )))
}

/// PUT /api/user/password (session + CSRF; allowed during forced change)
async fn change_password(
    State(state): State<AppState>,
    Extension(context): Extension<AuthContext>,
    Extension(client_ip): Extension<ClientIp>,
    headers: HeaderMap,
    payload: Result<Json<PasswordChangeRequest>, JsonRejection>,
) -> ApiResult<Response> {
    let request = parse_body(payload)?;

    let existing_hash: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
            .bind(context.user_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    let Some(existing_hash) = existing_hash else {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "CURRENT_PASSWORD_INCORRECT",
            "Current password is incorrect",
        ));
    };
    if !verify_password(&request.current_password, &existing_hash) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "CURRENT_PASSWORD_INCORRECT",
            "Current password is incorrect",
        ));
    }
    if let Some(reason) = password_policy_error(&request.new_password, Some(&context.username)) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "PASSWORD_POLICY_FAILED",
            "Password does not meet policy",
        )
        .with_details(json!({"reason": reason})));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    accounts::update_user_password(
        &mut tx,
        context.user_id,
        &request.new_password,
        &context.username,
    )
    .await
    .map_err(accounts_error_to_api)?;
    delete_sessions_for_user_conn(&mut tx, context.user_id)
        .await
        .map_err(ApiError::internal)?;
    let (raw_session_token, new_session) = create_session_conn(&mut tx, context.user_id)
        .await
        .map_err(ApiError::internal)?;

    let target_id = context.user_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "user",
            actor_user_id: Some(context.user_id),
            actor_label: &context.username,
            action: "user.password_change",
            target_type: Some("user"),
            target_user_id: Some(context.user_id),
            target_label: Some(&context.username),
            target_id: Some(&target_id),
            metadata: json!({"sessions_revoked": true}),
            ip: Some(client_ip.0),
        },
    )
    .await
    .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;

    let cookie = session_cookie(
        &raw_session_token,
        secure_cookie_for(&state.config),
        cookie_same_site_for(&state.config),
    );
    let mut payload_json = json!({"csrf_token": new_session.csrf_token});
    if request_is_cross_origin(&headers) {
        payload_json["session_token"] = json!(raw_session_token);
    }
    Ok(json_with_cookies(StatusCode::OK, payload_json, &[cookie]))
}

const LOGIN_BACKDROP_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(600);
const LOGIN_BACKDROP_CACHE_CONTROL: &str = "public, max-age=600";

fn login_backdrop_response(items: Vec<(String, String)>) -> Response {
    let body: Vec<serde_json::Value> = items
        .into_iter()
        .map(|(title, poster_url)| json!({"title": title, "poster_url": poster_url}))
        .collect();
    let mut response = json_response(json!({"items": body}));
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(LOGIN_BACKDROP_CACHE_CONTROL),
    );
    response
}

/// Public poster list used for the login page backdrop collage.
/// Cached in memory and via HTTP Cache-Control so reloads do not rebuild it.
async fn login_backdrop(State(state): State<AppState>) -> ApiResult<Response> {
    if let Ok(guard) = state.login_backdrop_cache.lock() {
        if let Some((fetched_at, items)) = guard.as_ref() {
            if fetched_at.elapsed() < LOGIN_BACKDROP_CACHE_TTL {
                return Ok(login_backdrop_response(items.clone()));
            }
        }
    }
    let mut items: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT COALESCE(title, ''), poster_url
        FROM titles
        WHERE poster_url IS NOT NULL AND poster_url <> ''
        ORDER BY md5(id::text)
        LIMIT 40
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    if items.len() < 24 {
        if let Some(simkl) = state.simkl.as_ref() {
            for media in ["movie", "tv", "anime"] {
                if items.len() >= 40 {
                    break;
                }
                if let Ok(response) = simkl.trending(media, Some("week")).await {
                    for card in response.items {
                        if items.len() >= 40 {
                            break;
                        }
                        if let Some(url) = card
                            .poster_url
                            .map(|value| value.trim().to_string())
                            .filter(|value| !value.is_empty())
                        {
                            if !items.iter().any(|(_, existing)| existing == &url) {
                                items.push((card.title, url));
                            }
                        }
                    }
                }
            }
        }
    }
    if let Ok(mut guard) = state.login_backdrop_cache.lock() {
        *guard = Some((std::time::Instant::now(), items.clone()));
    }
    Ok(login_backdrop_response(items))
}

pub fn router(state: &AppState) -> Router<AppState> {
    let public = Router::new()
        .route("/auth/csrf", get(csrf))
        .route("/auth/login", post(login))
        .route("/auth/session", get(session_status))
        .route("/auth/backdrop", get(login_backdrop));

    let session_routes = Router::new()
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/user/password", put(change_password))
        .route_layer(from_fn_with_state(state.clone(), require_session));

    let ready_routes = Router::new()
        .route("/user/settings", get(get_settings).patch(patch_settings))
        .route_layer(from_fn_with_state(state.clone(), require_ready_session));

    public.merge(session_routes).merge(ready_routes)
}
