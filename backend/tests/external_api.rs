use std::time::Duration;

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    middleware::{from_fn, from_fn_with_state},
    response::Response,
    Router,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

use tosmerl_server::{
    accounts, auth,
    config::{self, AppEnv, Config, DbConfig, LoginLimits, ServerMode},
    crypto::{hash_token, sha256_bytes},
    db,
    error::ApiError,
    extapi::idempotency,
    middleware::{external_api_cors, insert_client_ip, request_id_middleware, website_origin_cors},
    routes, services,
    state::AppState,
    time::format_timestamp,
};

const FRONTEND_ORIGIN: &str = "http://localhost:5173";
const ALL_SCOPES: &str =
    "profile:read,favorites:read,favorites:write,categories:read,categories:write,progress:read,progress:write";

struct TestDb {
    schema: String,
    admin_pool: PgPool,
    pool: PgPool,
    db_config: DbConfig,
}

impl TestDb {
    async fn new() -> Self {
        let _ = dotenvy::from_filename(".env");
        let management = config::load_management_config(ServerMode::Full)
            .expect("load database config from backend/.env");
        let db_config = management.database.clone();
        let admin_pool = db::connect(&db_config)
            .await
            .expect("connect to PostgreSQL");
        let schema = format!("tosmerl_extapi_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create isolated test schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .connect_with(options)
            .await
            .expect("connect to test schema");
        db::migrate(&pool).await.expect("migrate test schema");
        Self {
            schema,
            admin_pool,
            pool,
            db_config,
        }
    }

    async fn cleanup(self) {
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA IF EXISTS {} CASCADE",
            self.schema
        )))
        .execute(&self.admin_pool)
        .await;
        let _ = self.pool.close().await;
        let _ = self.admin_pool.close().await;
    }
}

fn test_config(db_config: DbConfig, mode: ServerMode) -> Config {
    Config {
        app_env: AppEnv::Development,
        mode,
        server_host: "127.0.0.1".to_string(),
        server_port: 8080,
        public_api_enabled: true,
        database: db_config,
        frontend_url: if mode.is_full() {
            Some(FRONTEND_ORIGIN.to_string())
        } else {
            None
        },
        frontend_dist: None,
        provider_data_url: None,
        simkl: None,
        admin_user: None,
        admin_password: None,
        cors_origins: Vec::new(),
        api_read_limit_per_minute: 10_000,
        api_write_limit_per_minute: 10_000,
        api_failed_auth_limit_per_minute: 10_000,
        trusted_proxies: Vec::new(),
        login_limits: if mode.is_full() {
            Some(LoginLimits {
                max_failed_attempts: 100,
                window_seconds: 900,
            })
        } else {
            None
        },
        cookie_secure: false,
        cookie_same_site: config::CookieSameSite::Lax,
        hsts: false,
    }
}

async fn api_not_found() -> ApiError {
    ApiError::not_found()
}

async fn api_method_not_allowed() -> ApiError {
    ApiError::method_not_allowed()
}

/// Mirrors the external-API mounting S2's router.rs performs: merge the
/// `/api/v1` router into the nested router, then add CORS and body limit.
fn build_external_app(state: AppState) -> Router {
    let external_api = Router::new()
        .merge(routes::api_v1::router(&state))
        .fallback(api_not_found)
        .method_not_allowed_fallback(api_method_not_allowed)
        .layer(from_fn_with_state(state.clone(), external_api_cors))
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024));
    Router::new()
        .nest("/api/v1", external_api)
        .layer(from_fn_with_state(state.clone(), insert_client_ip))
        .layer(from_fn(request_id_middleware))
        .with_state(state)
}

/// Mirrors mode-conditional mounting: full mounts website + public external
/// API; sync-only mounts only the external API.
fn build_mode_router(state: AppState) -> Router {
    let mut app = Router::new();
    if state.config.mode.is_full() {
        let website_api = Router::new()
            .merge(auth::routes::router(&state))
            .merge(routes::user_tokens::router(&state))
            .fallback(api_not_found)
            .method_not_allowed_fallback(api_method_not_allowed)
            .layer(from_fn_with_state(state.clone(), website_origin_cors))
            .layer(axum::extract::DefaultBodyLimit::max(64 * 1024));
        app = app.nest("/api", website_api);
        if state.config.public_api_enabled {
            let external_api = Router::new()
                .merge(routes::api_v1::router(&state))
                .fallback(api_not_found)
                .method_not_allowed_fallback(api_method_not_allowed)
                .layer(from_fn_with_state(state.clone(), external_api_cors))
                .layer(axum::extract::DefaultBodyLimit::max(64 * 1024));
            app = app.nest("/api/v1", external_api);
        }
    } else {
        let external_api = Router::new()
            .merge(routes::api_v1::router(&state))
            .fallback(api_not_found)
            .method_not_allowed_fallback(api_method_not_allowed)
            .layer(from_fn_with_state(state.clone(), external_api_cors))
            .layer(axum::extract::DefaultBodyLimit::max(64 * 1024));
        app = app.nest("/api/v1", external_api);
    }
    app.layer(from_fn_with_state(state.clone(), insert_client_ip))
        .layer(from_fn(request_id_middleware))
        .with_state(state)
}

fn build_website_app(state: AppState) -> Router {
    let website_api = Router::new()
        .merge(auth::routes::router(&state))
        .merge(routes::user_tokens::router(&state))
        .fallback(api_not_found)
        .method_not_allowed_fallback(api_method_not_allowed)
        .layer(from_fn_with_state(state.clone(), website_origin_cors))
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024));
    Router::new()
        .nest("/api", website_api)
        .layer(from_fn_with_state(state.clone(), insert_client_ip))
        .layer(from_fn(request_id_middleware))
        .with_state(state)
}

async fn test_app(db: &TestDb, config: Config) -> Router {
    let state = AppState::new(config, db.pool.clone()).expect("build state");
    build_mode_router(state)
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}

async fn read_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("read body");
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!(
            "expected JSON body: {error}: {}",
            String::from_utf8_lossy(&bytes)
        )
    })
}

fn api_builder(method: Method, uri: &str, token: Option<&str>) -> axum::http::request::Builder {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    builder
}

async fn json_call_headers(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> Response {
    let mut builder = api_builder(method, uri, token);
    let bytes = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            serde_json::to_vec(&value).unwrap()
        }
        None => Vec::new(),
    };
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(Body::from(bytes)).unwrap();
    send(app, request).await
}

async fn json_call(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> Response {
    json_call_headers(app, method, uri, token, body, &[]).await
}

async fn expect_error(response: Response, status: StatusCode, code: &str) -> Value {
    let actual = response.status();
    let body = read_json(response).await;
    assert_eq!(actual, status, "unexpected status; body: {body}");
    assert_eq!(body["error"]["code"], code, "unexpected code; body: {body}");
    assert!(
        body["error"]["message"].is_string(),
        "error message must be a string; body: {body}"
    );
    assert!(
        body["error"].as_object().unwrap().contains_key("details"),
        "error envelope must include details; body: {body}"
    );
    body
}

fn assert_ts(value: &Value) {
    let text = value
        .as_str()
        .unwrap_or_else(|| panic!("expected ts string, got {value}"));
    assert!(text.ends_with('Z'), "timestamp must be UTC Z: {text}");
    let parsed = DateTime::parse_from_rfc3339(text)
        .unwrap_or_else(|error| panic!("bad timestamp {text}: {error}"));
    assert_eq!(parsed.offset().local_minus_utc(), 0);
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let object = value.as_object().expect("expected JSON object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut expected: Vec<&str> = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(keys, expected, "object keys mismatch: {value}");
}

fn rfc(ts: DateTime<Utc>) -> String {
    format_timestamp(ts)
}

fn now_micros() -> DateTime<Utc> {
    services::truncate_micros(Utc::now(), "now").unwrap()
}

struct TestUser {
    id: Uuid,
    username: String,
}

struct TestToken {
    raw: String,
    id: Uuid,
}

fn unique_username(prefix: &str) -> String {
    let short = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &short[..10])
}

async fn make_user(db: &TestDb, prefix: &str) -> TestUser {
    let username = unique_username(prefix);
    let created = accounts::create_user(&db.pool, "test", &username, None)
        .await
        .expect("create user");
    TestUser {
        id: created.id,
        username,
    }
}

async fn make_user_with_password(db: &TestDb, prefix: &str, password: &str) -> TestUser {
    let username = unique_username(prefix);
    let created = accounts::create_user(&db.pool, "test", &username, Some(password))
        .await
        .expect("create user with password");
    TestUser {
        id: created.id,
        username,
    }
}

async fn enable_access(db: &TestDb, user: &TestUser) {
    accounts::set_api_access(&db.pool, "test", &user.username, true)
        .await
        .expect("enable api access");
}

async fn make_token(db: &TestDb, user: &TestUser, scopes: Option<&str>) -> TestToken {
    let created = accounts::create_token(
        &db.pool,
        "test",
        &user.username,
        "test-token",
        scopes,
        30,
        true,
    )
    .await
    .expect("create token");
    TestToken {
        raw: created.token,
        id: created.meta.id,
    }
}

async fn api_user(db: &TestDb, prefix: &str, scopes: Option<&str>) -> (TestUser, TestToken) {
    let user = make_user(db, prefix).await;
    enable_access(db, &user).await;
    let token = make_token(db, &user, scopes).await;
    (user, token)
}

fn make_state(db: &TestDb, config: Config) -> AppState {
    AppState::new(config, db.pool.clone()).expect("build state")
}

async fn make_preauth(app: &Router) -> (String, String) {
    let response = send(
        app,
        Request::builder()
            .method(Method::GET)
            .uri("/api/auth/csrf")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut cookie = None;
    for value in response.headers().get_all(header::SET_COOKIE).iter() {
        let text = value.to_str().unwrap();
        if let Some(rest) = text.strip_prefix("tosmerl_preauth=") {
            cookie = rest.split(';').next().map(str::to_string);
        }
    }
    let cookie = cookie.expect("preauth cookie");
    let body = read_json(response).await;
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    (cookie, csrf)
}

async fn website_login(app: &Router, username: &str, password: &str) -> (String, String) {
    let (preauth, csrf) = make_preauth(app).await;
    let cookie = format!("tosmerl_preauth={preauth}");
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, FRONTEND_ORIGIN)
        .header("x-csrf-token", &csrf)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({"username": username, "password": password})).unwrap(),
        ))
        .unwrap();
    let response = send(app, request).await;
    assert_eq!(response.status(), StatusCode::OK, "website login");
    let mut session = None;
    for value in response.headers().get_all(header::SET_COOKIE).iter() {
        let text = value.to_str().unwrap();
        if let Some(rest) = text.strip_prefix("tosmerl_session=") {
            session = rest.split(';').next().map(str::to_string);
        }
    }
    let body = read_json(response).await;
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    (
        format!("tosmerl_session={}", session.expect("session cookie")),
        csrf,
    )
}

