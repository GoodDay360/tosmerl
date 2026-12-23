use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

use tosmerl_server::{
    accounts::{self, AccountsError},
    admin,
    config::{self, AppEnv, Config, DbConfig, LoginLimits, ServerMode},
    crypto::{hash_token, random_token, verify_password},
    db,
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
        let schema = format!("tosmerl_admin_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create isolated admin test schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .connect_with(options)
            .await
            .expect("connect to admin test schema");
        db::migrate(&pool).await.expect("migrate admin test schema");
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

fn test_config(db_config: DbConfig) -> Config {
    Config {
        app_env: AppEnv::Development,
        mode: ServerMode::Full,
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

fn admin_app(db: &TestDb) -> Router {
    let state = AppState::new(test_config(db.db_config.clone()), db.pool.clone())
        .expect("build admin test state");
    Router::new()
        .nest("/api/admin", admin::router())
        .with_state(state)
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
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn text_body(response: axum::response::Response) -> String {
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn cookie_for(session_token: &str) -> String {
    format!("tosmerl_session={session_token}")
}

async fn create_session(pool: &PgPool, user_id: Uuid) -> (String, String) {
    let raw_token = random_token();
    let csrf_token = random_token();
    let token_hash = hash_token(&raw_token);
    sqlx::query(
        r#"
        INSERT INTO sessions (kind, user_id, token_hash, csrf_token, expires_at)
        VALUES ('session', $1, $2, $3, now() + interval '30 days')
        "#,
    )
    .bind(user_id)
    .bind(&token_hash)
    .bind(&csrf_token)
    .execute(pool)
    .await
    .expect("insert test session");
    (raw_token, csrf_token)
}

struct AdminSetup {
    id: Uuid,
    csrf: String,
    cookie: String,
}

async fn setup_admin(db: &TestDb, username: &str, password: &str) -> AdminSetup {
    let created = accounts::create_user(&db.pool, "test", username, Some(password))
        .await
        .expect("create admin user");
    sqlx::query("UPDATE users SET role = 'admin' WHERE id = $1")
        .bind(created.id)
        .execute(&db.pool)
        .await
        .expect("promote admin user");
    let (session, csrf) = create_session(&db.pool, created.id).await;
    AdminSetup {
        id: created.id,
        csrf,
        cookie: cookie_for(&session),
    }
}

async fn setup_regular_user(db: &TestDb, username: &str, password: &str) -> (Uuid, String, String) {
    let created = accounts::create_user(&db.pool, "test", username, Some(password))
        .await
        .expect("create regular user");
    let (session, csrf) = create_session(&db.pool, created.id).await;
    (created.id, session, csrf)
}

fn admin_mutation(
    method: Method,
    uri: &str,
    admin: &AdminSetup,
    body: Option<Value>,
) -> Request<Body> {
    request(
        method,
        uri,
        Some(&admin.cookie),
        Some(FRONTEND_ORIGIN),
        Some(&admin.csrf),
        body,
    )
}

#[tokio::test]
async fn admin_auth_origin_csrf_users_and_last_admin_protection() {
    let db = TestDb::new().await;
    let app = admin_app(&db);
    let admin = setup_admin(&db, "rootadmin", "AdminPass!123").await;

    // Unauthenticated and non-admin callers are rejected.
    let unauthenticated = send(
        &app,
        request(Method::GET, "/api/admin/stats", None, None, None, None),
    )
    .await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(unauthenticated).await["error"]["code"],
        "AUTH_REQUIRED"
    );

    let (non_admin_id, non_admin_session, _) =
        setup_regular_user(&db, "regular", "RegularPass!123").await;
    let non_admin_cookie = cookie_for(&non_admin_session);
    let non_admin = send(
        &app,
        request(
            Method::GET,
            "/api/admin/users",
            Some(&non_admin_cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(non_admin.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(non_admin).await["error"]["code"], "ROLE_REQUIRED");
    let _ = non_admin_id;

    // Mutations require exact Origin and CSRF.
    let no_origin = send(
        &app,
        request(
            Method::POST,
            "/api/admin/users",
            Some(&admin.cookie),
            None,
            Some(&admin.csrf),
            Some(json!({"username": "no_origin_user", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(no_origin.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(no_origin).await["error"]["code"],
        "ORIGIN_NOT_ALLOWED"
    );

    let no_csrf = send(
        &app,
        request(
            Method::POST,
            "/api/admin/users",
            Some(&admin.cookie),
            Some(FRONTEND_ORIGIN),
            None,
            Some(json!({"username": "no_csrf_user", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(no_csrf).await["error"]["code"], "CSRF_INVALID");

    // Create a user with a temporary password.
    let created = send(
        &app,
        admin_mutation(
            Method::POST,
            "/api/admin/users",
            &admin,
            Some(json!({
                "username": "crud_target",
                "role": "user",
                "password": "InitPass!123"
            })),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created_json = json_body(created).await;
    let target_id = Uuid::parse_str(created_json["id"].as_str().unwrap()).unwrap();
    assert_eq!(created_json["username"], "crud_target");
    assert_eq!(created_json["role"], "user");
    assert_eq!(created_json["password_set"], true);
    assert_eq!(created_json["must_change_password"], true);
    assert_eq!(created_json["api_access_enabled"], false);
    assert_eq!(created_json["active_tokens"], 0);
    assert_eq!(created_json["disabled_at"], Value::Null);

    let default_categories: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM favorite_categories WHERE user_id = $1 AND is_default",
    )
    .bind(target_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(default_categories, 1);
    let stored_hash: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
            .bind(target_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(verify_password(
        "InitPass!123",
        stored_hash.as_deref().unwrap()
    ));

    // Passwordless creation is allowed too.
    let passwordless = send(
        &app,
        admin_mutation(
            Method::POST,
            "/api/admin/users",
            &admin,
            Some(json!({"username": "crud_other", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(passwordless.status(), StatusCode::CREATED);
    let passwordless_json = json_body(passwordless).await;
    assert_eq!(passwordless_json["password_set"], false);
    assert_eq!(passwordless_json["must_change_password"], false);

    // Role update succeeds while another active admin exists.
    let role_update = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            Some(json!({"role": "admin"})),
        ),
    )
    .await;
    assert_eq!(role_update.status(), StatusCode::OK);
    assert_eq!(json_body(role_update).await["role"], "admin");

    let demote = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            Some(json!({"role": "user"})),
        ),
    )
    .await;
    assert_eq!(demote.status(), StatusCode::OK);
    assert_eq!(json_body(demote).await["role"], "user");

    // Rename + disable revokes the target's sessions immediately.
    let (target_session, _) = create_session(&db.pool, target_id).await;
    let disable = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            Some(json!({"username": "crud_target2", "disabled": true})),
        ),
    )
    .await;
    assert_eq!(disable.status(), StatusCode::OK);
    let disable_json = json_body(disable).await;
    assert_eq!(disable_json["username"], "crud_target2");
    assert!(disable_json["disabled_at"].is_string());
    let target_sessions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
            .bind(target_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(target_sessions, 0);
    let _ = target_session;

    let disable_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'admin.user.disable' AND target_id = $1",
    )
    .bind(target_id.to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(disable_audit, 1);
    let update_audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'admin.user.update' AND target_id = $1",
    )
    .bind(target_id.to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(update_audit, 3);

    let enable = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            Some(json!({"disabled": false})),
        ),
    )
    .await;
    assert_eq!(enable.status(), StatusCode::OK);
    assert_eq!(json_body(enable).await["disabled_at"], Value::Null);

    // Duplicate username is rejected.
    let duplicate = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            Some(json!({"username": "crud_other"})),
        ),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(duplicate).await["error"]["code"],
        "USERNAME_CONFLICT"
    );

    // Password reset forces change and revokes sessions.
    let _ = create_session(&db.pool, target_id).await;
    let reset = send(
        &app,
        admin_mutation(
            Method::PUT,
            &format!("/api/admin/users/{target_id}/password"),
            &admin,
            Some(json!({"new_password": "ResetPass!123"})),
        ),
    )
    .await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);
    let (new_hash, must_change, session_count): (Option<String>, bool, i64) = sqlx::query_as(
        r#"
        SELECT password_hash, must_change_password,
               (SELECT count(*) FROM sessions WHERE user_id = users.id)
        FROM users WHERE id = $1
        "#,
    )
    .bind(target_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(verify_password(
        "ResetPass!123",
        new_hash.as_deref().unwrap()
    ));
    assert!(must_change);
    assert_eq!(session_count, 0);
    let reset_metadata: String = sqlx::query_scalar(
        "SELECT metadata::text FROM audit_logs WHERE action = 'admin.user.password_reset' AND target_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(target_id.to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(!reset_metadata.contains("ResetPass!123"));

    // Delete user, its data cascades, audit log remains.
    let delete = send(
        &app,
        admin_mutation(
            Method::DELETE,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            None,
        ),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE id = $1")
        .bind(target_id)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(gone, 0);
    let retained: String = sqlx::query_scalar(
        "SELECT target_label FROM audit_logs WHERE action = 'admin.user.delete' AND target_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(target_id.to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(retained, "crud_target2");

    let delete_again = send(
        &app,
        admin_mutation(
            Method::DELETE,
            &format!("/api/admin/users/{target_id}"),
            &admin,
            None,
        ),
    )
    .await;
    assert_eq!(delete_again.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(delete_again).await["error"]["code"],
        "USER_NOT_FOUND"
    );

    // Last active admin cannot be disabled, demoted, or deleted.
    let disable_last = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{}", admin.id),
            &admin,
            Some(json!({"disabled": true})),
        ),
    )
    .await;
    assert_eq!(disable_last.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(disable_last).await["error"]["code"],
        "LAST_ADMIN_PROTECTED"
    );

    let demote_last = send(
        &app,
        admin_mutation(
            Method::PATCH,
            &format!("/api/admin/users/{}", admin.id),
            &admin,
            Some(json!({"role": "user"})),
        ),
    )
    .await;
    assert_eq!(demote_last.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(demote_last).await["error"]["code"],
        "LAST_ADMIN_PROTECTED"
    );

    let delete_last = send(
        &app,
        admin_mutation(
            Method::DELETE,
            &format!("/api/admin/users/{}", admin.id),
            &admin,
            None,
        ),
    )
    .await;
    assert_eq!(delete_last.status(), StatusCode::CONFLICT);
    assert_eq!(
        json_body(delete_last).await["error"]["code"],
        "LAST_ADMIN_PROTECTED"
    );

    let admin_row: (String, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT role, disabled_at FROM users WHERE id = $1")
            .bind(admin.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(admin_row.0, "admin");
    assert!(admin_row.1.is_none());

    // Basic query validation.
    let bad_page = send(
        &app,
        request(
            Method::GET,
            "/api/admin/users?page=abc",
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(bad_page.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(bad_page).await["error"]["code"], "INVALID_QUERY");

    let bad_role = send(
        &app,
        request(
            Method::GET,
            "/api/admin/users?role=owner",
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(bad_role.status(), StatusCode::BAD_REQUEST);

    db.cleanup().await;
}

#[tokio::test]
async fn admin_tokens_api_access_audit_stats_and_filters() {
    let db = TestDb::new().await;
    let app = admin_app(&db);
    let admin = setup_admin(&db, "rootadmin", "AdminPass!123").await;
    let target_username = "token_target";
    let target_id =
        accounts::create_user(&db.pool, "test", target_username, Some("TargetPass!123"))
            .await
            .unwrap()
            .id;

    // Default API access is false.
    let initial_controls = send(
        &app,
        request(
            Method::GET,
            "/api/admin/api-controls",
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(initial_controls.status(), StatusCode::OK);
    let initial_json = json_body(initial_controls).await;
    let target_row = initial_json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["user_id"] == target_id.to_string())
        .unwrap()
        .clone();
    assert_eq!(target_row["api_access_enabled"], false);
    assert_eq!(target_row["active_tokens"], 0);
    assert_eq!(target_row["total_requests"], 0);
    assert_eq!(target_row["last_used_at"], Value::Null);

    // Toggle API access repeatedly; every toggle is audited.
    for enabled in [true, true, false, false, true] {
        let toggle = send(
            &app,
            admin_mutation(
                Method::PUT,
                &format!("/api/admin/users/{target_id}/api-access"),
                &admin,
                Some(json!({"enabled": enabled})),
            ),
        )
        .await;
        assert_eq!(toggle.status(), StatusCode::OK);
        let body = json_body(toggle).await;
        assert_eq!(body["user_id"], target_id.to_string());
        assert_eq!(body["api_access_enabled"], enabled);
    }
    let enabled_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'admin.api_access.enable' AND target_id = $1",
    )
    .bind(target_id.to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let disabled_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'admin.api_access.disable' AND target_id = $1",
    )
    .bind(target_id.to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(enabled_count, 3);
    assert_eq!(disabled_count, 2);

    // Five active tokens are allowed; the sixth is rejected.
    let mut raw_tokens = Vec::new();
    let mut token_ids = Vec::new();
    for index in 0..5 {
        let token = accounts::create_token(
            &db.pool,
            "test",
            target_username,
            &format!("admin-list-{index}"),
            None,
            30,
            true,
        )
        .await
        .expect("create token");
        raw_tokens.push(token.token.clone());
        token_ids.push(token.meta.id);
    }
    let sixth = accounts::create_token(
        &db.pool,
        "test",
        target_username,
        "admin-list-sixth",
        None,
        30,
        true,
    )
    .await;
    assert!(matches!(sixth, Err(AccountsError::TokenLimitReached(_))));

    // Set request counters for stats/api-controls checks.
    sqlx::query("UPDATE api_tokens SET request_count = 7, last_used_at = now() WHERE id = $1")
        .bind(token_ids[0])
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE api_tokens SET request_count = 5, last_used_at = now() - interval '2 days' WHERE id = $1",
    )
    .bind(token_ids[1])
    .execute(&db.pool)
    .await
    .unwrap();

    // Admin token list exposes prefixes/scopes/status, never full tokens or hashes.
    let token_list = send(
        &app,
        request(
            Method::GET,
            &format!("/api/admin/users/{target_id}/tokens"),
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(token_list.status(), StatusCode::OK);
    let token_json = json_body(token_list).await;
    let items = token_json["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    for item in items {
        assert!(item.get("token").is_none());
        assert!(item.get("token_hash").is_none());
        assert!(item["prefix"].as_str().unwrap().starts_with("tml_"));
        assert!(item["scopes"].is_array());
        assert_eq!(item["status"], "active");
    }
    let token_list_text = token_json.to_string();
    for raw in &raw_tokens {
        assert!(!token_list_text.contains(raw));
    }

    // Admin api-controls aggregates tokens and request counts per user.
    let controls = send(
        &app,
        request(
            Method::GET,
            &format!("/api/admin/api-controls?query={target_username}"),
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(controls.status(), StatusCode::OK);
    let controls_json = json_body(controls).await;
    let controls_items = controls_json["items"].as_array().unwrap();
    assert_eq!(controls_items.len(), 1);
    assert_eq!(controls_items[0]["user_id"], target_id.to_string());
    assert_eq!(controls_items[0]["api_access_enabled"], true);
    assert_eq!(controls_items[0]["active_tokens"], 5);
    assert_eq!(controls_items[0]["total_requests"], 12);
    assert!(controls_items[0]["last_used_at"].is_string());

    // Revoke one token twice; both revocations are audited.
    let revoke_uri = format!("/api/admin/tokens/{}", token_ids[0]);
    for expected_already in [false, true] {
        let revoke = send(
            &app,
            admin_mutation(Method::DELETE, &revoke_uri, &admin, None),
        )
        .await;
        assert_eq!(revoke.status(), StatusCode::NO_CONTENT);
        let metadata: String = sqlx::query_scalar(
            "SELECT metadata::text FROM audit_logs WHERE action = 'admin.token.revoke' AND target_id = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(token_ids[0].to_string())
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(
            metadata.contains("\"already_revoked\": true"),
            expected_already
        );
    }
    let revoke_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'admin.token.revoke' AND target_id = $1",
    )
    .bind(token_ids[0].to_string())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(revoke_audits, 2);

    let statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT id::text, CASE WHEN revoked_at IS NOT NULL THEN 'revoked' WHEN expires_at <= now() THEN 'expired' ELSE 'active' END FROM api_tokens WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(target_id)
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        statuses
            .iter()
            .filter(|(_, status)| status == "revoked")
            .count(),
        1
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|(_, status)| status == "active")
            .count(),
        4
    );

    // Freed slot allows another token.
    let replacement = accounts::create_token(
        &db.pool,
        "test",
        target_username,
        "admin-list-replacement",
        None,
        30,
        true,
    )
    .await
    .expect("create replacement token");
    assert!(!replacement.token.is_empty());

    // Seed local data for stats.
    let title_id: Uuid = sqlx::query_scalar(
        "INSERT INTO titles (type, simkl_id, title) VALUES ('movie', 700001, 'Admin Stats Title') RETURNING id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO favorites (user_id, title_id) VALUES ($1, $2)")
        .bind(target_id)
        .bind(title_id)
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query(
        r#"
        INSERT INTO watch_progress (user_id, title_id, position_seconds, duration_seconds, client_updated_at)
        VALUES ($1, $2, 20, 100, now())
        "#,
    )
    .bind(target_id)
    .bind(title_id)
    .execute(&db.pool)
    .await
    .unwrap();

    let stats = send(
        &app,
        request(
            Method::GET,
            "/api/admin/stats",
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(stats.status(), StatusCode::OK);
    let stats_json = json_body(stats).await;
    assert_eq!(stats_json["users"]["total"], 2);
    assert_eq!(stats_json["users"]["active"], 2);
    assert_eq!(stats_json["users"]["admins"], 1);
    assert_eq!(stats_json["favorites_total"], 1);
    assert_eq!(stats_json["progress_total"], 1);
    assert_eq!(stats_json["active_tokens"], 5);
    assert_eq!(stats_json["api_requests_today"], 7);

    // Audit filtering and pagination.
    let page1 = send(
        &app,
        request(
            Method::GET,
            "/api/admin/audit-logs?action=admin.api_access.enable&limit=2&page=1",
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(page1.status(), StatusCode::OK);
    let page1_json = json_body(page1).await;
    assert_eq!(page1_json["page"], 1);
    assert_eq!(page1_json["limit"], 2);
    assert_eq!(page1_json["has_more"], true);
    assert_eq!(page1_json["items"].as_array().unwrap().len(), 2);
    assert!(page1_json["items"][0]["id"].is_string());
    assert!(page1_json["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["action"] == "admin.api_access.enable"));

    let page2 = send(
        &app,
        request(
            Method::GET,
            "/api/admin/audit-logs?action=admin.api_access.enable&limit=2&page=2",
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(page2.status(), StatusCode::OK);
    let page2_json = json_body(page2).await;
    assert_eq!(page2_json["has_more"], false);
    assert_eq!(page2_json["items"].as_array().unwrap().len(), 1);

    let target_filter = send(
        &app,
        request(
            Method::GET,
            &format!("/api/admin/audit-logs?target_id={target_id}&limit=100"),
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(target_filter.status(), StatusCode::OK);
    let target_filter_json = json_body(target_filter).await;
    assert!(!target_filter_json["items"].as_array().unwrap().is_empty());
    assert!(target_filter_json["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["target_id"] == target_id.to_string()));

    let from =
        (Utc::now() - Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let to = (Utc::now() + Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let time_filter = send(
        &app,
        request(
            Method::GET,
            &format!("/api/admin/audit-logs?from={from}&to={to}&limit=100"),
            Some(&admin.cookie),
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(time_filter.status(), StatusCode::OK);
    assert!(!json_body(time_filter).await["items"]
        .as_array()
        .unwrap()
        .is_empty());

    for bad_query in [
        "/api/admin/audit-logs?action=admin.api_access.enable&limit=101",
        "/api/admin/audit-logs?from=not-a-time",
        "/api/admin/audit-logs?unknown=1",
    ] {
        let bad = send(
            &app,
            request(
                Method::GET,
                bad_query,
                Some(&admin.cookie),
                None,
                None,
                None,
            ),
        )
        .await;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST, "{bad_query}");
        assert_eq!(json_body(bad).await["error"]["code"], "INVALID_QUERY");
    }

    // Admin audit reads and token list never expose secrets.
    let audit_text = text_body(
        send(
            &app,
            request(
                Method::GET,
                "/api/admin/audit-logs?limit=100",
                Some(&admin.cookie),
                None,
                None,
                None,
            ),
        )
        .await,
    )
    .await;
    assert!(!audit_text.contains("AdminPass!123"));
    assert!(!audit_text.contains("TargetPass!123"));
    for raw in &raw_tokens {
        assert!(!audit_text.contains(raw));
    }

    db.cleanup().await;
}
