use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

use tosmerl_server::{
    accounts::{self, AccountsError},
    config::{self, AppEnv, Config, DbConfig, LoginLimits, SecretString, ServerMode},
    crypto::{hash_token, sha256_bytes},
    db,
    router::build_router,
    state::AppState,
};

const FRONTEND_ORIGIN: &str = "http://localhost:5173";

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
        let schema = format!("tosmerl_test_{}", Uuid::new_v4().simple());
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
        frontend_url: Some(FRONTEND_ORIGIN.to_string()),
        frontend_dist: None,
        provider_data_url: None,
        simkl: None,
        admin_user: None,
        admin_password: None,
        cors_origins: Vec::new(),
        api_read_limit_per_minute: 60,
        api_write_limit_per_minute: 20,
        api_failed_auth_limit_per_minute: 20,
        trusted_proxies: Vec::new(),
        login_limits: Some(LoginLimits {
            max_failed_attempts: 100,
            window_seconds: 900,
        }),
        cookie_secure: false,
        cookie_same_site: config::CookieSameSite::Lax,
        hsts: false,
    }
}

fn test_app(db: &TestDb, config: Config) -> Router {
    let state = AppState::new(config, db.pool.clone()).expect("build state");
    build_router(state)
}

fn request(
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        builder = builder.header(header::ORIGIN, origin);
    }
    if let Some(csrf) = csrf {
        builder = builder.header("x-csrf-token", csrf);
    }
    let body = if let Some(body) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(serde_json::to_vec(&body).unwrap())
    } else {
        Body::empty()
    };
    builder.body(body).unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> axum::response::Response {
    app.clone().oneshot(request).await.unwrap()
}