#[tokio::test]
async fn external_auth_access_scopes_revocation_expiry_and_errors() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;

    // Access is off by default for everyone, including admins.
    let plain_user = make_user(&db, "noacc").await;
    let denied =
        accounts::create_token(&db.pool, "test", &plain_user.username, "t", None, 30, true).await;
    assert!(matches!(
        denied,
        Err(accounts::AccountsError::ApiAccessDisabled(_))
    ));
    let admin = make_user(&db, "admin").await;
    sqlx::query("UPDATE users SET role = 'admin' WHERE id = $1")
        .bind(admin.id)
        .execute(&db.pool)
        .await
        .unwrap();
    let admin_access: bool =
        sqlx::query_scalar("SELECT api_access_enabled FROM users WHERE id = $1")
            .bind(admin.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(!admin_access, "admins have API access off by default");

    let (user, token) = api_user(&db, "auth", Some(ALL_SCOPES)).await;

    // Missing / malformed / misplaced bearer credentials.
    let missing = send(
        &app,
        api_builder(Method::GET, "/api/v1/server", None)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(missing, StatusCode::UNAUTHORIZED, "TOKEN_MISSING").await;

    let cookie_only = send(
        &app,
        api_builder(Method::GET, "/api/v1/server", None)
            .header(header::COOKIE, "tosmerl_session=abc")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(cookie_only, StatusCode::UNAUTHORIZED, "TOKEN_MISSING").await;

    let token_in_query = format!("/api/v1/server?token={}", token.raw);
    let query_attempt = send(
        &app,
        api_builder(Method::GET, &token_in_query, None)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(query_attempt, StatusCode::UNAUTHORIZED, "TOKEN_MISSING").await;

    for header_value in [
        "Bearer".to_string(),
        "Basic abc".to_string(),
        format!("Bearer  {}", token.raw),
        "Bearer not-a-token".to_string(),
        format!("Bearer tml_{}", "A".repeat(43)),
        format!("Bearer {}extra", token.raw),
    ] {
        let bad = send(
            &app,
            api_builder(Method::GET, "/api/v1/server", None)
                .header(header::AUTHORIZATION, header_value.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        expect_error(bad, StatusCode::UNAUTHORIZED, "TOKEN_INVALID").await;
    }

    let duplicate_auth = send(
        &app,
        api_builder(Method::GET, "/api/v1/server", None)
            .header(header::AUTHORIZATION, format!("Bearer {}", token.raw))
            .header(header::AUTHORIZATION, format!("Bearer {}", token.raw))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(duplicate_auth, StatusCode::UNAUTHORIZED, "TOKEN_INVALID").await;

    // Valid token: /server contract.
    let server = json_call(&app, Method::GET, "/api/v1/server", Some(&token.raw), None).await;
    assert_eq!(server.status(), StatusCode::OK);
    assert_eq!(
        server.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    assert!(server.headers().get("x-request-id").is_some());
    let body = read_json(server).await;
    assert_eq!(body["name"], "TosMerl");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(body["mode"], "full");
    assert_eq!(
        body["features"],
        json!({
            "website": true,
            "simkl": true,
            "providers": true,
            "admin_dashboard": true,
            "external_api": true
        })
    );
    assert_eq!(
        body["scopes"],
        json!([
            "profile:read",
            "favorites:read",
            "favorites:write",
            "categories:read",
            "categories:write",
            "progress:read",
            "progress:write"
        ])
    );
    assert_eq!(
        body["limits"],
        json!({"limit_default": 50, "limit_max": 100, "batch_max": 100})
    );

    // /me contract and full token metadata.
    let me =
        read_json(json_call(&app, Method::GET, "/api/v1/me", Some(&token.raw), None).await).await;
    assert_eq!(me["user"]["id"], user.id.to_string());
    assert_eq!(me["user"]["username"], user.username);
    assert_eq!(me["user"]["locale"], "en");
    assert_eq!(me["token"]["id"], token.id.to_string());
    assert_eq!(me["token"]["name"], "test-token");
    assert_eq!(me["token"]["scopes"].as_array().unwrap().len(), 7);
    assert_ts(&me["token"]["expires_at"]);

    // Revoked, expired, disabled user, and access toggles.
    let revoked_token = make_token(&db, &user, Some(ALL_SCOPES)).await;
    accounts::revoke_token(&db.pool, "test", &revoked_token.id.to_string())
        .await
        .unwrap();
    let revoked = json_call(
        &app,
        Method::GET,
        "/api/v1/me",
        Some(&revoked_token.raw),
        None,
    )
    .await;
    expect_error(revoked, StatusCode::UNAUTHORIZED, "TOKEN_REVOKED").await;

    let expired_token = make_token(&db, &user, Some(ALL_SCOPES)).await;
    sqlx::query(
        "UPDATE api_tokens SET created_at = now() - interval '2 days', expires_at = now() - interval '1 hour' WHERE id = $1",
    )
    .bind(expired_token.id)
    .execute(&db.pool)
    .await
    .unwrap();
    let expired = json_call(
        &app,
        Method::GET,
        "/api/v1/me",
        Some(&expired_token.raw),
        None,
    )
    .await;
    expect_error(expired, StatusCode::UNAUTHORIZED, "TOKEN_EXPIRED").await;

    let (disabled_user, disabled_token) = api_user(&db, "dis", Some(ALL_SCOPES)).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(disabled_user.id)
        .execute(&db.pool)
        .await
        .unwrap();
    let disabled = json_call(
        &app,
        Method::GET,
        "/api/v1/me",
        Some(&disabled_token.raw),
        None,
    )
    .await;
    expect_error(disabled, StatusCode::FORBIDDEN, "USER_DISABLED").await;

    accounts::set_api_access(&db.pool, "test", &user.username, false)
        .await
        .unwrap();
    let access_off = json_call(&app, Method::GET, "/api/v1/me", Some(&token.raw), None).await;
    expect_error(access_off, StatusCode::FORBIDDEN, "API_ACCESS_DISABLED").await;
    accounts::set_api_access(&db.pool, "test", &user.username, true)
        .await
        .unwrap();
    let access_back = json_call(&app, Method::GET, "/api/v1/me", Some(&token.raw), None).await;
    assert_eq!(access_back.status(), StatusCode::OK);

    // Scope enforcement: independent scopes, write does not imply read.
    let (_su, read_progress) = api_user(&db, "scope1", Some("progress:read")).await;
    let mut body = expect_error(
        json_call(
            &app,
            Method::GET,
            "/api/v1/me",
            Some(&read_progress.raw),
            None,
        )
        .await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;
    assert_eq!(body["error"]["details"]["required_scope"], "profile:read");
    body = expect_error(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&read_progress.raw),
            None,
        )
        .await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;
    assert_eq!(body["error"]["details"]["required_scope"], "favorites:read");
    body = expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:1",
            Some(&read_progress.raw),
            Some(json!({"type": "movie"})),
        )
        .await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;
    assert_eq!(
        body["error"]["details"]["required_scope"],
        "favorites:write"
    );

    let activities = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/activities",
            Some(&read_progress.raw),
            None,
        )
        .await,
    )
    .await;
    assert_ts(&activities["server_time"]);
    assert!(activities.get("favorites").is_none());
    assert!(activities.get("categories").is_none());
    assert_eq!(activities["progress"], json!({"updated_at": null}));
    let progress_page = json_call(
        &app,
        Method::GET,
        "/api/v1/progress",
        Some(&read_progress.raw),
        None,
    )
    .await;
    assert_eq!(progress_page.status(), StatusCode::OK);

    let (_wu, write_only) = api_user(&db, "scope2", Some("favorites:write,progress:write")).await;
    expect_error(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&write_only.raw),
            None,
        )
        .await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;
    let put_fav = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:100",
        Some(&write_only.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(put_fav.status(), StatusCode::OK);
    let write_activities = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/activities",
            Some(&write_only.raw),
            None,
        )
        .await,
    )
    .await;
    assert_keys(&write_activities, &["server_time"]);
    expect_error(
        json_call(&app, Method::GET, "/api/v1/me", Some(&write_only.raw), None).await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;

    // Default token scopes are read-only; omitted scopes never grant writes.
    let (_du, defaults) = api_user(&db, "scope3", None).await;
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:101",
            Some(&defaults.raw),
            Some(json!({"type": "movie"})),
        )
        .await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;
    let default_favs = json_call(
        &app,
        Method::GET,
        "/api/v1/favorites",
        Some(&defaults.raw),
        None,
    )
    .await;
    assert_eq!(default_favs.status(), StatusCode::OK);
    let default_me =
        read_json(json_call(&app, Method::GET, "/api/v1/me", Some(&defaults.raw), None).await)
            .await;
    assert_eq!(
        default_me["token"]["scopes"],
        json!([
            "profile:read",
            "favorites:read",
            "categories:read",
            "progress:read"
        ])
    );

    // Admin role grants nothing extra through this API.
    enable_access(&db, &admin).await;
    let admin_token = make_token(&db, &admin, Some("profile:read")).await;
    let admin_forbidden = expect_error(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&admin_token.raw),
            None,
        )
        .await,
        StatusCode::FORBIDDEN,
        "INSUFFICIENT_SCOPE",
    )
    .await;
    assert_eq!(
        admin_forbidden["error"]["details"]["required_scope"],
        "favorites:read"
    );
    let admin_me = json_call(
        &app,
        Method::GET,
        "/api/v1/me",
        Some(&admin_token.raw),
        None,
    )
    .await;
    assert_eq!(admin_me.status(), StatusCode::OK);

    db.cleanup().await;
}

#[tokio::test]
async fn external_user_isolation_across_favorites_categories_progress() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_a, token_a) = api_user(&db, "isoa", Some(ALL_SCOPES)).await;
    let (_b, token_b) = api_user(&db, "isob", Some(ALL_SCOPES)).await;

    let cat_a = read_json(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token_a.raw),
            Some(json!({"name": "A category"})),
        )
        .await,
    )
    .await;
    let cat_a_id = cat_a["id"].as_str().unwrap().to_string();
    let created_fav = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:300",
        Some(&token_a.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(created_fav.status(), StatusCode::OK);
    let set_cats = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:300/categories",
        Some(&token_a.raw),
        Some(json!({"category_ids": [cat_a_id]})),
    )
    .await;
    assert_eq!(set_cats.status(), StatusCode::OK);
    let prog = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token_a.raw),
            Some(json!({
                "title_ref": "simkl:301", "type": "tv", "season": 2, "episode": 3,
                "position_seconds": 5, "duration_seconds": 100,
                "client_updated_at": rfc(now_micros() - ChronoDuration::seconds(5))
            })),
        )
        .await,
    )
    .await;
    let prog_a_id = prog["progress"]["id"].as_str().unwrap().to_string();

    // B sees only their own data.
    let b_categories = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories",
            Some(&token_b.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(b_categories["items"].as_array().unwrap().len(), 1);
    let b_default_id = b_categories["items"][0]["id"].as_str().unwrap().to_string();
    assert_ne!(b_default_id, cat_a_id);
    assert_eq!(
        read_json(
            json_call(
                &app,
                Method::GET,
                "/api/v1/favorites",
                Some(&token_b.raw),
                None
            )
            .await
        )
        .await,
        json!({"items": [], "next_cursor": null, "has_more": false})
    );
    assert_eq!(
        read_json(
            json_call(
                &app,
                Method::GET,
                "/api/v1/progress",
                Some(&token_b.raw),
                None
            )
            .await
        )
        .await,
        json!({"items": [], "next_cursor": null, "has_more": false})
    );

    // B cannot delete or reference A's resources.
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            "/api/v1/favorites/simkl:300",
            Some(&token_b.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "FAVORITE_NOT_FOUND",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/favorites?category={cat_a_id}"),
            Some(&token_b.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::PATCH,
            &format!("/api/v1/categories/{cat_a_id}"),
            Some(&token_b.raw),
            Some(json!({"name": "Hijack"})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            &format!("/api/v1/categories/{cat_a_id}"),
            Some(&token_b.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            &format!("/api/v1/progress/{prog_a_id}"),
            Some(&token_b.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "PROGRESS_NOT_FOUND",
    )
    .await;

    // B creates their own favorite for the same title_ref, then an atomic
    // foreign category replacement fails without changing memberships.
    let b_fav = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:300",
        Some(&token_b.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(b_fav.status(), StatusCode::OK);
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:300/categories",
            Some(&token_b.raw),
            Some(json!({"category_ids": [cat_a_id]})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    let b_favs = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&token_b.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(b_favs["items"][0]["category_ids"], json!([b_default_id]));

    // Same title_ref progress is independent per user (different ids).
    let b_prog = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token_b.raw),
            Some(json!({
                "title_ref": "simkl:301", "type": "tv", "season": 2, "episode": 3,
                "position_seconds": 9, "duration_seconds": 100,
                "client_updated_at": rfc(now_micros() - ChronoDuration::seconds(2))
            })),
        )
        .await,
    )
    .await;
    assert_ne!(b_prog["progress"]["id"], prog_a_id);
    assert_eq!(b_prog["progress"]["position_seconds"], 9.0);
    let a_prog_list = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress",
            Some(&token_a.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(a_prog_list["items"].as_array().unwrap().len(), 1);
    assert_eq!(a_prog_list["items"][0]["position_seconds"], 5.0);

    // A's data is untouched by B's probes.
    let a_favs = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&token_a.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(a_favs["items"][0]["category_ids"], json!([cat_a_id]));
    let a_cats = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories",
            Some(&token_a.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(a_cats["items"].as_array().unwrap().len(), 2);

    db.cleanup().await;
}

#[tokio::test]
async fn categories_endpoint_contract_and_rules() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_user, token) = api_user(&db, "cats", Some(ALL_SCOPES)).await;
    let category_fields = [
        "id",
        "name",
        "is_default",
        "sort_order",
        "created_at",
        "updated_at",
    ];

    let list = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_keys(&list, &["items", "next_cursor", "has_more"]);
    assert_eq!(list["next_cursor"], Value::Null);
    assert_eq!(list["has_more"], false);
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_keys(&items[0], &category_fields);
    let default = items[0].clone();
    let default_id = default["id"].as_str().unwrap().to_string();
    assert_eq!(default["name"], "Default");
    assert_eq!(default["is_default"], true);
    assert_eq!(default["sort_order"], 0);
    assert_ts(&default["created_at"]);
    assert_ts(&default["updated_at"]);

    // Create: trim, case-insensitive uniqueness, validation.
    let created = json_call(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "  Watch later  "})),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created_body = read_json(created).await;
    assert_keys(&created_body, &category_fields);
    assert_eq!(created_body["name"], "Watch later");
    assert_eq!(created_body["is_default"], false);
    assert_eq!(created_body["sort_order"], 1);
    let custom_id = created_body["id"].as_str().unwrap().to_string();

    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "WATCH LATER"})),
        )
        .await,
        StatusCode::CONFLICT,
        "CATEGORY_NAME_CONFLICT",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "default"})),
        )
        .await,
        StatusCode::CONFLICT,
        "CATEGORY_NAME_CONFLICT",
    )
    .await;
    let blank = expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "   "})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(blank["error"]["details"]["field"], "name");
    let too_long = "a".repeat(51);
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": too_long})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": 123})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "ok", "extra": 1})),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_REQUEST",
    )
    .await;

    // Multiple categories for ordering checks.
    let other = read_json(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "Other"})),
        )
        .await,
    )
    .await;
    let other_id = other["id"].as_str().unwrap().to_string();

    // Default is immutable.
    expect_error(
        json_call(
            &app,
            Method::PATCH,
            &format!("/api/v1/categories/{default_id}"),
            Some(&token.raw),
            Some(json!({"name": "Renamed"})),
        )
        .await,
        StatusCode::FORBIDDEN,
        "CATEGORY_DEFAULT_IMMUTABLE",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::PATCH,
            &format!("/api/v1/categories/{default_id}"),
            Some(&token.raw),
            Some(json!({"sort_order": 2})),
        )
        .await,
        StatusCode::FORBIDDEN,
        "CATEGORY_DEFAULT_IMMUTABLE",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            &format!("/api/v1/categories/{default_id}"),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::FORBIDDEN,
        "CATEGORY_DEFAULT_IMMUTABLE",
    )
    .await;

    // Custom update.
    let patched = json_call(
        &app,
        Method::PATCH,
        &format!("/api/v1/categories/{custom_id}"),
        Some(&token.raw),
        Some(json!({"name": "Later", "sort_order": 5})),
    )
    .await;
    assert_eq!(patched.status(), StatusCode::OK);
    let patched_body = read_json(patched).await;
    assert_eq!(patched_body["name"], "Later");
    assert_eq!(patched_body["sort_order"], 5);
    expect_error(
        json_call(
            &app,
            Method::PATCH,
            &format!("/api/v1/categories/{custom_id}"),
            Some(&token.raw),
            Some(json!({})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    for bad_sort in [json!(-1), json!(100001), json!("1"), json!(1.5)] {
        expect_error(
            json_call(
                &app,
                Method::PATCH,
                &format!("/api/v1/categories/{custom_id}"),
                Some(&token.raw),
                Some(json!({"sort_order": bad_sort})),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        )
        .await;
    }
    expect_error(
        json_call(
            &app,
            Method::PATCH,
            &format!("/api/v1/categories/{other_id}"),
            Some(&token.raw),
            Some(json!({"name": "later"})),
        )
        .await,
        StatusCode::CONFLICT,
        "CATEGORY_NAME_CONFLICT",
    )
    .await;
    for missing_id in [Uuid::new_v4().to_string(), "not-a-uuid".to_string()] {
        expect_error(
            json_call(
                &app,
                Method::PATCH,
                &format!("/api/v1/categories/{missing_id}"),
                Some(&token.raw),
                Some(json!({"name": "Nope"})),
            )
            .await,
            StatusCode::NOT_FOUND,
            "CATEGORY_NOT_FOUND",
        )
        .await;
    }

    // Order: Default first, then sort_order ascending.
    let ordered = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let names: Vec<&str> = ordered["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Default", "Other", "Later"]);
    assert_eq!(ordered["items"][0]["is_default"], true);

    // Delete custom category: 204, tombstone with updated_since.
    let deleted = json_call(
        &app,
        Method::DELETE,
        &format!("/api/v1/categories/{other_id}"),
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        deleted.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            &format!("/api/v1/categories/{other_id}"),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            "/api/v1/categories/not-a-uuid",
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    let sync_list = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories?updated_since=1970-01-01T00:00:00Z",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let tombstone = sync_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["deleted"] == true)
        .expect("category tombstone");
    assert_keys(tombstone, &["id", "deleted", "deleted_at", "updated_at"]);
    assert_eq!(tombstone["id"], other_id);
    assert_eq!(tombstone["deleted"], true);
    assert_ts(&tombstone["deleted_at"]);
    assert_ts(&tombstone["updated_at"]);

    // NFC: composed and decomposed input normalize to the same category name
    // and duplicate detection rejects the NFC-equivalent name.
    let nfc_created = json_call(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "Caf\u{e9}"})),
    )
    .await;
    assert_eq!(nfc_created.status(), StatusCode::CREATED);
    let nfc_body = read_json(nfc_created).await;
    assert_eq!(nfc_body["name"], "Caf\u{e9}");
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "Cafe\u{301}"})),
        )
        .await,
        StatusCode::CONFLICT,
        "CATEGORY_NAME_CONFLICT",
    )
    .await;

    db.cleanup().await;
}

