use std::sync::{Arc, Mutex};

use axum::{
    body::{to_bytes, Body},
    extract::State,
    http::{header, Method, Request, StatusCode},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use tosmerl_server::{
    accounts,
    config::{self, AppEnv, Config, DbConfig, LoginLimits, ServerMode},
    crypto::{hash_token, random_token},
    db,
    provider_catalog,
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
        let schema = format!("tosmerl_catalog_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create isolated catalog test schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .expect("connect to catalog test schema");
        db::migrate(&pool).await.expect("migrate catalog test schema");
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
        public_api_enabled: false,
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

type RemoteState = Arc<Mutex<String>>;

async fn remote_catalog(State(version): State<RemoteState>) -> Json<Value> {
    let version = version.lock().unwrap().clone();
    Json(json!({
        "version": version,
        "providers": {
            "auto_sync_test": {
                "title": "Auto Sync Test",
                "id_type": { "movie": "tmdb" },
                "url_schema": { "movie": "https://autosync.test/embed/{id}" },
                "capabilities": { "progress": true }
            }
        }
    }))
}

async fn spawn_remote(version: &str) -> (String, RemoteState) {
    let state: RemoteState = Arc::new(Mutex::new(version.to_string()));
    let app = Router::new()
        .route("/providers.json", get(remote_catalog))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake catalog server");
    let addr = listener.local_addr().expect("fake catalog address");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/providers.json"), state)
}

fn request(
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if csrf.is_some() {
        builder = builder.header(header::ORIGIN, FRONTEND_ORIGIN);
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

async fn setup_admin(pool: &PgPool) -> (String, String) {
    let created = accounts::create_user(pool, "test", "catalogadmin", Some("AdminPass!123"))
        .await
        .expect("create admin user");
    sqlx::query("UPDATE users SET role = 'admin' WHERE id = $1")
        .bind(created.id)
        .execute(pool)
        .await
        .expect("promote admin user");
    let raw_token = random_token();
    let csrf = random_token();
    let token_hash = hash_token(&raw_token);
    sqlx::query(
        r#"
        INSERT INTO sessions (kind, user_id, token_hash, csrf_token, expires_at)
        VALUES ('session', $1, $2, $3, now() + interval '30 days')
        "#,
    )
    .bind(created.id)
    .bind(&token_hash)
    .bind(&csrf)
    .execute(pool)
    .await
    .expect("insert admin session");
    (format!("tosmerl_session={raw_token}"), csrf)
}

async fn set_auto_sync(pool: &PgPool, enabled: bool) {
    let mut conn = pool.acquire().await.expect("acquire connection");
    provider_catalog::save_auto_sync_enabled(&mut conn, enabled)
        .await
        .expect("save auto sync setting");
}

#[tokio::test]
async fn auto_sync_once_installs_new_versions_and_respects_setting() {
    let db = TestDb::new().await;
    let (url, remote) = spawn_remote("3").await;

    assert!(
        provider_catalog::load_auto_sync_enabled(&db.pool)
            .await
            .expect("load default auto sync setting"),
        "auto sync must default to enabled"
    );

    assert_eq!(
        provider_catalog::auto_sync_once(&db.pool, Some(&url))
            .await
            .expect("first auto sync"),
        Some("3".to_string())
    );
    let installed = provider_catalog::load_installed_catalog(&db.pool)
        .await
        .expect("load installed catalog")
        .expect("catalog installed");
    assert_eq!(installed.document.version, "3");

    // Same remote version does not sync again.
    assert_eq!(
        provider_catalog::auto_sync_once(&db.pool, Some(&url))
            .await
            .expect("unchanged auto sync"),
        None
    );

    // Disabled auto sync skips a newer remote version.
    set_auto_sync(&db.pool, false).await;
    *remote.lock().unwrap() = "4".to_string();
    assert_eq!(
        provider_catalog::auto_sync_once(&db.pool, Some(&url))
            .await
            .expect("disabled auto sync"),
        None
    );
    let installed = provider_catalog::load_installed_catalog(&db.pool)
        .await
        .expect("load installed catalog")
        .expect("catalog installed");
    assert_eq!(installed.document.version, "3");

    // Re-enabling installs the pending update.
    set_auto_sync(&db.pool, true).await;
    assert_eq!(
        provider_catalog::auto_sync_once(&db.pool, Some(&url))
            .await
            .expect("re-enabled auto sync"),
        Some("4".to_string())
    );

    // Missing catalog URL is a no-op.
    assert_eq!(
        provider_catalog::auto_sync_once(&db.pool, None)
            .await
            .expect("unconfigured auto sync"),
        None
    );

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE actor_type = 'system' AND action = 'system.provider_catalog.auto_sync'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("count auto sync audit rows");
    assert_eq!(audit_count, 2);

    db.cleanup().await;
}

#[tokio::test]
async fn admin_can_toggle_catalog_auto_sync() {
    let db = TestDb::new().await;
    let state = AppState::new(test_config(db.db_config.clone()), db.pool.clone())
        .expect("build catalog test state");
    let app = build_router(state);
    let (cookie, csrf) = setup_admin(&db.pool).await;

    let unauthenticated = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/catalog",
            None,
            None,
            Some(json!({ "auto_sync": false })),
        ),
    )
    .await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

    let disabled = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/catalog",
            Some(&cookie),
            Some(&csrf),
            Some(json!({ "auto_sync": false })),
        ),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::OK);
    let body = json_body(disabled).await;
    assert_eq!(body["catalog"]["auto_sync"], false);
    assert_eq!(body["catalog"]["auto_sync_interval_seconds"], 900);
    assert!(!provider_catalog::load_auto_sync_enabled(&db.pool)
        .await
        .expect("load auto sync setting"));

    let fetched = send(
        &app,
        request(
            Method::GET,
            "/api/admin/providers",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(fetched.status(), StatusCode::OK);
    assert_eq!(json_body(fetched).await["catalog"]["auto_sync"], false);

    let enabled = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/catalog",
            Some(&cookie),
            Some(&csrf),
            Some(json!({ "auto_sync": true })),
        ),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::OK);
    assert_eq!(json_body(enabled).await["catalog"]["auto_sync"], true);

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'admin.provider_catalog.update_settings'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("count settings audit rows");
    assert_eq!(audit_count, 2);

    db.cleanup().await;
}