async fn json_body(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn text_body(response: axum::response::Response) -> String {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn cookie_token(response: &axum::response::Response, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for value in response.headers().get_all(header::SET_COOKIE).iter() {
        let text = value.to_str().ok()?;
        if let Some(rest) = text.strip_prefix(&prefix) {
            let token = rest.split(';').next().unwrap_or("").to_string();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    None
}

fn unique_username(prefix: &str) -> String {
    let short = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &short[..8])
}

async fn make_preauth(app: &Router) -> (String, String) {
    let response = send(
        app,
        request(Method::GET, "/api/auth/csrf", None, None, None, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie_token(&response, "tosmerl_preauth").expect("pre-auth cookie");
    let body = json_body(response).await;
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    (cookie, csrf)
}

async fn login_success(app: &Router, username: &str, password: &str) -> (String, String) {
    let (preauth, csrf) = make_preauth(app).await;
    let cookie = format!("tosmerl_preauth={preauth}");
    let response = send(
        app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&cookie),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "login should succeed");
    let session = cookie_token(&response, "tosmerl_session").expect("session cookie");
    let body = json_body(response).await;
    let session_csrf = body["csrf_token"].as_str().unwrap().to_string();
    (session, session_csrf)
}

#[tokio::test]
async fn website_auth_login_csrf_origin_settings_logout_and_password_flow() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full));

    let username = unique_username("user");
    let password = "Passw0rd!test";
    let created = accounts::create_user(&db.pool, "test", &username, Some(password))
        .await
        .expect("create test user");
    assert!(created.password_set);

    // Every user gets one Default category.
    let default_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM favorite_categories WHERE user_id = $1 AND is_default AND name = 'Default'",
    )
    .bind(created.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(default_count, 1);

    // CSRF endpoint creates a pre-auth session and a pre-auth cookie.
    let (preauth, csrf) = make_preauth(&app).await;
    let preauth_cookie = format!("tosmerl_preauth={preauth}");

    // Login requires exact Origin.
    let no_origin = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            None,
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(no_origin.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(no_origin).await["error"]["code"],
        "ORIGIN_NOT_ALLOWED"
    );

    let bad_origin = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            Some("http://evil.example"),
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(bad_origin).await["error"]["code"],
        "ORIGIN_NOT_ALLOWED"
    );

    // Missing CSRF and wrong password are rejected.
    let no_csrf = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            Some(FRONTEND_ORIGIN),
            None,
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(no_csrf).await["error"]["code"], "CSRF_INVALID");

    let wrong_password = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({"username": username, "password": "wrong-password"})),
        ),
    )
    .await;
    assert_eq!(wrong_password.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(wrong_password).await["error"]["code"],
        "AUTH_INVALID_LOGIN"
    );

    // Successful login consumes pre-auth and sets the session cookie.
    let login = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);
    let session = cookie_token(&login, "tosmerl_session").expect("session cookie");
    let login_body = json_body(login).await;
    let session_csrf = login_body["csrf_token"].as_str().unwrap().to_string();
    assert_eq!(login_body["user"]["username"], username);
    assert_eq!(login_body["user"]["api_access_enabled"], false);
    assert_eq!(login_body["must_change_password"], false);
    assert!(login_body.get("session_token").is_none());
    let session_cookie = format!("tosmerl_session={session}");

    // The pre-auth token was consumed.
    let replay = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(replay).await["error"]["code"], "CSRF_INVALID");

    // Session endpoint public response with cookie.
    let session_status = send(
        &app,
        request(
            Method::GET,
            "/api/auth/session",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(session_status.status(), StatusCode::OK);
    let session_body = json_body(session_status).await;
    assert_eq!(session_body["authenticated"], true);
    assert_eq!(session_body["user"]["username"], username);
    assert_eq!(session_body["user"]["api_access_enabled"], false);

    let me = send(
        &app,
        request(
            Method::GET,
            "/api/auth/me",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    let me_body = json_body(me).await;
    assert_eq!(me_body["user"]["api_access_enabled"], false);
    assert_eq!(me_body["api_access_enabled"], false);

    sqlx::query("UPDATE users SET api_access_enabled = true WHERE id = $1")
        .bind(created.id)
        .execute(&db.pool)
        .await
        .unwrap();
    let me_enabled = send(
        &app,
        request(
            Method::GET,
            "/api/auth/me",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(me_enabled.status(), StatusCode::OK);
    assert_eq!(
        json_body(me_enabled).await["user"]["api_access_enabled"],
        true
    );

    // Protected endpoints require a session, and unsafe ones require CSRF.
    let unauthorized = send(
        &app,
        request(Method::GET, "/api/user/settings", None, None, None, None),
    )
    .await;
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(unauthorized).await["error"]["code"],
        "AUTH_REQUIRED"
    );

    let settings = send(
        &app,
        request(
            Method::GET,
            "/api/user/settings",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(settings.status(), StatusCode::OK);
    assert_eq!(json_body(settings).await["locale"], "en");

    let no_csrf_patch = send(
        &app,
        request(
            Method::PATCH,
            "/api/user/settings",
            Some(&session_cookie),
            Some(FRONTEND_ORIGIN),
            None,
            Some(json!({"locale": "km"})),
        ),
    )
    .await;
    assert_eq!(no_csrf_patch.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(no_csrf_patch).await["error"]["code"],
        "CSRF_INVALID"
    );

    let patch = send(
        &app,
        request(
            Method::PATCH,
            "/api/user/settings",
            Some(&session_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&session_csrf),
            Some(json!({"locale": "km", "theme": "latte"})),
        ),
    )
    .await;
    assert_eq!(patch.status(), StatusCode::OK);
    let patch_body = json_body(patch).await;
    assert_eq!(patch_body["locale"], "km");
    assert_eq!(patch_body["theme"], "latte");

    // CORS preflight from the exact frontend origin.
    let preflight = send(
        &app,
        Request::builder()
            .method(Method::OPTIONS)
            .uri("/api/auth/login")
            .header(header::ORIGIN, FRONTEND_ORIGIN)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        preflight
            .headers()
            .get("access-control-allow-origin")
            .unwrap()
            .to_str()
            .unwrap(),
        FRONTEND_ORIGIN
    );
    assert_eq!(
        preflight
            .headers()
            .get("access-control-allow-credentials")
            .unwrap()
            .to_str()
            .unwrap(),
        "true"
    );

    // Wrong current password is rejected.
    let wrong_current = send(
        &app,
        request(
            Method::PUT,
            "/api/user/password",
            Some(&session_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&session_csrf),
            Some(
                json!({"current_password": "not-the-password", "new_password": "NewPassw0rd!test"}),
            ),
        ),
    )
    .await;
    assert_eq!(wrong_current.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(wrong_current).await["error"]["code"],
        "CURRENT_PASSWORD_INCORRECT"
    );

    // Password change rotates sessions and invalidates the old cookie.
    let change = send(
        &app,
        request(
            Method::PUT,
            "/api/user/password",
            Some(&session_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&session_csrf),
            Some(json!({"current_password": password, "new_password": "NewPassw0rd!test"})),
        ),
    )
    .await;
    assert_eq!(change.status(), StatusCode::OK);
    let new_session = cookie_token(&change, "tosmerl_session").expect("rotated session");
    let change_body = json_body(change).await;
    let new_csrf = change_body["csrf_token"].as_str().unwrap().to_string();
    let new_session_cookie = format!("tosmerl_session={new_session}");

    let old_session = send(
        &app,
        request(
            Method::GET,
            "/api/user/settings",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(old_session.status(), StatusCode::UNAUTHORIZED);

    let new_session_settings = send(
        &app,
        request(
            Method::GET,
            "/api/user/settings",
            Some(&new_session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(new_session_settings.status(), StatusCode::OK);
    assert_eq!(json_body(new_session_settings).await["locale"], "km");

    // Old password no longer logs in; new password does.
    let (preauth2, csrf2) = make_preauth(&app).await;
    let pre2 = format!("tosmerl_preauth={preauth2}");
    let old_login = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&pre2),
            Some(FRONTEND_ORIGIN),
            Some(&csrf2),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(old_login.status(), StatusCode::UNAUTHORIZED);

    let new_login = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&pre2),
            Some(FRONTEND_ORIGIN),
            Some(&csrf2),
            Some(json!({"username": username, "password": "NewPassw0rd!test"})),
        ),
    )
    .await;
    assert_eq!(new_login.status(), StatusCode::OK);
    let final_session_cookie = format!(
        "tosmerl_session={}",
        cookie_token(&new_login, "tosmerl_session").expect("new login session")
    );
    let final_csrf = json_body(new_login).await["csrf_token"]
        .as_str()
        .unwrap()
        .to_string();

    // Logout requires CSRF and clears the session cookie.
    let logout_no_csrf = send(
        &app,
        request(
            Method::POST,
            "/api/auth/logout",
            Some(&final_session_cookie),
            Some(FRONTEND_ORIGIN),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(logout_no_csrf.status(), StatusCode::FORBIDDEN);

    let logout = send(
        &app,
        request(
            Method::POST,
            "/api/auth/logout",
            Some(&final_session_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&final_csrf),
            None,
        ),
    )
    .await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    assert!(cookie_token(&logout, "tosmerl_session").is_none());
    assert!(logout
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .any(|v| v.to_str().unwrap().contains("Max-Age=0")));

    let after_logout = send(
        &app,
        request(
            Method::GET,
            "/api/auth/session",
            Some(&final_session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(json_body(after_logout).await["authenticated"], false);
    let _ = new_csrf;

    db.cleanup().await;
}

fn header_request(
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let body = if let Some(body) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(serde_json::to_vec(&body).unwrap())
    } else {
        Body::empty()
    };
    builder.body(body).unwrap()
}

#[tokio::test]
async fn cross_origin_login_and_session_work_with_header_tokens_without_cookies() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full));
    let username = unique_username("mobile");
    let password = "MobilePass!123";
    accounts::create_user(&db.pool, "test", &username, Some(password))
        .await
        .expect("create test user");

    // Cross-site request (Origin host differs from API Host) returns tokens in
    // the body so clients can survive third-party cookie blocking.
    let csrf_response = send(
        &app,
        header_request(
            Method::GET,
            "/api/auth/csrf?flow=login",
            &[("origin", FRONTEND_ORIGIN), ("host", "api.example.com")],
            None,
        ),
    )
    .await;
    assert_eq!(csrf_response.status(), StatusCode::OK);
    let csrf_body = json_body(csrf_response).await;
    let csrf = csrf_body["csrf_token"].as_str().unwrap().to_string();
    let preauth_token = csrf_body["preauth_token"]
        .as_str()
        .expect("preauth token body")
        .to_string();

    let login = send(
        &app,
        header_request(
            Method::POST,
            "/api/auth/login",
            &[
                ("origin", FRONTEND_ORIGIN),
                ("host", "api.example.com"),
                ("x-preauth-token", preauth_token.as_str()),
                ("x-csrf-token", csrf.as_str()),
            ],
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);
    let login_body = json_body(login).await;
    let session_token = login_body["session_token"]
        .as_str()
        .expect("session token for cross-origin login")
        .to_string();
    let session_csrf = login_body["csrf_token"].as_str().unwrap().to_string();

    let session = send(
        &app,
        header_request(
            Method::GET,
            "/api/auth/session",
            &[
                ("origin", FRONTEND_ORIGIN),
                ("host", "api.example.com"),
                ("x-session-token", session_token.as_str()),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(session.status(), StatusCode::OK);
    let session_body = json_body(session).await;
    assert_eq!(session_body["authenticated"], true);
    assert_eq!(session_body["user"]["username"], username);

    let me = send(
        &app,
        header_request(
            Method::GET,
            "/api/auth/me",
            &[
                ("origin", FRONTEND_ORIGIN),
                ("host", "api.example.com"),
                ("x-session-token", session_token.as_str()),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    assert_eq!(json_body(me).await["user"]["username"], username);

    let settings = send(
        &app,
        header_request(
            Method::PATCH,
            "/api/user/settings",
            &[
                ("origin", FRONTEND_ORIGIN),
                ("host", "api.example.com"),
                ("x-session-token", session_token.as_str()),
                ("x-csrf-token", session_csrf.as_str()),
            ],
            Some(json!({"locale": "en"})),
        ),
    )
    .await;
    assert_eq!(settings.status(), StatusCode::OK);

    let logout = send(
        &app,
        header_request(
            Method::POST,
            "/api/auth/logout",
            &[
                ("origin", FRONTEND_ORIGIN),
                ("host", "api.example.com"),
                ("x-session-token", session_token.as_str()),
                ("x-csrf-token", session_csrf.as_str()),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);

    let after_logout = send(
        &app,
        header_request(
            Method::GET,
            "/api/auth/session",
            &[
                ("origin", FRONTEND_ORIGIN),
                ("host", "api.example.com"),
                ("x-session-token", session_token.as_str()),
            ],
            None,
        ),
    )
    .await;
    assert_eq!(json_body(after_logout).await["authenticated"], false);

    db.cleanup().await;
}

#[tokio::test]
async fn forced_password_change_blocks_non_auth_endpoints() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full));
    let username = unique_username("forced");
    let password = "ForcedPass!123";
    let created = accounts::create_user(&db.pool, "test", &username, Some(password))
        .await
        .unwrap();
    sqlx::query("UPDATE users SET must_change_password = true WHERE id = $1")
        .bind(created.id)
        .execute(&db.pool)
        .await
        .unwrap();

    let (session, csrf) = login_success(&app, &username, password).await;

    let settings = send(
        &app,
        request(
            Method::GET,
            "/api/user/settings",
            Some(&format!("tosmerl_session={session}")),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(settings.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(settings).await["error"]["code"],
        "PASSWORD_CHANGE_REQUIRED"
    );

    let me = send(
        &app,
        request(
            Method::GET,
            "/api/auth/me",
            Some(&format!("tosmerl_session={session}")),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    assert_eq!(json_body(me).await["must_change_password"], true);

    let changed = send(
        &app,
        request(
            Method::PUT,
            "/api/user/password",
            Some(&format!("tosmerl_session={session}")),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({
                "current_password": password,
                "new_password": "NewForcedPass!123"
            })),
        ),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let new_session = cookie_token(&changed, "tosmerl_session").unwrap();
    let changed_body = json_body(changed).await;
    assert!(changed_body["csrf_token"].is_string());

    let settings_after = send(
        &app,
        request(
            Method::GET,
            "/api/user/settings",
            Some(&format!("tosmerl_session={new_session}")),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(settings_after.status(), StatusCode::OK);
    db.cleanup().await;
}

#[tokio::test]
async fn login_rate_limit_per_ip_and_username() {
    let db = TestDb::new().await;
    let mut cfg = test_config(db.db_config.clone(), ServerMode::Full);
    cfg.login_limits = Some(LoginLimits {
        max_failed_attempts: 2,
        window_seconds: 900,
    });
    let app = test_app(&db, cfg);
    let username = unique_username("limit");
    accounts::create_user(&db.pool, "test", &username, Some("RateLimitPass!1"))
        .await
        .unwrap();

    let (preauth, csrf) = make_preauth(&app).await;
    let cookie = format!("tosmerl_preauth={preauth}");
    for _ in 0..2 {
        let response = send(
            &app,
            request(
                Method::POST,
                "/api/auth/login",
                Some(&cookie),
                Some(FRONTEND_ORIGIN),
                Some(&csrf),
                Some(json!({"username": username, "password": "wrong"})),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let limited = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&cookie),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({"username": username, "password": "RateLimitPass!1"})),
        ),
    )
    .await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers().get(header::RETRY_AFTER).is_some());
    assert_eq!(json_body(limited).await["error"]["code"], "RATE_LIMITED");
    db.cleanup().await;
}

#[tokio::test]
async fn admin_bootstrap_last_admin_category_cap_and_provider_seed() {
    let db = TestDb::new().await;
    let mut cfg = test_config(db.db_config.clone(), ServerMode::Full);
    cfg.admin_user = Some("admin".to_string());
    cfg.admin_password = Some(SecretString::new("AdminPass!123"));

    let created = db::ensure_bootstrap_admin(&db.pool, &cfg)
        .await
        .expect("bootstrap admin");
    assert!(created.is_some());
    let admin_id = created.unwrap();
    let row: (String, bool, bool) = sqlx::query_as(
        "SELECT role, must_change_password, api_access_enabled FROM users WHERE id = $1",
    )
    .bind(admin_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(row, ("admin".to_string(), false, false));

    let defaults: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM favorite_categories WHERE user_id = $1 AND is_default",
    )
    .bind(admin_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(defaults, 1);

    // Never overwrites an existing admin.
    let second = db::ensure_bootstrap_admin(&db.pool, &cfg)
        .await
        .expect("second ensure is a no-op");
    assert!(second.is_none());

    // Last active admin cannot be disabled or deleted, via service or SQL.
    let disable_result = accounts::disable_user(&db.pool, "test", "admin").await;
    assert!(matches!(
        disable_result,
        Err(AccountsError::LastAdminProtected(_))
    ));
    let direct = sqlx::query("UPDATE users SET disabled_at = clock_timestamp() WHERE id = $1")
        .bind(admin_id)
        .execute(&db.pool)
        .await;
    assert!(direct.is_err());
    let delete_direct = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(admin_id)
        .execute(&db.pool)
        .await;
    assert!(delete_direct.is_err());

    // Default category is immutable; custom categories cap at 100 total.
    let rename_default = sqlx::query(
        "UPDATE favorite_categories SET name = 'Renamed' WHERE user_id = $1 AND is_default",
    )
    .bind(admin_id)
    .execute(&db.pool)
    .await;
    assert!(rename_default.is_err());
    let delete_default =
        sqlx::query("DELETE FROM favorite_categories WHERE user_id = $1 AND is_default")
            .bind(admin_id)
            .execute(&db.pool)
            .await;
    assert!(delete_default.is_err());

    for index in 0..99 {
        sqlx::query(
            "INSERT INTO favorite_categories (user_id, name, sort_order) VALUES ($1, $2, $3)",
        )
        .bind(admin_id)
        .bind(format!("cat_{index}"))
        .bind(index + 1)
        .execute(&db.pool)
        .await
        .expect("insert custom category under cap");
    }
    let over_cap = sqlx::query(
        "INSERT INTO favorite_categories (user_id, name, sort_order) VALUES ($1, 'cat_over', 100)",
    )
    .bind(admin_id)
    .execute(&db.pool)
    .await;
    assert!(over_cap.is_err());

    // Provider seeds: frameXTV, AniSrc, VidSrc and SuperEmbed enabled; others disabled.
    let providers: Vec<(String, bool, i32, Option<String>)> = sqlx::query_as(
        "SELECT id, enabled, priority, rights_source FROM providers ORDER BY priority",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(providers[0].0, "framextv");
    assert!(providers[0].1);
    assert_eq!(providers[0].2, 10);
    assert!(providers[0]
        .3
        .as_deref()
        .unwrap()
        .contains("https://framextv.app/api"));
    assert_eq!(providers[1].0, "anisrc");
    assert!(providers[1].1);
    assert_eq!(providers[1].2, 11);
    assert!(providers[1]
        .3
        .as_deref()
        .unwrap()
        .contains("https://anisrc.ru/docs"));
    assert_eq!(providers[2].0, "vidsrc");
    assert!(providers[2].1);
    assert_eq!(providers[2].2, 15);
    assert!(providers[2]
        .3
        .as_deref()
        .unwrap()
        .contains("https://vidsrc.to"));
    assert_eq!(providers[3].0, "superembed");
    assert!(providers[3].1);
    assert_eq!(providers[3].2, 16);
    assert!(providers[3]
        .3
        .as_deref()
        .unwrap()
        .contains("https://www.superembed.stream"));
    assert!(providers[4..].iter().all(|(_, enabled, _, _)| !enabled));

    // Audit bootstrap record exists.
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'system.admin_bootstrap' AND actor_type = 'system'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(audit_count, 1);

    db.cleanup().await;
}

#[tokio::test]
async fn token_lifecycle_limits_and_audit_redaction() {
    let db = TestDb::new().await;
    let username = unique_username("tok");
    let created = accounts::create_user(&db.pool, "test", &username, Some("TokenPass!123"))
        .await
        .unwrap();
    assert!(accounts::create_user(&db.pool, "test", &username, None)
        .await
        .is_err());

    let no_access =
        accounts::create_token(&db.pool, "test", &username, "first", None, 30, true).await;
    assert!(matches!(
        no_access,
        Err(AccountsError::ApiAccessDisabled(_))
    ));

    accounts::set_api_access(&db.pool, "test", &username, true)
        .await
        .unwrap();

    let public_disabled =
        accounts::create_token(&db.pool, "test", &username, "disabled", None, 30, false).await;
    assert!(matches!(
        public_disabled,
        Err(AccountsError::PublicApiDisabled)
    ));

    let mut token_ids = Vec::new();
    let mut first_token = String::new();
    for index in 0..5 {
        let token = accounts::create_token(
            &db.pool,
            "test",
            &username,
            &format!("token-{index}"),
            None,
            30,
            true,
        )
        .await
        .expect("create active token");
        assert!(token.token.starts_with("tml_"));
        assert_eq!(token.token.len(), 47);
        assert_eq!(token.meta.prefix, token.token[..12]);
        assert_eq!(
            token.meta.scopes,
            vec![
                "profile:read",
                "favorites:read",
                "categories:read",
                "progress:read"
            ]
        );
        let stored_hash: Vec<u8> =
            sqlx::query_scalar("SELECT token_hash FROM api_tokens WHERE id = $1")
                .bind(token.meta.id)
                .fetch_one(&db.pool)
                .await
                .unwrap();
        assert_eq!(stored_hash, hash_token(&token.token));
        assert_eq!(stored_hash, sha256_bytes(token.token.as_bytes()).to_vec());
        if index == 0 {
            first_token = token.token.clone();
        }
        token_ids.push(token.meta.id);
    }

    let over = accounts::create_token(&db.pool, "test", &username, "sixth", None, 30, true).await;
    assert!(matches!(over, Err(AccountsError::TokenLimitReached(_))));

    // Custom scopes are validated and persisted.
    accounts::revoke_token(&db.pool, "test", &token_ids[0].to_string())
        .await
        .unwrap();
    let custom = accounts::create_token(
        &db.pool,
        "test",
        &username,
        "scoped",
        Some("favorites:write,progress:read"),
        90,
        true,
    )
    .await
    .expect("new token after revoke");
    assert_eq!(custom.meta.scopes, vec!["favorites:write", "progress:read"]);

    let bad_scope = accounts::create_token(
        &db.pool,
        "test",
        &username,
        "bad-scope",
        Some("admin:write"),
        30,
        true,
    )
    .await;
    assert!(matches!(bad_scope, Err(AccountsError::InvalidScopes(_))));

    let listed = accounts::list_tokens(&db.pool, "test", &username)
        .await
        .unwrap();
    assert_eq!(listed.len(), 6);
    let revoked = listed
        .iter()
        .find(|token| token.id == token_ids[0])
        .unwrap();
    assert_eq!(revoked.status, "revoked");

    let revoke_again = accounts::revoke_token(&db.pool, "test", &token_ids[0].to_string())
        .await
        .expect("idempotent revoke");
    assert_eq!(revoke_again.status, "revoked");

    // Audit metadata must never contain the full token.
    let metadata: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(metadata::text, ''), '') FROM audit_logs WHERE action = 'cli.token.create'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(!metadata.contains(&first_token));
    assert!(!metadata.contains("tml_"));

    // Token create for a missing user is an error.
    let missing =
        accounts::create_token(&db.pool, "test", "nobody_here", "n", None, 30, true).await;
    assert!(matches!(missing, Err(AccountsError::UserNotFound(_))));

    let _ = created;
    db.cleanup().await;
}

#[tokio::test]
async fn sync_only_and_disabled_public_api_route_absence() {
    let db = TestDb::new().await;
    let sync_app = test_app(&db, test_config(db.db_config.clone(), ServerMode::SyncOnly));

    let health = send(
        &sync_app,
        request(Method::GET, "/health", None, None, None, None),
    )
    .await;
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(json_body(health).await["status"], "ok");

    let website = send(
        &sync_app,
        request(Method::GET, "/api/auth/session", None, None, None, None),
    )
    .await;
    assert_eq!(website.status(), StatusCode::NOT_FOUND);

    let login_page = send(
        &sync_app,
        request(Method::GET, "/login", None, None, None, None),
    )
    .await;
    assert_eq!(login_page.status(), StatusCode::NOT_FOUND);

    for path in [
        "/api/admin/users",
        "/api/admin/stats",
        "/api/admin/providers",
        "/api/admin/provider-mappings",
        "/api/admin/simkl/status",
        "/api/admin/audit-logs",
        "/api/admin/api-controls",
        "/api/providers/resolve",
        "/api/auth/login",
    ] {
        let response = send(
            &sync_app,
            request(Method::GET, path, None, None, None, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }

    let v1 = send(
        &sync_app,
        request(Method::GET, "/api/v1/server", None, None, None, None),
    )
    .await;
    // sync-only mounts the real external API; every endpoint requires a token.
    assert_eq!(v1.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(v1).await["error"]["code"], "TOKEN_MISSING");

    let mut full_cfg = test_config(db.db_config.clone(), ServerMode::Full);
    full_cfg.public_api_enabled = false;
    let full_app = test_app(&db, full_cfg);
    let disabled_v1 = send(
        &full_app,
        request(Method::GET, "/api/v1/server", None, None, None, None),
    )
    .await;
    assert_eq!(disabled_v1.status(), StatusCode::NOT_FOUND);

    let unknown_api = send(
        &full_app,
        request(Method::GET, "/api/nope", None, None, None, None),
    )
    .await;
    assert_eq!(unknown_api.status(), StatusCode::NOT_FOUND);
    assert_eq!(json_body(unknown_api).await["error"]["code"], "NOT_FOUND");

    let wrong_method = send(
        &full_app,
        request(
            Method::GET,
            "/api/auth/login",
            None,
            Some(FRONTEND_ORIGIN),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(wrong_method.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        json_body(wrong_method).await["error"]["code"],
        "METHOD_NOT_ALLOWED"
    );

    db.cleanup().await;
}

#[tokio::test]
async fn static_frontend_csp_nonce_and_spa_guards() {
    let db = TestDb::new().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        r#"<!doctype html><html><head><meta name="csp-nonce" content="__CSP_NONCE__"></head><body><script type="module" src="/assets/app.js"></script></body></html>"#,
    )
    .unwrap();
    std::fs::write(dir.path().join("assets/app.js"), "console.log('tosmerl')").unwrap();
    std::fs::write(
        dir.path().join("sw.js"),
        "self.addEventListener('install', () => {})",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("manifest.webmanifest"),
        r#"{"name":"TosMerl"}"#,
    )
    .unwrap();

    let mut cfg = test_config(db.db_config.clone(), ServerMode::Full);
    cfg.app_env = AppEnv::Production;
    cfg.frontend_dist = Some(std::fs::canonicalize(dir.path()).unwrap());
    let app = test_app(&db, cfg);

    let index = send(&app, request(Method::GET, "/", None, None, None, None)).await;
    assert_eq!(index.status(), StatusCode::OK);
    assert_eq!(
        index.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    assert_eq!(
        index.headers().get(header::X_FRAME_OPTIONS).unwrap(),
        "DENY"
    );
    assert!(index.headers().get("x-request-id").is_some());
    let csp = index
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(csp.contains("style-src 'self' 'nonce-"));
    assert!(csp.contains("worker-src 'self'"));
    assert!(csp.contains("manifest-src 'self'"));
    assert!(csp.contains("frame-src https://framextv.app"));
    assert!(csp.contains("font-src 'self'"));
    assert!(!csp.contains('*'));
    assert!(!csp.contains("unsafe-inline"));
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .unwrap()
        .split('\'')
        .next()
        .unwrap()
        .to_string();
    let html = text_body(index).await;
    assert!(html.contains(&format!("content=\"{nonce}\"")));

    let spa = send(
        &app,
        Request::builder()
            .method(Method::GET)
            .uri("/some/route")
            .header(header::ACCEPT, "text/html")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(spa.status(), StatusCode::OK);
    assert!(spa.headers().get("content-security-policy").is_some());

    let asset = send(
        &app,
        request(Method::GET, "/assets/app.js", None, None, None, None),
    )
    .await;
    assert_eq!(asset.status(), StatusCode::OK);
    assert_eq!(
        asset.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=31536000, immutable"
    );

    let service_worker = send(&app, request(Method::GET, "/sw.js", None, None, None, None)).await;
    assert_eq!(service_worker.status(), StatusCode::OK);
    assert_eq!(
        service_worker
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap(),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        service_worker.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-cache"
    );
    assert_eq!(
        service_worker
            .headers()
            .get("service-worker-allowed")
            .unwrap()
            .to_str()
            .unwrap(),
        "/"
    );

    let manifest = send(
        &app,
        request(Method::GET, "/manifest.webmanifest", None, None, None, None),
    )
    .await;
    assert_eq!(manifest.status(), StatusCode::OK);
    assert_eq!(
        manifest
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap(),
        "application/manifest+json"
    );
    assert_eq!(
        manifest.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-cache"
    );

    let missing_asset = send(
        &app,
        request(Method::GET, "/missing.js", None, None, None, None),
    )
    .await;
    assert_eq!(missing_asset.status(), StatusCode::NOT_FOUND);

    let dotfile = send(&app, request(Method::GET, "/.env", None, None, None, None)).await;
    assert_eq!(dotfile.status(), StatusCode::NOT_FOUND);

    let api_fallback = send(
        &app,
        request(Method::GET, "/api/not-real", None, None, None, None),
    )
    .await;
    assert_eq!(api_fallback.status(), StatusCode::NOT_FOUND);
    assert_eq!(json_body(api_fallback).await["error"]["code"], "NOT_FOUND");

    db.cleanup().await;
}

#[tokio::test]
async fn default_category_case_insensitive_and_reorder_rules() {
    let db = TestDb::new().await;
    let username = unique_username("cat");
    let created = accounts::create_user(&db.pool, "test", &username, None)
        .await
        .unwrap();
    let duplicate =
        sqlx::query("INSERT INTO favorite_categories (user_id, name) VALUES ($1, 'default')")
            .bind(created.id)
            .execute(&db.pool)
            .await;
    assert!(
        duplicate.is_err(),
        "case-insensitive default collision must fail"
    );

    let custom_id: Uuid = sqlx::query_scalar(
        "INSERT INTO favorite_categories (user_id, name) VALUES ($1, 'Watch Later') RETURNING id",
    )
    .bind(created.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let duplicate_case =
        sqlx::query("INSERT INTO favorite_categories (user_id, name) VALUES ($1, 'watch later')")
            .bind(created.id)
            .execute(&db.pool)
            .await;
    assert!(duplicate_case.is_err());

    // Custom category can be renamed/reordered; Default cannot be reordered.
    sqlx::query("UPDATE favorite_categories SET name = 'Later', sort_order = 5 WHERE id = $1")
        .bind(custom_id)
        .execute(&db.pool)
        .await
        .unwrap();
    let reorder_default = sqlx::query(
        "UPDATE favorite_categories SET sort_order = 9 WHERE user_id = $1 AND is_default",
    )
    .bind(created.id)
    .execute(&db.pool)
    .await;
    assert!(reorder_default.is_err());

    db.cleanup().await;
}

#[tokio::test]
async fn schema_tombstones_category_delete_and_readd_favorite() {
    let db = TestDb::new().await;
    let username = unique_username("tomb");
    let user = accounts::create_user(&db.pool, "test", &username, None)
        .await
        .unwrap();
    let title_id: Uuid = sqlx::query_scalar(
        "INSERT INTO titles (type, simkl_id, title) VALUES ('movie', 987654, 'Tombstone Test') RETURNING id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let default_category: Uuid =
        sqlx::query_scalar("SELECT id FROM favorite_categories WHERE user_id = $1 AND is_default")
            .bind(user.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();

    let favorite_id: Uuid = sqlx::query_scalar(
        "INSERT INTO favorites (user_id, title_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(user.id)
    .bind(title_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO favorite_category_items (user_id, favorite_id, category_id) VALUES ($1, $2, $3)",
    )
    .bind(user.id)
    .bind(favorite_id)
    .bind(default_category)
    .execute(&db.pool)
    .await
    .unwrap();
    let before: DateTime<Utc> =
        sqlx::query_scalar("SELECT updated_at FROM favorites WHERE id = $1")
            .bind(favorite_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();

    let custom_category: Uuid = sqlx::query_scalar(
        "INSERT INTO favorite_categories (user_id, name, sort_order) VALUES ($1, 'Custom', 1) RETURNING id",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO favorite_category_items (user_id, favorite_id, category_id) VALUES ($1, $2, $3)",
    )
    .bind(user.id)
    .bind(favorite_id)
    .bind(custom_category)
    .execute(&db.pool)
    .await
    .unwrap();
    let after: DateTime<Utc> = sqlx::query_scalar("SELECT updated_at FROM favorites WHERE id = $1")
        .bind(favorite_id)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(
        after > before,
        "membership change must bump favorite updated_at"
    );

    // Deleting a category removes memberships/tombstones, never the favorite.
    sqlx::query("DELETE FROM favorite_categories WHERE id = $1")
        .bind(custom_category)
        .execute(&db.pool)
        .await
        .unwrap();
    let favorite_still_there: i64 =
        sqlx::query_scalar("SELECT count(*) FROM favorites WHERE id = $1")
            .bind(favorite_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(favorite_still_there, 1);
    let category_item_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM favorite_category_items WHERE favorite_id = $1")
            .bind(favorite_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        category_item_count, 1,
        "only Default membership should remain"
    );
    let tombstones: Vec<String> = sqlx::query_scalar(
        "SELECT entity_type || ':' || entity_key FROM sync_tombstones WHERE user_id = $1 ORDER BY entity_type",
    )
    .bind(user.id)
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert!(tombstones
        .iter()
        .any(|t| t.starts_with("favorite_category:")));
    assert!(tombstones
        .iter()
        .any(|t| t.starts_with("favorite_category_item:")));

    // Progress delete writes a tombstone too.
    let progress_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO watch_progress (user_id, title_id, position_seconds, duration_seconds, client_updated_at)
        VALUES ($1, $2, 10, 100, now())
        RETURNING id
        "#,
    )
    .bind(user.id)
    .bind(title_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM watch_progress WHERE id = $1")
        .bind(progress_id)
        .execute(&db.pool)
        .await
        .unwrap();
    let progress_tombstone: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sync_tombstones WHERE user_id = $1 AND entity_type = 'watch_progress' AND entity_id = $2",
    )
    .bind(user.id)
    .bind(progress_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(progress_tombstone, 1);

    // Delete favorite and re-add it: active row clears its old tombstone.
    sqlx::query("DELETE FROM favorites WHERE id = $1")
        .bind(favorite_id)
        .execute(&db.pool)
        .await
        .unwrap();
    let favorite_tombstone: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sync_tombstones WHERE user_id = $1 AND entity_type = 'favorite'",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(favorite_tombstone, 1);
    let default_still_present: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM favorite_categories WHERE user_id = $1 AND is_default",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(default_still_present, 1);

    sqlx::query("INSERT INTO favorites (user_id, title_id) VALUES ($1, $2)")
        .bind(user.id)
        .bind(title_id)
        .execute(&db.pool)
        .await
        .unwrap();
    let favorite_tombstone_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sync_tombstones WHERE user_id = $1 AND entity_type = 'favorite'",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(favorite_tombstone_after, 0);

    db.cleanup().await;
}

#[tokio::test]
async fn login_flow_csrf_replaces_existing_session() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full));
    let username = unique_username("relogin");
    let password = "Passw0rd!test";
    accounts::create_user(&db.pool, "test", &username, Some(password))
        .await
        .expect("create user");

    let (session, session_csrf) = login_success(&app, &username, password).await;
    let session_cookie = format!("tosmerl_session={session}");
    let session_csrf_before = session_csrf.clone();

    // A normal CSRF fetch with a session cookie still returns the session token.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/auth/csrf",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(
        body["csrf_token"].as_str(),
        Some(session_csrf_before.as_str())
    );

    // The login flow always gets a pre-auth token, even with an existing session cookie.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/auth/csrf?flow=login",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let preauth = cookie_token(&response, "tosmerl_preauth").expect("preauth cookie");
    let preauth_csrf = json_body(response).await["csrf_token"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(preauth_csrf, session_csrf_before);

    let both_cookies = format!("{session_cookie}; tosmerl_preauth={preauth}");
    let response = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&both_cookies),
            Some(FRONTEND_ORIGIN),
            Some(&preauth_csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let new_session = cookie_token(&response, "tosmerl_session").expect("new session cookie");
    assert_ne!(new_session, session);

    // Old session is replaced; the new one is valid.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/auth/session",
            Some(&session_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(json_body(response).await["authenticated"], false);

    let new_cookie = format!("tosmerl_session={new_session}");
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/auth/session",
            Some(&new_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(json_body(response).await["authenticated"], true);

    db.cleanup().await;
}

#[tokio::test]
async fn session_cookie_lasts_thirty_days_and_renews_before_expiry() {
    let db = TestDb::new().await;
    let app = test_app(&db, test_config(db.db_config.clone(), ServerMode::Full));

    let username = unique_username("renew");
    let password = "Passw0rd!test";
    let user = accounts::create_user(&db.pool, "test", &username, Some(password))
        .await
        .expect("create test user");
    let (preauth, csrf) = make_preauth(&app).await;
    let preauth_cookie = format!("tosmerl_preauth={preauth}");
    let response = send(
        &app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&preauth_cookie),
            Some(FRONTEND_ORIGIN),
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let set_cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_string())
        .collect();
    let session_cookie_header = set_cookies
        .iter()
        .find(|cookie| cookie.starts_with("tosmerl_session="))
        .expect("session cookie");
    assert!(session_cookie_header.contains("Max-Age=2592000"));
    assert!(session_cookie_header.contains("Expires="));
    assert!(session_cookie_header.contains("GMT"));
    assert!(session_cookie_header.contains("HttpOnly"));
    assert!(session_cookie_header.contains("SameSite=Lax"));
    let token = cookie_token(&response, "tosmerl_session").expect("session token");
    let cookie = format!("tosmerl_session={token}");

    let expires_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT expires_at FROM sessions WHERE user_id = $1 AND kind = 'session'",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let hours_left = (expires_at - Utc::now()).num_hours();
    assert!(
        (719..=721).contains(&hours_left),
        "session should expire in about 30 days, got {hours_left}h"
    );

    // A fresh session is not rewritten on every request.
    let fresh_me = send(
        &app,
        request(Method::GET, "/api/auth/me", Some(&cookie), None, None, None),
    )
    .await;
    assert_eq!(fresh_me.status(), StatusCode::OK);
    assert!(fresh_me
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .next()
        .is_none());

    // Simulate activity late in the 30-day window: the session and cookie renew.
    sqlx::query(
        "UPDATE sessions SET expires_at = now() + interval '2 days' WHERE user_id = $1 AND kind = 'session'",
    )
    .bind(user.id)
    .execute(&db.pool)
    .await
    .unwrap();
    let me = send(
        &app,
        request(Method::GET, "/api/auth/me", Some(&cookie), None, None, None),
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    let renewed = me
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|cookie| cookie.starts_with("tosmerl_session="))
        .expect("renewed session cookie")
        .to_string();
    assert!(renewed.contains(&format!("tosmerl_session={token}")));
    assert!(renewed.contains("Max-Age=2592000"));
    assert!(renewed.contains("Expires="));

    let renewed_expiry: DateTime<Utc> = sqlx::query_scalar(
        "SELECT expires_at FROM sessions WHERE user_id = $1 AND kind = 'session'",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let renewed_hours = (renewed_expiry - Utc::now()).num_hours();
    assert!(
        (719..=721).contains(&renewed_hours),
        "renewed session should expire in about 30 days, got {renewed_hours}h"
    );

    db.cleanup().await;
}