fn parse_ts(value: &Value) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value.as_str().expect("timestamp string"))
        .expect("valid RFC 3339")
        .with_timezone(&Utc)
}

fn ms_floor(ts: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ts.timestamp_millis()).unwrap()
}

#[tokio::test]
async fn favorites_contract_memberships_category_delete_and_tombstones() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_user, token) = api_user(&db, "favs", Some(ALL_SCOPES)).await;
    let favorite_fields = [
        "title_ref",
        "type",
        "ids",
        "category_ids",
        "created_at",
        "updated_at",
    ];

    let default_id = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let created = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:500",
        Some(&token.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let created_body = read_json(created).await;
    assert_keys(&created_body, &favorite_fields);
    assert_eq!(created_body["title_ref"], "simkl:500");
    assert_eq!(created_body["type"], "movie");
    assert_eq!(created_body["ids"], json!({"simkl": "500"}));
    assert_eq!(created_body["category_ids"], json!([default_id]));
    assert_ts(&created_body["created_at"]);
    assert_ts(&created_body["updated_at"]);

    // Idempotent re-add keeps the favorite and categories.
    let again = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500",
            Some(&token.raw),
            Some(json!({"type": "movie"})),
        )
        .await,
    )
    .await;
    assert_eq!(again["created_at"], created_body["created_at"]);
    assert_eq!(again["category_ids"], created_body["category_ids"]);

    // Conflicting type.
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500",
            Some(&token.raw),
            Some(json!({"type": "tv"})),
        )
        .await,
        StatusCode::CONFLICT,
        "TITLE_TYPE_CONFLICT",
    )
    .await;

    // Path title_ref validation.
    for bad_ref in [
        "simkl:0",
        "simkl:01",
        "simkl:-1",
        "simkl:",
        "abc",
        "tmdb:500",
        "simkl:123456789012345678901",
    ] {
        expect_error(
            json_call(
                &app,
                Method::PUT,
                &format!("/api/v1/favorites/{bad_ref}"),
                Some(&token.raw),
                Some(json!({"type": "movie"})),
            )
            .await,
            StatusCode::BAD_REQUEST,
            "TITLE_REF_INVALID",
        )
        .await;
    }
    // Percent-encoded colon decodes to a valid ref.
    let encoded = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl%3A500",
        Some(&token.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(encoded.status(), StatusCode::OK);

    // Body validation.
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500",
            Some(&token.raw),
            Some(json!({"type": "tv", "extra": true})),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_REQUEST",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:501",
            Some(&token.raw),
            Some(json!({"type": "bogus"})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:501",
            Some(&token.raw),
            Some(json!({"type": 1})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;

    // Membership replacement.
    let custom = read_json(
        json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "Custom"})),
        )
        .await,
    )
    .await;
    let custom_id = custom["id"].as_str().unwrap().to_string();
    let set_custom = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": [custom_id]})),
        )
        .await,
    )
    .await;
    assert_eq!(set_custom["category_ids"], json!([custom_id]));
    assert!(parse_ts(&set_custom["updated_at"]) > parse_ts(&created_body["updated_at"]));

    let both = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": [custom_id, default_id]})),
        )
        .await,
    )
    .await;
    assert_eq!(both["category_ids"], json!([default_id, custom_id]));

    // Atomic failure on unknown category changes nothing.
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": [custom_id, Uuid::new_v4().to_string()]})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    let unchanged = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500",
            Some(&token.raw),
            Some(json!({"type": "movie"})),
        )
        .await,
    )
    .await;
    assert_eq!(unchanged["category_ids"], json!([default_id, custom_id]));

    for bad_body in [
        json!({"category_ids": "x"}),
        json!({"category_ids": [1]}),
        json!({}),
        json!({"category_ids": [], "extra": 1}),
    ] {
        let expected_status = if bad_body.get("extra").is_some() {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        let expected_code = if bad_body.get("extra").is_some() {
            "INVALID_REQUEST"
        } else {
            "VALIDATION_ERROR"
        };
        expect_error(
            json_call(
                &app,
                Method::PUT,
                "/api/v1/favorites/simkl:500/categories",
                Some(&token.raw),
                Some(bad_body),
            )
            .await,
            expected_status,
            expected_code,
        )
        .await;
    }
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": [Uuid::new_v4().to_string()]})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "CATEGORY_NOT_FOUND",
    )
    .await;
    // Duplicate ids and >100 ids.
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": [custom_id, custom_id]})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    let too_many: Vec<String> = (0..101).map(|_| Uuid::new_v4().to_string()).collect();
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": too_many})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:999/categories",
            Some(&token.raw),
            Some(json!({"category_ids": []})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "FAVORITE_NOT_FOUND",
    )
    .await;

    // Empty membership = uncategorized filter.
    let empty = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/favorites/simkl:500/categories",
            Some(&token.raw),
            Some(json!({"category_ids": []})),
        )
        .await,
    )
    .await;
    assert_eq!(empty["category_ids"], json!([]));
    let uncat = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?uncategorized=true",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(uncat["items"].as_array().unwrap().len(), 1);
    assert_eq!(uncat["items"][0]["title_ref"], "simkl:500");

    // Filters and query validation.
    let set_both = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:500/categories",
        Some(&token.raw),
        Some(json!({"category_ids": [custom_id]})),
    )
    .await;
    assert_eq!(set_both.status(), StatusCode::OK);
    let by_movie = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?type=movie",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(by_movie["items"].as_array().unwrap().len(), 1);
    let by_tv = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?type=tv",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(by_tv["items"].as_array().unwrap().is_empty());
    let by_cat = read_json(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/favorites?category={custom_id}"),
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(by_cat["items"].as_array().unwrap().len(), 1);
    let uncat_none = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?uncategorized=true",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(uncat_none["items"].as_array().unwrap().is_empty());

    for (query, status, code) in [
        (
            format!("category={custom_id}&uncategorized=true"),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            "type=book".to_string(),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            "uncategorized=maybe".to_string(),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            "limit=0".to_string(),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            "limit=101".to_string(),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            "limit=abc".to_string(),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            "nope=1".to_string(),
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        ),
        (
            format!("category={}", Uuid::new_v4()),
            StatusCode::NOT_FOUND,
            "CATEGORY_NOT_FOUND",
        ),
        (
            "category=not-a-uuid".to_string(),
            StatusCode::NOT_FOUND,
            "CATEGORY_NOT_FOUND",
        ),
    ] {
        expect_error(
            json_call(
                &app,
                Method::GET,
                &format!("/api/v1/favorites?{query}"),
                Some(&token.raw),
                None,
            )
            .await,
            status,
            code,
        )
        .await;
    }

    // Known IDs from stored titles are returned without any extra metadata.
    sqlx::query(
        "UPDATE titles SET imdb_id = 'tt500', tmdb_id = '55', anilist_id = '77' WHERE type = 'movie' AND simkl_id = 500",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let enriched = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(
        enriched["items"][0]["ids"],
        json!({"simkl": "500", "imdb": "tt500", "tmdb": "55", "anilist": "77"})
    );
    assert_keys(&enriched["items"][0], &favorite_fields);

    // Deleting a category removes memberships, bumps the favorite's
    // updated_at, and never deletes favorites.
    let before_cat_delete = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let updated_before = parse_ts(&before_cat_delete["items"][0]["updated_at"]);
    let delete_cat = json_call(
        &app,
        Method::DELETE,
        &format!("/api/v1/categories/{custom_id}"),
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(delete_cat.status(), StatusCode::NO_CONTENT);
    let after_cat_delete = read_json(
        json_call(
            &app,
            Method::GET,
            &format!(
                "/api/v1/favorites?updated_since={}",
                rfc(updated_before - ChronoDuration::seconds(1))
            ),
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(after_cat_delete["items"].as_array().unwrap().len(), 1);
    assert_eq!(after_cat_delete["items"][0]["title_ref"], "simkl:500");
    assert_eq!(after_cat_delete["items"][0]["category_ids"], json!([]));
    assert!(parse_ts(&after_cat_delete["items"][0]["updated_at"]) > updated_before);

    // Delete favorite: tombstone with updated_since, never without.
    let deleted = json_call(
        &app,
        Method::DELETE,
        "/api/v1/favorites/simkl:500",
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            "/api/v1/favorites/simkl:500",
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "FAVORITE_NOT_FOUND",
    )
    .await;
    let active = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(active["items"].as_array().unwrap().is_empty());
    let sync_page = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?updated_since=1970-01-01T00:00:00Z",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let items = sync_page["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_keys(
        &items[0],
        &["title_ref", "type", "deleted", "deleted_at", "updated_at"],
    );
    assert_eq!(items[0]["title_ref"], "simkl:500");
    assert_eq!(items[0]["type"], "movie");
    assert_eq!(items[0]["deleted"], true);
    assert_ts(&items[0]["deleted_at"]);
    assert_eq!(items[0]["deleted_at"], items[0]["updated_at"]);

    // Categories survive favorite deletion; re-add clears the tombstone.
    let cats_after = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(cats_after["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["name"] == "Default"));
    let readded = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:500",
        Some(&token.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(readded.status(), StatusCode::OK);
    let readded_body = read_json(readded).await;
    assert_eq!(readded_body["category_ids"], json!([default_id]));
    let after_readd = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?updated_since=1970-01-01T00:00:00Z",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let items = after_readd["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].get("deleted").is_none());

    db.cleanup().await;
}

#[tokio::test]
async fn progress_contract_timestamps_watched_filters_and_tombstones() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_user, token) = api_user(&db, "prog", Some(ALL_SCOPES)).await;
    let progress_fields = [
        "id",
        "title_ref",
        "type",
        "ids",
        "season",
        "episode",
        "position_seconds",
        "duration_seconds",
        "watched",
        "client_updated_at",
        "created_at",
        "updated_at",
    ];
    let base = ms_floor(now_micros() - ChronoDuration::seconds(60));
    let base_s = rfc(base);

    let first = json_call(
        &app,
        Method::PUT,
        "/api/v1/progress",
        Some(&token.raw),
        Some(json!({
            "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
            "position_seconds": 100, "duration_seconds": 1000,
            "client_updated_at": base_s
        })),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let first_body = read_json(first).await;
    assert_eq!(first_body["applied"], true);
    assert_keys(&first_body["progress"], &progress_fields);
    let progress_id = first_body["progress"]["id"].as_str().unwrap().to_string();
    assert_eq!(first_body["progress"]["title_ref"], "simkl:600");
    assert_eq!(first_body["progress"]["type"], "tv");
    assert_eq!(first_body["progress"]["ids"], json!({"simkl": "600"}));
    assert_eq!(first_body["progress"]["season"], 1);
    assert_eq!(first_body["progress"]["episode"], 1);
    assert_eq!(first_body["progress"]["position_seconds"], 100.0);
    assert_eq!(first_body["progress"]["duration_seconds"], 1000.0);
    assert_eq!(first_body["progress"]["watched"], false);
    assert_eq!(first_body["progress"]["client_updated_at"], base_s);
    assert_ts(&first_body["progress"]["created_at"]);
    assert_ts(&first_body["progress"]["updated_at"]);
    let first_updated_at = first_body["progress"]["updated_at"].clone();

    // Older timestamp ignored with the current record.
    let stale = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 200, "duration_seconds": 1000,
                "client_updated_at": rfc(base - ChronoDuration::seconds(5))
            })),
        )
        .await,
    )
    .await;
    assert_eq!(stale["applied"], false);
    assert_eq!(stale["progress"]["position_seconds"], 100.0);
    assert_eq!(stale["progress"]["updated_at"], first_updated_at);

    // Equal timestamp, identical payload -> applied no-op.
    let equal_same = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 100, "duration_seconds": 1000,
                "client_updated_at": base_s
            })),
        )
        .await,
    )
    .await;
    assert_eq!(equal_same["applied"], true);
    assert_eq!(equal_same["progress"]["updated_at"], first_updated_at);

    // Equal timestamp, different payload -> ignored stale.
    let equal_changed = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 150, "duration_seconds": 1000,
                "client_updated_at": base_s
            })),
        )
        .await,
    )
    .await;
    assert_eq!(equal_changed["applied"], false);
    assert_eq!(equal_changed["progress"]["position_seconds"], 100.0);

    // 899/1000 is not watched; 900/1000 is watched when watched is omitted.
    let at_899 = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 899, "duration_seconds": 1000, "watched": false,
                "client_updated_at": rfc(base + ChronoDuration::seconds(1))
            })),
        )
        .await,
    )
    .await;
    assert_eq!(at_899["applied"], true);
    assert_eq!(at_899["progress"]["watched"], false);

    let at_900 = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 900, "duration_seconds": 1000,
                "client_updated_at": rfc(base + ChronoDuration::seconds(2))
            })),
        )
        .await,
    )
    .await;
    assert_eq!(at_900["applied"], true);
    assert_eq!(at_900["progress"]["watched"], true);

    // Explicit false overrides the 90% rule (manual unwatch).
    let unwatch = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 900, "duration_seconds": 1000, "watched": false,
                "client_updated_at": rfc(base + ChronoDuration::seconds(3))
            })),
        )
        .await,
    )
    .await;
    assert_eq!(unwatch["applied"], true);
    assert_eq!(unwatch["progress"]["watched"], false);

    // Explicit true at position 0 marks watched.
    let explicit = read_json(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 0, "watched": true,
                "client_updated_at": rfc(base + ChronoDuration::seconds(4))
            })),
        )
        .await,
    )
    .await;
    assert_eq!(explicit["applied"], true);
    assert_eq!(explicit["progress"]["watched"], true);
    assert_eq!(explicit["progress"]["duration_seconds"], Value::Null);

    // Future timestamp rejected.
    let future_body = expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:602", "type": "movie",
                "position_seconds": 1, "duration_seconds": 100,
                "client_updated_at": rfc(now_micros() + ChronoDuration::minutes(6))
            })),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "CLIENT_TIMESTAMP_FUTURE",
    )
    .await;
    assert_eq!(
        future_body["error"]["details"]["field"],
        "client_updated_at"
    );

    // Validation errors with exact field details.
    for (body, field) in [
        (
            json!({"title_ref": "simkl:602", "type": "movie", "position_seconds": 1}),
            "client_updated_at",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "position_seconds": 1, "client_updated_at": "not-a-time"}),
            "client_updated_at",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "client_updated_at": base_s}),
            "position_seconds",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "position_seconds": null, "client_updated_at": base_s}),
            "position_seconds",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "position_seconds": 1, "duration_seconds": 0, "client_updated_at": base_s}),
            "duration_seconds",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "position_seconds": 102, "duration_seconds": 100, "client_updated_at": base_s}),
            "position_seconds",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "position_seconds": 1, "watched": "yes", "client_updated_at": base_s}),
            "watched",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "movie", "season": 1, "position_seconds": 1, "client_updated_at": base_s}),
            "season",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "tv", "position_seconds": 1, "client_updated_at": base_s}),
            "season",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "tv", "season": 1, "position_seconds": 1, "client_updated_at": base_s}),
            "episode",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "tv", "season": 10000, "episode": 1, "position_seconds": 1, "client_updated_at": base_s}),
            "season",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "tv", "season": 0, "episode": 0, "position_seconds": 1, "client_updated_at": base_s}),
            "episode",
        ),
        (
            json!({"title_ref": "simkl:602", "type": "book", "position_seconds": 1, "client_updated_at": base_s}),
            "type",
        ),
    ] {
        let body = expect_error(
            json_call(
                &app,
                Method::PUT,
                "/api/v1/progress",
                Some(&token.raw),
                Some(body),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        )
        .await;
        assert_eq!(body["error"]["details"]["field"], field, "body: {body}");
    }
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:01", "type": "movie",
                "position_seconds": 1, "client_updated_at": base_s
            })),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "TITLE_REF_INVALID",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:602", "type": "movie",
                "position_seconds": 1, "client_updated_at": base_s, "extra": 1
            })),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_REQUEST",
    )
    .await;

    // Season 0 specials allowed; movie + other fixtures for filters.
    let special = json_call(
        &app,
        Method::PUT,
        "/api/v1/progress",
        Some(&token.raw),
        Some(json!({
            "title_ref": "simkl:611", "type": "tv", "season": 0, "episode": 1,
            "position_seconds": 1, "duration_seconds": 100,
            "client_updated_at": base_s
        })),
    )
    .await;
    assert_eq!(special.status(), StatusCode::OK);
    let movie_602 = json_call(
        &app,
        Method::PUT,
        "/api/v1/progress",
        Some(&token.raw),
        Some(json!({
            "title_ref": "simkl:602", "type": "movie",
            "position_seconds": 1, "duration_seconds": 100,
            "client_updated_at": base_s
        })),
    )
    .await;
    assert_eq!(movie_602.status(), StatusCode::OK);
    let movie_601 = json_call(
        &app,
        Method::PUT,
        "/api/v1/progress",
        Some(&token.raw),
        Some(json!({
            "title_ref": "simkl:601", "type": "movie",
            "position_seconds": 1, "duration_seconds": 100,
            "client_updated_at": base_s
        })),
    )
    .await;
    assert_eq!(movie_601.status(), StatusCode::OK);

    // Type conflict for same title_ref.
    expect_error(
        json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": "simkl:601", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 1, "client_updated_at": base_s
            })),
        )
        .await,
        StatusCode::CONFLICT,
        "TITLE_TYPE_CONFLICT",
    )
    .await;

    // Filters combine with AND.
    let tv_watched = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?type=tv&watched=true",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let tv_watched_items = tv_watched["items"].as_array().unwrap();
    assert_eq!(tv_watched_items.len(), 1);
    assert_eq!(tv_watched_items[0]["title_ref"], "simkl:600");

    let unwatched_movies = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?type=movie&watched=false",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(unwatched_movies["items"].as_array().unwrap().len(), 2);

    let by_title = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?title_ref=simkl%3A602",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(by_title["items"].as_array().unwrap().len(), 1);
    assert_eq!(by_title["items"][0]["title_ref"], "simkl:602");
    let combined_empty = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?type=tv&title_ref=simkl%3A602",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(combined_empty["items"].as_array().unwrap().is_empty());

    expect_error(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?title_ref=simkl%3A01",
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "TITLE_REF_INVALID",
    )
    .await;
    for query in ["watched=1", "type=book", "limit=0", "nope=1"] {
        expect_error(
            json_call(
                &app,
                Method::GET,
                &format!("/api/v1/progress?{query}"),
                Some(&token.raw),
                None,
            )
            .await,
            StatusCode::BAD_REQUEST,
            "INVALID_QUERY",
        )
        .await;
    }

    // Delete + tombstone.
    let deleted = json_call(
        &app,
        Method::DELETE,
        &format!("/api/v1/progress/{progress_id}"),
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            &format!("/api/v1/progress/{progress_id}"),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "PROGRESS_NOT_FOUND",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::DELETE,
            "/api/v1/progress/not-a-uuid",
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "PROGRESS_NOT_FOUND",
    )
    .await;

    let sync_page = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?updated_since=1970-01-01T00:00:00Z",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let tombstone = sync_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["deleted"] == true)
        .expect("progress tombstone");
    assert_keys(
        tombstone,
        &[
            "id",
            "title_ref",
            "type",
            "ids",
            "season",
            "episode",
            "deleted",
            "deleted_at",
            "updated_at",
        ],
    );
    assert_eq!(tombstone["id"], progress_id);
    assert_eq!(tombstone["title_ref"], "simkl:600");
    assert_eq!(tombstone["type"], "tv");
    assert_eq!(tombstone["ids"], json!({"simkl": "600"}));
    assert_eq!(tombstone["season"], 1);
    assert_eq!(tombstone["episode"], 1);
    assert_eq!(tombstone["deleted"], true);
    assert_ts(&tombstone["deleted_at"]);
    assert_eq!(tombstone["deleted_at"], tombstone["updated_at"]);

    // Activities reflect progress changes including tombstones.
    let activities = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/activities",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_ts(&activities["server_time"]);
    assert_ts(&activities["progress"]["updated_at"]);
    assert!(parse_ts(&activities["progress"]["updated_at"]) >= parse_ts(&tombstone["deleted_at"]));

    db.cleanup().await;
}

#[tokio::test]
async fn progress_batch_partial_results_structure_and_body_limit() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_user, token) = api_user(&db, "batch", Some(ALL_SCOPES)).await;
    let base = ms_floor(now_micros() - ChronoDuration::seconds(300));

    let seed = json_call(
        &app,
        Method::PUT,
        "/api/v1/progress",
        Some(&token.raw),
        Some(json!({
            "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
            "position_seconds": 10, "duration_seconds": 100,
            "client_updated_at": rfc(base)
        })),
    )
    .await;
    assert_eq!(seed.status(), StatusCode::OK);

    let body = json!({
        "items": [
            {
                "title_ref": "simkl:700", "type": "movie",
                "position_seconds": 10, "duration_seconds": 100,
                "client_updated_at": rfc(base)
            },
            {
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 5, "duration_seconds": 100,
                "client_updated_at": rfc(base - ChronoDuration::seconds(100))
            },
            {
                "title_ref": "simkl:702", "type": "movie",
                "position_seconds": 10,
                "client_updated_at": rfc(now_micros() + ChronoDuration::minutes(10))
            },
            {
                "title_ref": "bad", "type": "movie",
                "position_seconds": 10, "client_updated_at": rfc(base)
            },
            {
                "title_ref": "simkl:703", "type": "movie", "season": 1,
                "position_seconds": 10, "client_updated_at": rfc(base)
            },
            {
                "title_ref": "simkl:704", "type": "movie",
                "position_seconds": 10, "client_updated_at": rfc(base),
                "extra": true
            }
        ]
    });
    let response = json_call(
        &app,
        Method::POST,
        "/api/v1/progress/batch",
        Some(&token.raw),
        Some(body),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result = read_json(response).await;
    assert_eq!(
        result["summary"],
        json!({"total": 6, "applied": 1, "ignored": 1, "invalid": 4})
    );
    let results = result["results"].as_array().unwrap();
    assert_eq!(results.len(), 6);
    for (index, entry) in results.iter().enumerate() {
        assert_eq!(entry["index"], index);
    }
    assert_eq!(results[0]["outcome"], "applied");
    assert_eq!(results[0]["progress"]["title_ref"], "simkl:700");
    assert_eq!(results[1]["outcome"], "ignored_stale");
    assert_eq!(results[1]["progress"]["position_seconds"], 10.0);
    assert_eq!(results[2]["outcome"], "invalid");
    assert_eq!(results[2]["error"]["code"], "CLIENT_TIMESTAMP_FUTURE");
    assert_eq!(results[2]["error"]["details"]["field"], "client_updated_at");
    assert_eq!(results[3]["outcome"], "invalid");
    assert_eq!(results[3]["error"]["code"], "TITLE_REF_INVALID");
    assert_eq!(results[4]["outcome"], "invalid");
    assert_eq!(results[4]["error"]["code"], "VALIDATION_ERROR");
    assert_eq!(results[4]["error"]["details"]["field"], "season");
    assert_eq!(results[5]["outcome"], "invalid");
    assert_eq!(results[5]["error"]["code"], "INVALID_REQUEST");

    // Only the valid item was applied.
    let applied = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?title_ref=simkl%3A700",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(applied["items"].as_array().unwrap().len(), 1);
    for absent in ["simkl:702", "simkl:703", "simkl:704"] {
        let page = read_json(
            json_call(
                &app,
                Method::GET,
                &format!("/api/v1/progress?title_ref={absent}"),
                Some(&token.raw),
                None,
            )
            .await,
        )
        .await;
        assert!(
            page["items"].as_array().unwrap().is_empty(),
            "{absent} not applied"
        );
    }
    let seeded = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?title_ref=simkl%3A600",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(seeded["items"][0]["position_seconds"], 10.0);

    // Structural errors are whole-request.
    let missing_items = expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/progress/batch",
            Some(&token.raw),
            Some(json!({})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    assert_eq!(missing_items["error"]["details"]["field"], "items");
    for body in [
        json!({"items": []}),
        json!({"items": "x"}),
        json!({"items": (0..101).map(|_| json!({
            "title_ref": "simkl:1", "type": "movie",
            "position_seconds": 1, "client_updated_at": rfc(base)
        })).collect::<Vec<_>>() }),
    ] {
        expect_error(
            json_call(
                &app,
                Method::POST,
                "/api/v1/progress/batch",
                Some(&token.raw),
                Some(body),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        )
        .await;
    }
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/progress/batch",
            Some(&token.raw),
            Some(json!({"items": [1]})),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_REQUEST",
    )
    .await;
    expect_error(
        json_call(
            &app,
            Method::POST,
            "/api/v1/progress/batch",
            Some(&token.raw),
            Some(json!({"items": [], "extra": true})),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_REQUEST",
    )
    .await;

    // Non-batch body limit is 64 KiB.
    let oversized_name = "x".repeat(70 * 1024);
    let oversized = json_call(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": oversized_name})),
    )
    .await;
    expect_error(
        oversized,
        StatusCode::PAYLOAD_TOO_LARGE,
        "PAYLOAD_TOO_LARGE",
    )
    .await;

    // Batch allows 64 KiB..256 KiB bodies.
    let pad = "p".repeat(1200);
    let items: Vec<Value> = (0..60)
        .map(|index| {
            json!({
                "title_ref": format!("simkl:{}", 8000 + index),
                "type": "movie",
                "position_seconds": 1,
                "client_updated_at": rfc(base),
                "pad": pad
            })
        })
        .collect();
    let mid_body = json!({"items": items});
    assert!(serde_json::to_vec(&mid_body).unwrap().len() > 64 * 1024);
    assert!(serde_json::to_vec(&mid_body).unwrap().len() < 256 * 1024);
    let mid = json_call(
        &app,
        Method::POST,
        "/api/v1/progress/batch",
        Some(&token.raw),
        Some(mid_body),
    )
    .await;
    assert_eq!(mid.status(), StatusCode::OK);
    let mid_result = read_json(mid).await;
    assert_eq!(mid_result["summary"]["total"], 60);
    assert_eq!(mid_result["summary"]["invalid"], 60);
    assert_eq!(mid_result["results"][0]["error"]["code"], "INVALID_REQUEST");

    // Batch body limit is 256 KiB.
    let big_pad = "p".repeat(3100);
    let items: Vec<Value> = (0..100)
        .map(|index| {
            json!({
                "title_ref": format!("simkl:{}", 9000 + index),
                "type": "movie",
                "position_seconds": 1,
                "client_updated_at": rfc(base),
                "pad": big_pad
            })
        })
        .collect();
    let huge_body = json!({"items": items});
    assert!(serde_json::to_vec(&huge_body).unwrap().len() > 256 * 1024);
    let huge = json_call(
        &app,
        Method::POST,
        "/api/v1/progress/batch",
        Some(&token.raw),
        Some(huge_body),
    )
    .await;
    expect_error(huge, StatusCode::PAYLOAD_TOO_LARGE, "PAYLOAD_TOO_LARGE").await;

    db.cleanup().await;
}

fn retry_after(response: &Response) -> u64 {
    response
        .headers()
        .get(header::RETRY_AFTER)
        .expect("Retry-After header")
        .to_str()
        .unwrap()
        .parse::<u64>()
        .expect("Retry-After integer seconds")
}

#[tokio::test]
async fn pagination_cursors_filter_binding_and_updated_since_inclusive() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_user, token) = api_user(&db, "page", Some(ALL_SCOPES)).await;

    for id in 801..=805 {
        let response = json_call(
            &app,
            Method::PUT,
            &format!("/api/v1/favorites/simkl:{id}"),
            Some(&token.raw),
            Some(json!({"type": "movie"})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    // Follow opaque cursors through 2/2/1 pages.
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    let mut sizes = Vec::new();
    let mut pages = 0;
    loop {
        let mut uri = "/api/v1/favorites?limit=2".to_string();
        if let Some(cursor) = &cursor {
            uri.push_str(&format!("&cursor={cursor}"));
        }
        let page =
            read_json(json_call(&app, Method::GET, &uri, Some(&token.raw), None).await).await;
        let items = page["items"].as_array().unwrap();
        sizes.push(items.len());
        for item in items {
            seen.push(item["title_ref"].as_str().unwrap().to_string());
        }
        pages += 1;
        assert!(pages < 10);
        let has_more = page["has_more"].as_bool().unwrap();
        if !has_more {
            assert_eq!(page["next_cursor"], Value::Null);
            break;
        }
        cursor = Some(page["next_cursor"].as_str().unwrap().to_string());
    }
    assert_eq!(sizes, vec![2, 2, 1]);
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 5);
    assert_eq!(seen.len(), 5);

    // Invalid, tampered and cross-endpoint cursors.
    let page1 = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?limit=2",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let good_cursor = page1["next_cursor"].as_str().unwrap().to_string();
    let mut tampered: Vec<char> = good_cursor.chars().collect();
    let last = tampered.len() - 1;
    tampered[last] = if tampered[last] == 'A' { 'B' } else { 'A' };
    let tampered: String = tampered.into_iter().collect();
    for uri in [
        "/api/v1/favorites?cursor=garbage".to_string(),
        "/api/v1/favorites?cursor=".to_string(),
        format!("/api/v1/favorites?cursor={tampered}"),
        format!("/api/v1/favorites?type=movie&cursor={good_cursor}"),
        format!("/api/v1/favorites?updated_since=1970-01-01T00:00:00Z&cursor={good_cursor}"),
        format!("/api/v1/categories?cursor={good_cursor}"),
    ] {
        expect_error(
            json_call(&app, Method::GET, &uri, Some(&token.raw), None).await,
            StatusCode::BAD_REQUEST,
            "INVALID_CURSOR",
        )
        .await;
    }

    // updated_since is inclusive on the boundary timestamp.
    let all = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/favorites?limit=100",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let target = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["title_ref"] == "simkl:804")
        .unwrap()
        .clone();
    let target_updated = target["updated_at"].as_str().unwrap().to_string();
    let boundary = read_json(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/favorites?limit=100&updated_since={target_updated}"),
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(boundary["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["title_ref"] == "simkl:804"));

    // Order tombstones by deleted_at and exclude older ones.
    for id in [806, 807] {
        let response = json_call(
            &app,
            Method::PUT,
            &format!("/api/v1/favorites/simkl:{id}"),
            Some(&token.raw),
            Some(json!({"type": "movie"})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    async fn tombstone_deleted_at(app: &Router, token: &str, title_ref: &str) -> Value {
        let page = read_json(
            json_call(
                app,
                Method::GET,
                "/api/v1/favorites?updated_since=1970-01-01T00:00:00Z&limit=100",
                Some(token),
                None,
            )
            .await,
        )
        .await;
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["deleted"] == true && item["title_ref"] == title_ref)
            .unwrap()["deleted_at"]
            .clone()
    }
    let delete_806 = json_call(
        &app,
        Method::DELETE,
        "/api/v1/favorites/simkl:806",
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(delete_806.status(), StatusCode::NO_CONTENT);
    let delete_807 = json_call(
        &app,
        Method::DELETE,
        "/api/v1/favorites/simkl:807",
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(delete_807.status(), StatusCode::NO_CONTENT);
    let ts_806 = tombstone_deleted_at(&app, &token.raw, "simkl:806").await;
    assert_ts(&ts_806);
    // 806 was deleted before 807: recreate the ordering check using direct DB
    // timestamps to avoid relying on wall-clock between requests.
    let deleted_806: DateTime<Utc> =
        sqlx::query_scalar("SELECT deleted_at FROM sync_tombstones WHERE entity_type='favorite' AND payload->>'title_id' = (SELECT id::text FROM titles WHERE type='movie' AND simkl_id=806)")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    let deleted_807: DateTime<Utc> =
        sqlx::query_scalar("SELECT deleted_at FROM sync_tombstones WHERE entity_type='favorite' AND payload->>'title_id' = (SELECT id::text FROM titles WHERE type='movie' AND simkl_id=807)")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(deleted_807 >= deleted_806);
    let since_807 = rfc(deleted_807);
    let only_807 = read_json(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/favorites?limit=100&updated_since={since_807}"),
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let items = only_807["items"].as_array().unwrap();
    assert!(items
        .iter()
        .any(|item| item["deleted"] == true && item["title_ref"] == "simkl:807"));
    assert!(!items.iter().any(|item| item["title_ref"] == "simkl:806"));

    // Mixed active + tombstone stream across pages.
    let create_808 = json_call(
        &app,
        Method::PUT,
        "/api/v1/favorites/simkl:808",
        Some(&token.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(create_808.status(), StatusCode::OK);
    let since = since_807.clone();
    let mut stream = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut uri = format!("/api/v1/favorites?limit=1&updated_since={since}");
        if let Some(cursor) = &cursor {
            uri.push_str(&format!("&cursor={cursor}"));
        }
        let page =
            read_json(json_call(&app, Method::GET, &uri, Some(&token.raw), None).await).await;
        for item in page["items"].as_array().unwrap() {
            stream.push((
                item["title_ref"].as_str().unwrap().to_string(),
                item.get("deleted").is_some(),
            ));
        }
        if !page["has_more"].as_bool().unwrap() {
            break;
        }
        cursor = Some(page["next_cursor"].as_str().unwrap().to_string());
    }
    assert!(stream.contains(&("simkl:808".to_string(), false)));
    assert!(stream.contains(&("simkl:807".to_string(), true)));
    // Changing updated_since invalidates the cursor.
    let first_page = read_json(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/favorites?limit=1&updated_since={since}"),
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    let cursor = first_page["next_cursor"].as_str().unwrap();
    expect_error(
        json_call(
            &app,
            Method::GET,
            &format!(
                "/api/v1/favorites?limit=1&updated_since=1970-01-01T00:00:00Z&cursor={cursor}"
            ),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_CURSOR",
    )
    .await;

    // Category pagination + cursor binding.
    for name in ["Page A", "Page B"] {
        let response = json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": name})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let first_cat_page = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/categories?limit=1",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(first_cat_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(first_cat_page["has_more"], true);
    let cat_cursor = first_cat_page["next_cursor"].as_str().unwrap().to_string();
    expect_error(
        json_call(
            &app,
            Method::GET,
            &format!(
                "/api/v1/categories?limit=1&updated_since=1970-01-01T00:00:00Z&cursor={cat_cursor}"
            ),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_CURSOR",
    )
    .await;
    let mut cat_names = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut uri = "/api/v1/categories?limit=1".to_string();
        if let Some(cursor) = &cursor {
            uri.push_str(&format!("&cursor={cursor}"));
        }
        let page =
            read_json(json_call(&app, Method::GET, &uri, Some(&token.raw), None).await).await;
        for item in page["items"].as_array().unwrap() {
            cat_names.push(item["name"].as_str().unwrap().to_string());
        }
        if !page["has_more"].as_bool().unwrap() {
            break;
        }
        cursor = Some(page["next_cursor"].as_str().unwrap().to_string());
    }
    cat_names.sort();
    assert_eq!(cat_names, vec!["Default", "Page A", "Page B"]);
    // Cross-endpoint cursor rejected.
    expect_error(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/progress?cursor={cat_cursor}"),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_CURSOR",
    )
    .await;

    // Progress pagination + filter-bound cursor.
    let base = ms_floor(now_micros() - ChronoDuration::seconds(30));
    let mut progress_ids = Vec::new();
    for id in 811..=813 {
        let response = json_call(
            &app,
            Method::PUT,
            "/api/v1/progress",
            Some(&token.raw),
            Some(json!({
                "title_ref": format!("simkl:{id}"), "type": "movie",
                "position_seconds": 1, "duration_seconds": 100,
                "client_updated_at": rfc(base)
            })),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = read_json(response).await;
        progress_ids.push(body["progress"]["id"].as_str().unwrap().to_string());
    }
    let first_prog_page = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?limit=2",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(first_prog_page["items"].as_array().unwrap().len(), 2);
    assert_eq!(first_prog_page["has_more"], true);
    let prog_cursor = first_prog_page["next_cursor"].as_str().unwrap().to_string();
    expect_error(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/progress?watched=true&cursor={prog_cursor}"),
            Some(&token.raw),
            None,
        )
        .await,
        StatusCode::BAD_REQUEST,
        "INVALID_CURSOR",
    )
    .await;
    let second_prog_page = read_json(
        json_call(
            &app,
            Method::GET,
            &format!("/api/v1/progress?limit=2&cursor={prog_cursor}"),
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(second_prog_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(second_prog_page["has_more"], false);
    assert_eq!(second_prog_page["next_cursor"], Value::Null);
    let delete_id = &progress_ids[0];
    let deleted = json_call(
        &app,
        Method::DELETE,
        &format!("/api/v1/progress/{delete_id}"),
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let with_tombstone = read_json(
        json_call(
            &app,
            Method::GET,
            "/api/v1/progress?updated_since=1970-01-01T00:00:00Z",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(with_tombstone["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["deleted"] == true && item["id"] == delete_id.as_str()));

    db.cleanup().await;
}

#[tokio::test]
async fn idempotency_replay_conflict_in_progress_release_and_cleanup() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (user, token) = api_user(&db, "idem", Some(ALL_SCOPES)).await;

    let first = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "IdemCat"})),
        &[("Idempotency-Key", "key-1")],
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    assert!(first.headers().get("idempotency-replayed").is_none());
    let first_body = read_json(first).await;

    let replay = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "IdemCat"})),
        &[("Idempotency-Key", "key-1")],
    )
    .await;
    assert_eq!(replay.status(), StatusCode::CREATED);
    assert_eq!(
        replay.headers().get("idempotency-replayed").unwrap(),
        "true"
    );
    assert_eq!(read_json(replay).await, first_body);
    let idem_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM favorite_categories WHERE name = 'IdemCat' AND user_id = $1",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(idem_count, 1);

    // Same key, different body.
    expect_error(
        json_call_headers(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "OtherCat"})),
            &[("Idempotency-Key", "key-1")],
        )
        .await,
        StatusCode::CONFLICT,
        "IDEMPOTENCY_CONFLICT",
    )
    .await;
    let other_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM favorite_categories WHERE name = 'OtherCat'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(other_count, 0);

    // Bad key formats.
    let long_key = "a".repeat(129);
    for key in ["", "bad key", long_key.as_str(), "bad;semi", "bad/slash"] {
        expect_error(
            json_call_headers(
                &app,
                Method::POST,
                "/api/v1/categories",
                Some(&token.raw),
                Some(json!({"name": "KeyTest"})),
                &[("Idempotency-Key", key)],
            )
            .await,
            StatusCode::BAD_REQUEST,
            "INVALID_IDEMPOTENCY_KEY",
        )
        .await;
    }

    // Validation failure doesn't consume the key.
    expect_error(
        json_call_headers(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": ""})),
            &[("Idempotency-Key", "key-2")],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
    )
    .await;
    let fixed = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "Fixed"})),
        &[("Idempotency-Key", "key-2")],
    )
    .await;
    assert_eq!(fixed.status(), StatusCode::CREATED);
    assert!(fixed.headers().get("idempotency-replayed").is_none());
    let fixed_body = read_json(fixed).await;
    let fixed_replay = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "Fixed"})),
        &[("Idempotency-Key", "key-2")],
    )
    .await;
    assert_eq!(fixed_replay.status(), StatusCode::CREATED);
    assert_eq!(
        fixed_replay.headers().get("idempotency-replayed").unwrap(),
        "true"
    );
    assert_eq!(read_json(fixed_replay).await, fixed_body);

    // Business failure (duplicate name) releases the key too.
    expect_error(
        json_call_headers(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&token.raw),
            Some(json!({"name": "Fixed"})),
            &[("Idempotency-Key", "key-3")],
        )
        .await,
        StatusCode::CONFLICT,
        "CATEGORY_NAME_CONFLICT",
    )
    .await;
    let fixed2 = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(json!({"name": "Fixed2"})),
        &[("Idempotency-Key", "key-3")],
    )
    .await;
    assert_eq!(fixed2.status(), StatusCode::CREATED);

    // Pending in-flight record: 409 IDEMPOTENCY_IN_PROGRESS with Retry-After 1;
    // an expired pending row is replaced and executed.
    let stored_path: String = sqlx::query_scalar(
        "SELECT request_path FROM idempotency_keys WHERE user_id = $1 AND idempotency_key = 'key-1'",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let pending_value = json!({"name": "PendingCat"});
    let pending_bytes = serde_json::to_vec(&pending_value).unwrap();
    let pending_fingerprint = sha256_bytes(&pending_bytes).to_vec();
    let pending_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO idempotency_keys
            (user_id, api_token_id, idempotency_key, method, request_path,
             request_fingerprint, state, expires_at)
        VALUES ($1, $2, 'key-pending', 'POST', $3, $4, 'pending', now() + interval '1 hour')
        RETURNING id
        "#,
    )
    .bind(user.id)
    .bind(token.id)
    .bind(&stored_path)
    .bind(&pending_fingerprint)
    .fetch_one(&db.pool)
    .await
    .unwrap();

    let in_progress = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(pending_value.clone()),
        &[("Idempotency-Key", "key-pending")],
    )
    .await;
    assert_eq!(in_progress.status(), StatusCode::CONFLICT);
    assert_eq!(retry_after(&in_progress), 1);
    expect_error(in_progress, StatusCode::CONFLICT, "IDEMPOTENCY_IN_PROGRESS").await;
    let pending_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM favorite_categories WHERE name = 'PendingCat'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(pending_count, 0);

    sqlx::query(
        "UPDATE idempotency_keys SET created_at = now() - interval '2 hours', expires_at = now() - interval '1 hour' WHERE id = $1",
    )
    .bind(pending_id)
    .execute(&db.pool)
    .await
    .unwrap();
    let executed = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(pending_value.clone()),
        &[("Idempotency-Key", "key-pending")],
    )
    .await;
    assert_eq!(executed.status(), StatusCode::CREATED);
    assert!(executed.headers().get("idempotency-replayed").is_none());
    let executed_body = read_json(executed).await;
    let replay_pending = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&token.raw),
        Some(pending_value),
        &[("Idempotency-Key", "key-pending")],
    )
    .await;
    assert_eq!(replay_pending.status(), StatusCode::CREATED);
    assert_eq!(
        replay_pending
            .headers()
            .get("idempotency-replayed")
            .unwrap(),
        "true"
    );
    assert_eq!(read_json(replay_pending).await, executed_body);

    // Batch idempotency.
    let base = ms_floor(now_micros() - ChronoDuration::seconds(10));
    let batch_body = json!({"items": [{
        "title_ref": "simkl:950", "type": "movie",
        "position_seconds": 5, "duration_seconds": 100,
        "client_updated_at": rfc(base)
    }]});
    let batch = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/progress/batch",
        Some(&token.raw),
        Some(batch_body.clone()),
        &[("Idempotency-Key", "batch-key-1")],
    )
    .await;
    assert_eq!(batch.status(), StatusCode::OK);
    let batch_result = read_json(batch).await;
    assert_eq!(batch_result["summary"]["applied"], 1);
    let batch_replay = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/progress/batch",
        Some(&token.raw),
        Some(batch_body),
        &[("Idempotency-Key", "batch-key-1")],
    )
    .await;
    assert_eq!(batch_replay.status(), StatusCode::OK);
    assert_eq!(
        batch_replay.headers().get("idempotency-replayed").unwrap(),
        "true"
    );
    assert_eq!(read_json(batch_replay).await, batch_result);
    let progress_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM watch_progress p JOIN titles t ON t.id=p.title_id WHERE p.user_id=$1 AND t.simkl_id=950",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(progress_count, 1);
    expect_error(
        json_call_headers(
            &app,
            Method::POST,
            "/api/v1/progress/batch",
            Some(&token.raw),
            Some(json!({"items": [{"title_ref": "simkl:951", "type": "movie", "position_seconds": 1, "client_updated_at": rfc(base)}]})),
            &[("Idempotency-Key", "batch-key-1")],
        )
        .await,
        StatusCode::CONFLICT,
        "IDEMPOTENCY_CONFLICT",
    )
    .await;

    // Keys are user-scoped: same key/body by another user executes fresh.
    let (_other, other_token) = api_user(&db, "idem2", Some(ALL_SCOPES)).await;
    let other = json_call_headers(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&other_token.raw),
        Some(json!({"name": "IdemCat"})),
        &[("Idempotency-Key", "key-1")],
    )
    .await;
    assert_eq!(other.status(), StatusCode::CREATED);
    assert!(other.headers().get("idempotency-replayed").is_none());

    // Expired cleanup helper removes rows.
    sqlx::query(
        "UPDATE idempotency_keys SET created_at = now() - interval '2 hours', expires_at = now() - interval '1 hour' WHERE user_id = $1 AND idempotency_key = 'key-1'",
    )
    .bind(user.id)
    .execute(&db.pool)
    .await
    .unwrap();
    let cleaned = idempotency::cleanup_expired(&db.pool).await.unwrap();
    assert!(cleaned >= 1);

    // Periodic background worker removes expired keys and aborts cleanly.
    let worker_key_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO idempotency_keys
            (user_id, api_token_id, idempotency_key, method, request_path,
             request_fingerprint, state, created_at, expires_at)
        VALUES ($1, $2, 'key-worker-cleanup', 'POST', $3, $4, 'pending',
                now() - interval '2 hours', now() - interval '1 hour')
        RETURNING id
        "#,
    )
    .bind(user.id)
    .bind(token.id)
    .bind(&stored_path)
    .bind(&pending_fingerprint)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let worker =
        idempotency::spawn_cleanup_worker_with_interval(db.pool.clone(), Duration::from_millis(25));
    let mut removed = false;
    for _ in 0..100 {
        let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency_keys WHERE id = $1")
            .bind(worker_key_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        if exists == 0 {
            removed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    worker.abort();
    let _ = worker.await;
    assert!(removed, "periodic cleanup worker must remove expired keys");

    db.cleanup().await;
}

#[tokio::test]
async fn rate_limits_per_token_and_per_user_read_write() {
    let db = TestDb::new().await;
    let mut config = test_config(db.db_config.clone(), ServerMode::Full);
    config.api_read_limit_per_minute = 2;
    config.api_write_limit_per_minute = 2;
    config.api_failed_auth_limit_per_minute = 2;
    let app = test_app(&db, config).await;

    let (user_a, token_a1) = api_user(&db, "ratea", Some(ALL_SCOPES)).await;
    let token_a2 = make_token(&db, &user_a, Some(ALL_SCOPES)).await;

    for _ in 0..2 {
        let ok = json_call(
            &app,
            Method::GET,
            "/api/v1/server",
            Some(&token_a1.raw),
            None,
        )
        .await;
        assert_eq!(ok.status(), StatusCode::OK);
    }
    let token_limited = json_call(
        &app,
        Method::GET,
        "/api/v1/server",
        Some(&token_a1.raw),
        None,
    )
    .await;
    assert_eq!(token_limited.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry = retry_after(&token_limited);
    assert!((1..=60).contains(&retry), "retry after {retry}");
    let body = expect_error(token_limited, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;
    assert_eq!(body["error"]["details"]["scope"], "token");
    assert_eq!(body["error"]["details"]["retry_after_seconds"], retry);

    // A second token for the same user hits the per-user bucket.
    let user_limited = json_call(
        &app,
        Method::GET,
        "/api/v1/server",
        Some(&token_a2.raw),
        None,
    )
    .await;
    let body = expect_error(user_limited, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;
    assert_eq!(body["error"]["details"]["scope"], "user");

    // A different user is unaffected.
    let (_user_b, token_b) = api_user(&db, "rateb", Some(ALL_SCOPES)).await;
    let ok_b = json_call(
        &app,
        Method::GET,
        "/api/v1/server",
        Some(&token_b.raw),
        None,
    )
    .await;
    assert_eq!(ok_b.status(), StatusCode::OK);

    // Write buckets are independent from reads.
    let (user_c, write_token) = api_user(&db, "ratec", Some(ALL_SCOPES)).await;
    for index in 0..2 {
        let created = json_call(
            &app,
            Method::POST,
            "/api/v1/categories",
            Some(&write_token.raw),
            Some(json!({"name": format!("Write-{index}")})),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
    }
    let write_limited = json_call(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&write_token.raw),
        Some(json!({"name": "Write-over"})),
    )
    .await;
    let body = expect_error(write_limited, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;
    assert_eq!(body["error"]["details"]["scope"], "token");
    let read_still_ok = json_call(
        &app,
        Method::GET,
        "/api/v1/server",
        Some(&write_token.raw),
        None,
    )
    .await;
    assert_eq!(read_still_ok.status(), StatusCode::OK);

    let second_write_token = make_token(&db, &user_c, Some(ALL_SCOPES)).await;
    let user_write_limited = json_call(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(&second_write_token.raw),
        Some(json!({"name": "Write-over-2"})),
    )
    .await;
    let body = expect_error(
        user_write_limited,
        StatusCode::TOO_MANY_REQUESTS,
        "RATE_LIMITED",
    )
    .await;
    assert_eq!(body["error"]["details"]["scope"], "user");

    db.cleanup().await;
}

#[tokio::test]
async fn failed_auth_rate_limit_per_ip_runs_before_token_checks() {
    let db = TestDb::new().await;
    let mut config = test_config(db.db_config.clone(), ServerMode::Full);
    config.api_failed_auth_limit_per_minute = 2;
    let app = test_app(&db, config).await;
    let (_user, token) = api_user(&db, "failip", Some(ALL_SCOPES)).await;

    // Valid requests do not consume the failed-auth bucket.
    let ok = json_call(&app, Method::GET, "/api/v1/server", Some(&token.raw), None).await;
    assert_eq!(ok.status(), StatusCode::OK);

    let missing = json_call(&app, Method::GET, "/api/v1/me", None, None).await;
    expect_error(missing, StatusCode::UNAUTHORIZED, "TOKEN_MISSING").await;
    let invalid = json_call(
        &app,
        Method::GET,
        "/api/v1/me",
        Some("tml_not-a-real-token"),
        None,
    )
    .await;
    expect_error(invalid, StatusCode::UNAUTHORIZED, "TOKEN_INVALID").await;

    // Third attempt is rejected before any further token check, even with a
    // valid token.
    let blocked = json_call(&app, Method::GET, "/api/v1/me", Some(&token.raw), None).await;
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry = retry_after(&blocked);
    assert!((1..=60).contains(&retry));
    let body = expect_error(blocked, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;
    assert_eq!(body["error"]["details"]["scope"], "ip");
    let still_blocked =
        json_call(&app, Method::GET, "/api/v1/server", Some(&token.raw), None).await;
    expect_error(still_blocked, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;

    db.cleanup().await;
}

#[tokio::test]
async fn transport_limits_methods_not_found_and_mode_switching() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let (_user, token) = api_user(&db, "transport", Some(ALL_SCOPES)).await;

    // Content-Type must be application/json.
    let wrong_type = send(
        &app,
        api_builder(Method::POST, "/api/v1/categories", Some(&token.raw))
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from(r#"{"name":"X"}"#))
            .unwrap(),
    )
    .await;
    expect_error(
        wrong_type,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "UNSUPPORTED_MEDIA_TYPE",
    )
    .await;
    let no_type = send(
        &app,
        api_builder(Method::POST, "/api/v1/categories", Some(&token.raw))
            .body(Body::from(r#"{"name":"X"}"#))
            .unwrap(),
    )
    .await;
    expect_error(
        no_type,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "UNSUPPORTED_MEDIA_TYPE",
    )
    .await;
    let with_charset = send(
        &app,
        api_builder(Method::POST, "/api/v1/categories", Some(&token.raw))
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .body(Body::from(r#"{"name":"Charset"}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(with_charset.status(), StatusCode::CREATED);

    for raw in ["{", "[]", "\"string\"", "null"] {
        let malformed = send(
            &app,
            api_builder(Method::POST, "/api/v1/categories", Some(&token.raw))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(raw))
                .unwrap(),
        )
        .await;
        expect_error(malformed, StatusCode::BAD_REQUEST, "INVALID_REQUEST").await;
    }

    // 64 KiB body limit.
    let big = format!(r#"{{"name":"big","pad":"{}"}}"#, "p".repeat(70 * 1024));
    let oversized = send(
        &app,
        api_builder(Method::POST, "/api/v1/categories", Some(&token.raw))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(big))
            .unwrap(),
    )
    .await;
    expect_error(
        oversized,
        StatusCode::PAYLOAD_TOO_LARGE,
        "PAYLOAD_TOO_LARGE",
    )
    .await;

    // URL length limit (2048 bytes).
    let long_url = format!("/api/v1/server?{}", "a".repeat(2100));
    let long_uri = send(
        &app,
        api_builder(Method::GET, &long_url, Some(&token.raw))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let body = expect_error(long_uri, StatusCode::BAD_REQUEST, "INVALID_REQUEST").await;
    assert_eq!(body["error"]["details"]["field"], "url");

    // Header block limit (16 KiB).
    let big_headers = send(
        &app,
        api_builder(Method::GET, "/api/v1/server", Some(&token.raw))
            .header("x-big", "h".repeat(17 * 1024))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let body = expect_error(big_headers, StatusCode::BAD_REQUEST, "INVALID_REQUEST").await;
    assert_eq!(body["error"]["details"]["field"], "headers");

    // Wrong methods produce the shared 405 envelope; unknown paths 404.
    let wrong_method = send(
        &app,
        api_builder(Method::POST, "/api/v1/server", Some(&token.raw))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(
        wrong_method,
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
    )
    .await;
    let wrong_method_unauth = send(
        &app,
        api_builder(Method::POST, "/api/v1/server", None)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(
        wrong_method_unauth,
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
    )
    .await;
    let wrong_category_method = send(
        &app,
        api_builder(
            Method::GET,
            &format!("/api/v1/categories/{}", Uuid::new_v4()),
            Some(&token.raw),
        )
        .body(Body::empty())
        .unwrap(),
    )
    .await;
    expect_error(
        wrong_category_method,
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
    )
    .await;
    let unknown_path = json_call(&app, Method::GET, "/api/v1/nope", Some(&token.raw), None).await;
    expect_error(unknown_path, StatusCode::NOT_FOUND, "NOT_FOUND").await;
    let unknown_nested = json_call(
        &app,
        Method::GET,
        "/api/v1/categories/x/y",
        Some(&token.raw),
        None,
    )
    .await;
    expect_error(unknown_nested, StatusCode::NOT_FOUND, "NOT_FOUND").await;

    // sync-only mode: same database/tokens, external API only, no metadata.
    let sync_config = test_config(db.db_config.clone(), ServerMode::SyncOnly);
    let sync_app = test_app(&db, sync_config.clone()).await;
    let server = read_json(
        json_call(
            &sync_app,
            Method::GET,
            "/api/v1/server",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(server["mode"], "sync-only");
    assert_eq!(
        server["features"],
        json!({
            "website": false,
            "simkl": false,
            "providers": false,
            "admin_dashboard": false,
            "external_api": true
        })
    );
    let me = json_call(&sync_app, Method::GET, "/api/v1/me", Some(&token.raw), None).await;
    assert_eq!(me.status(), StatusCode::OK);
    let put_fav = json_call(
        &sync_app,
        Method::PUT,
        "/api/v1/favorites/simkl:990",
        Some(&token.raw),
        Some(json!({"type": "movie"})),
    )
    .await;
    assert_eq!(put_fav.status(), StatusCode::OK);
    let metadata_count: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM titles
        WHERE type = 'movie' AND simkl_id = 990
          AND (title IS NULL AND overview IS NULL AND poster_url IS NULL
               AND fanart_url IS NULL AND imdb_id IS NULL AND tmdb_id IS NULL
               AND anilist_id IS NULL AND mal_id IS NULL AND tvdb_id IS NULL
               AND anidb_id IS NULL AND simkl_url IS NULL AND release_year IS NULL
               AND rating IS NULL AND status IS NULL AND release_date IS NULL)
        "#,
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        metadata_count, 1,
        "sync-only stores identity-only title rows"
    );
    let website_absent = json_call(&sync_app, Method::GET, "/api/auth/session", None, None).await;
    assert_eq!(website_absent.status(), StatusCode::NOT_FOUND);

    // Switching back to full mode works on the same data with no migration.
    let full_app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full)).await;
    let full_favs = read_json(
        json_call(
            &full_app,
            Method::GET,
            "/api/v1/favorites",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert!(full_favs["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["title_ref"] == "simkl:990"));

    // Full mode with PUBLIC_API_ENABLED=false removes /api/v1 entirely (404).
    let mut disabled_config = test_config(db.db_config.clone(), ServerMode::Full);
    disabled_config.public_api_enabled = false;
    let state = make_state(&db, disabled_config);
    let disabled_app = build_mode_router(state);
    let disabled_v1 = json_call(
        &disabled_app,
        Method::GET,
        "/api/v1/server",
        Some(&token.raw),
        None,
    )
    .await;
    assert_eq!(disabled_v1.status(), StatusCode::NOT_FOUND);
    let website_ok = json_call(&disabled_app, Method::GET, "/api/auth/session", None, None).await;
    assert_eq!(website_ok.status(), StatusCode::OK);
    let website_body = read_json(website_ok).await;
    assert_eq!(website_body["authenticated"], false);

    db.cleanup().await;
}

async fn website_call(
    app: &Router,
    method: Method,
    uri: &str,
    session: Option<&str>,
    csrf: Option<&str>,
    origin: Option<&str>,
    body: Option<Value>,
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(session) = session {
        builder = builder.header(header::COOKIE, session);
    }
    if let Some(csrf) = csrf {
        builder = builder.header("x-csrf-token", csrf);
    }
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    let bytes = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            serde_json::to_vec(&value).unwrap()
        }
        None => Vec::new(),
    };
    send(app, builder.body(Body::from(bytes)).unwrap()).await
}

#[tokio::test]
async fn website_token_management_docs_audit_and_validation() {
    let db = TestDb::new().await;
    let config = test_config(db.db_config.clone(), ServerMode::Full);
    let state = make_state(&db, config.clone());
    let app = build_website_app(state.clone());
    let password = "SitePass!123";
    let user = make_user_with_password(&db, "web", password).await;
    let (session, csrf) = website_login(&app, &user.username, password).await;

    // Docs route requires a website session.
    let docs_unauth = website_call(
        &app,
        Method::GET,
        "/api/docs/openapi.json",
        None,
        None,
        None,
        None,
    )
    .await;
    expect_error(docs_unauth, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED").await;
    let docs_bearer = send(
        &app,
        Request::builder()
            .method(Method::GET)
            .uri("/api/docs/openapi.json")
            .header(header::AUTHORIZATION, "Bearer tml_whatever")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(docs_bearer, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED").await;
    let docs = website_call(
        &app,
        Method::GET,
        "/api/docs/openapi.json",
        Some(&session),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(docs.status(), StatusCode::OK);
    assert_eq!(
        docs.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json"
    );
    let spec = read_json(docs).await;
    assert_eq!(spec["openapi"], "3.1.0");
    assert!(spec["paths"].get("/favorites").is_some());
    assert!(spec["paths"].get("/progress/batch").is_some());
    assert!(spec["components"]["securitySchemes"]["bearerAuth"].is_object());

    // Access status is off by default.
    let access = read_json(
        website_call(
            &app,
            Method::GET,
            "/api/user/api-access",
            Some(&session),
            None,
            None,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(access, json!({"enabled": false}));

    // Token creation requires Origin, CSRF and enabled access.
    let create_body = json!({"name": "site-token", "scopes": ["favorites:read", "profile:read"], "expires_in_days": 90});
    let no_origin = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        Some(&csrf),
        None,
        Some(create_body.clone()),
    )
    .await;
    expect_error(no_origin, StatusCode::FORBIDDEN, "ORIGIN_NOT_ALLOWED").await;
    let no_csrf = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        None,
        Some(FRONTEND_ORIGIN),
        Some(create_body.clone()),
    )
    .await;
    expect_error(no_csrf, StatusCode::FORBIDDEN, "CSRF_INVALID").await;
    let access_off = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        Some(create_body.clone()),
    )
    .await;
    expect_error(access_off, StatusCode::FORBIDDEN, "API_ACCESS_DISABLED").await;

    enable_access(&db, &user).await;
    let created = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        Some(create_body),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created_body = read_json(created).await;
    assert_keys(&created_body, &["token", "token_meta"]);
    let raw_token = created_body["token"].as_str().unwrap().to_string();
    assert!(raw_token.starts_with("tml_"));
    assert_eq!(raw_token.len(), 47);
    let meta = &created_body["token_meta"];
    assert_keys(
        meta,
        &[
            "id",
            "name",
            "prefix",
            "scopes",
            "created_at",
            "expires_at",
            "last_used_at",
            "revoked_at",
            "status",
        ],
    );
    let token_id = meta["id"].as_str().unwrap().to_string();
    assert_eq!(meta["name"], "site-token");
    assert_eq!(meta["prefix"], &raw_token[..12]);
    assert_eq!(meta["scopes"], json!(["profile:read", "favorites:read"]));
    assert_eq!(meta["status"], "active");
    assert_eq!(meta["last_used_at"], Value::Null);
    assert_eq!(meta["revoked_at"], Value::Null);
    let created_at = parse_ts(&meta["created_at"]);
    let expires_at = parse_ts(&meta["expires_at"]);
    let days = (expires_at - created_at).num_days();
    assert!((89..=91).contains(&days), "expiry ~90 days, got {days}");

    // Only hash + prefix stored.
    let stored: (Vec<u8>, String) =
        sqlx::query_as("SELECT token_hash, display_prefix FROM api_tokens WHERE id = $1")
            .bind(Uuid::parse_str(&token_id).unwrap())
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(stored.0, hash_token(&raw_token));
    assert_eq!(stored.1, raw_token[..12]);

    // The new token works on the external API and updates last_used_at.
    let external_app = build_external_app(state.clone());
    let me = json_call(
        &external_app,
        Method::GET,
        "/api/v1/me",
        Some(&raw_token),
        None,
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    let me_body = read_json(me).await;
    assert_eq!(me_body["user"]["username"], user.username);

    let listed = website_call(
        &app,
        Method::GET,
        "/api/user/tokens",
        Some(&session),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed_bytes = to_bytes(listed.into_body(), 1024 * 1024).await.unwrap();
    let listed_text = String::from_utf8(listed_bytes.to_vec()).unwrap();
    assert!(
        !listed_text.contains(&raw_token),
        "list never shows full token"
    );
    let listed_body: Value = serde_json::from_slice(&listed_bytes).unwrap();
    let listed_meta = listed_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == token_id)
        .unwrap();
    assert!(listed_meta["last_used_at"].is_string());
    assert_keys(
        listed_meta,
        &[
            "id",
            "name",
            "prefix",
            "scopes",
            "created_at",
            "expires_at",
            "last_used_at",
            "revoked_at",
            "status",
        ],
    );

    // Validation failures.
    for bad in [
        json!({"name": "x", "expires_in_days": 31}),
        json!({"name": "x", "expires_in_days": 0}),
        json!({"name": "x"}),
        json!({"name": "x", "expires_in_days": 30, "scopes": ["bogus"]}),
        json!({"name": "x", "expires_in_days": 30, "scopes": []}),
        json!({"name": "x", "expires_in_days": 30, "scopes": "profile:read"}),
        json!({"name": "x".repeat(51), "expires_in_days": 30}),
        json!({"name": "x", "expires_in_days": 30, "extra": 1}),
        json!({"expires_in_days": 30}),
    ] {
        expect_error(
            website_call(
                &app,
                Method::POST,
                "/api/user/tokens",
                Some(&session),
                Some(&csrf),
                Some(FRONTEND_ORIGIN),
                Some(bad),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
        )
        .await;
    }

    // Omitted scopes default to read-only, and expiry accepts 365.
    let defaults = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        Some(json!({"name": "defaults", "expires_in_days": 365})),
    )
    .await;
    assert_eq!(defaults.status(), StatusCode::CREATED);
    let defaults_body = read_json(defaults).await;
    assert_eq!(
        defaults_body["token_meta"]["scopes"],
        json!([
            "profile:read",
            "favorites:read",
            "categories:read",
            "progress:read"
        ])
    );
    let defaults_token = defaults_body["token"].as_str().unwrap().to_string();

    // Five active tokens max.
    for index in 0..3 {
        let extra = website_call(
            &app,
            Method::POST,
            "/api/user/tokens",
            Some(&session),
            Some(&csrf),
            Some(FRONTEND_ORIGIN),
            Some(json!({"name": format!("extra-{index}"), "expires_in_days": 30})),
        )
        .await;
        assert_eq!(extra.status(), StatusCode::CREATED);
    }
    let over = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        Some(json!({"name": "sixth", "expires_in_days": 30})),
    )
    .await;
    expect_error(over, StatusCode::CONFLICT, "TOKEN_LIMIT_REACHED").await;

    // Rename.
    let renamed = website_call(
        &app,
        Method::PATCH,
        &format!("/api/user/tokens/{token_id}"),
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        Some(json!({"name": "renamed"})),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_eq!(read_json(renamed).await["name"], "renamed");
    for missing in [Uuid::new_v4().to_string(), "not-a-uuid".to_string()] {
        expect_error(
            website_call(
                &app,
                Method::PATCH,
                &format!("/api/user/tokens/{missing}"),
                Some(&session),
                Some(&csrf),
                Some(FRONTEND_ORIGIN),
                Some(json!({"name": "x"})),
            )
            .await,
            StatusCode::NOT_FOUND,
            "TOKEN_NOT_FOUND",
        )
        .await;
    }

    // Revoke: immediate effect and idempotent.
    let revoked = website_call(
        &app,
        Method::DELETE,
        &format!("/api/user/tokens/{token_id}"),
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        None,
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
    let revoked_again = website_call(
        &app,
        Method::DELETE,
        &format!("/api/user/tokens/{token_id}"),
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        None,
    )
    .await;
    assert_eq!(revoked_again.status(), StatusCode::NO_CONTENT);
    let revoked_external = json_call(
        &external_app,
        Method::GET,
        "/api/v1/me",
        Some(&raw_token),
        None,
    )
    .await;
    expect_error(revoked_external, StatusCode::UNAUTHORIZED, "TOKEN_REVOKED").await;
    expect_error(
        website_call(
            &app,
            Method::PATCH,
            &format!("/api/user/tokens/{token_id}"),
            Some(&session),
            Some(&csrf),
            Some(FRONTEND_ORIGIN),
            Some(json!({"name": "x"})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "TOKEN_NOT_FOUND",
    )
    .await;
    let missing_route = format!("/api/user/tokens/{}", Uuid::new_v4());
    expect_error(
        website_call(
            &app,
            Method::DELETE,
            &missing_route,
            Some(&session),
            Some(&csrf),
            Some(FRONTEND_ORIGIN),
            None,
        )
        .await,
        StatusCode::NOT_FOUND,
        "TOKEN_NOT_FOUND",
    )
    .await;
    let after_revoke = read_json(
        website_call(
            &app,
            Method::GET,
            "/api/user/tokens",
            Some(&session),
            None,
            None,
            None,
        )
        .await,
    )
    .await;
    let revoked_meta = after_revoke["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == token_id)
        .unwrap();
    assert_eq!(revoked_meta["status"], "revoked");
    assert!(revoked_meta["revoked_at"].is_string());

    // Audit entries for every token mutation, with no secrets.
    let audit_rows: Vec<(String, String, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT action, actor_type, actor_user_id, metadata::text FROM audit_logs WHERE target_user_id = $1 ORDER BY id",
    )
    .bind(user.id)
    .fetch_all(&db.pool)
    .await
    .unwrap();
    for action in [
        "user.token.create",
        "user.token.rename",
        "user.token.revoke",
    ] {
        assert!(
            audit_rows
                .iter()
                .any(|(row_action, _, _, _)| row_action == action),
            "missing audit {action}"
        );
    }
    for (action, actor_type, actor_id, metadata) in &audit_rows {
        if action.starts_with("user.token.") {
            assert_eq!(actor_type, "user");
            assert_eq!(*actor_id, Some(user.id));
            assert!(!metadata.contains(&raw_token));
            assert!(!metadata.contains(&defaults_token));
            assert!(!metadata.contains("tml_"));
        }
    }

    // PUBLIC_API_ENABLED=false blocks website token creation.
    let mut disabled_config = config.clone();
    disabled_config.public_api_enabled = false;
    let disabled_state = make_state(&db, disabled_config);
    let disabled_app = build_website_app(disabled_state);
    expect_error(
        website_call(
            &disabled_app,
            Method::POST,
            "/api/user/tokens",
            Some(&session),
            Some(&csrf),
            Some(FRONTEND_ORIGIN),
            Some(json!({"name": "disabled-mode", "expires_in_days": 30})),
        )
        .await,
        StatusCode::FORBIDDEN,
        "PUBLIC_API_DISABLED",
    )
    .await;

    // Website token routes never accept bearer tokens.
    let bearer_website = send(
        &app,
        api_builder(Method::GET, "/api/user/tokens", Some(&defaults_token))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    expect_error(bearer_website, StatusCode::UNAUTHORIZED, "AUTH_REQUIRED").await;

    // Forced password change blocks non-auth endpoints, including docs/tokens.
    sqlx::query("UPDATE users SET must_change_password = true WHERE id = $1")
        .bind(user.id)
        .execute(&db.pool)
        .await
        .unwrap();
    for (method, uri) in [
        (Method::GET, "/api/docs/openapi.json".to_string()),
        (Method::GET, "/api/user/api-access".to_string()),
        (Method::GET, "/api/user/tokens".to_string()),
    ] {
        expect_error(
            website_call(&app, method, &uri, Some(&session), None, None, None).await,
            StatusCode::FORBIDDEN,
            "PASSWORD_CHANGE_REQUIRED",
        )
        .await;
    }

    db.cleanup().await;
}

#[tokio::test]
async fn real_build_router_mounts_external_api_website_tokens_and_modes() {
    let db = TestDb::new().await;
    let config = test_config(db.db_config.clone(), ServerMode::Full);
    let state = make_state(&db, config.clone());
    let app = tosmerl_server::router::build_router(state.clone());
    let (user, token) = api_user(&db, "real", Some(ALL_SCOPES)).await;

    // /api/v1 is mounted in full mode with auth.
    expect_error(
        json_call(&app, Method::GET, "/api/v1/server", None, None).await,
        StatusCode::UNAUTHORIZED,
        "TOKEN_MISSING",
    )
    .await;
    let server =
        read_json(json_call(&app, Method::GET, "/api/v1/server", Some(&token.raw), None).await)
            .await;
    assert_eq!(server["mode"], "full");
    assert_eq!(server["features"]["website"], true);
    assert_eq!(server["features"]["external_api"], true);

    // Outer 64 KiB limit applies to normal external endpoints...
    let big = format!(r#"{{"name":"big","pad":"{}"}}"#, "p".repeat(70 * 1024));
    let oversized = send(
        &app,
        api_builder(Method::POST, "/api/v1/categories", Some(&token.raw))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(big))
            .unwrap(),
    )
    .await;
    expect_error(
        oversized,
        StatusCode::PAYLOAD_TOO_LARGE,
        "PAYLOAD_TOO_LARGE",
    )
    .await;

    // ...while the batch route overrides it to 256 KiB through the real router.
    let base = ms_floor(now_micros() - ChronoDuration::seconds(20));
    let pad = "p".repeat(1200);
    let items: Vec<Value> = (0..60)
        .map(|index| {
            json!({
                "title_ref": format!("simkl:{}", 7000 + index),
                "type": "movie",
                "position_seconds": 1,
                "client_updated_at": rfc(base),
                "pad": pad
            })
        })
        .collect();
    let body = json!({"items": items});
    assert!(serde_json::to_vec(&body).unwrap().len() > 64 * 1024);
    let batch = json_call(
        &app,
        Method::POST,
        "/api/v1/progress/batch",
        Some(&token.raw),
        Some(body),
    )
    .await;
    assert_eq!(batch.status(), StatusCode::OK);
    let batch_body = read_json(batch).await;
    assert_eq!(batch_body["summary"]["total"], 60);
    assert_eq!(batch_body["summary"]["invalid"], 60);

    // Website docs and token routes are mounted under /api with session auth.
    expect_error(
        json_call(&app, Method::GET, "/api/docs/openapi.json", None, None).await,
        StatusCode::UNAUTHORIZED,
        "AUTH_REQUIRED",
    )
    .await;
    let csrf = json_call(&app, Method::GET, "/api/auth/csrf", None, None).await;
    assert_eq!(csrf.status(), StatusCode::OK);

    // Website session + CSRF can create a token via the real router.
    let password = "RealPass!123";
    let web_user = make_user_with_password(&db, "realweb", password).await;
    enable_access(&db, &web_user).await;
    let (session, csrf) = website_login(&app, &web_user.username, password).await;
    let created = website_call(
        &app,
        Method::POST,
        "/api/user/tokens",
        Some(&session),
        Some(&csrf),
        Some(FRONTEND_ORIGIN),
        Some(json!({"name": "real-token", "expires_in_days": 30})),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created_body = read_json(created).await;
    let web_token = created_body["token"].as_str().unwrap().to_string();
    let me = json_call(&app, Method::GET, "/api/v1/me", Some(&web_token), None).await;
    assert_eq!(me.status(), StatusCode::OK);
    let _ = user;

    // Sync-only mode through the real router: /api/v1 works, website is absent.
    let sync_state = make_state(&db, test_config(db.db_config.clone(), ServerMode::SyncOnly));
    let sync_app = tosmerl_server::router::build_router(sync_state);
    let sync_server = read_json(
        json_call(
            &sync_app,
            Method::GET,
            "/api/v1/server",
            Some(&token.raw),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(sync_server["mode"], "sync-only");
    assert_eq!(sync_server["features"]["website"], false);
    assert_eq!(sync_server["features"]["external_api"], true);
    assert_eq!(
        json_call(&sync_app, Method::GET, "/api/v1/server", None, None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        json_call(&sync_app, Method::GET, "/api/auth/session", None, None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    // Full mode with PUBLIC_API_ENABLED=false removes /api/v1 entirely.
    let mut disabled_config = config;
    disabled_config.public_api_enabled = false;
    let disabled_app = tosmerl_server::router::build_router(make_state(&db, disabled_config));
    assert_eq!(
        json_call(
            &disabled_app,
            Method::GET,
            "/api/v1/server",
            Some(&token.raw),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        json_call(&disabled_app, Method::GET, "/api/auth/session", None, None)
            .await
            .status(),
        StatusCode::OK
    );

    db.cleanup().await;
}
