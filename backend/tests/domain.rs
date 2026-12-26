use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    body::{to_bytes, Body},
    extract::State,
    http::{header, Method, Request, StatusCode, Uri},
    response::Response,
    Router,
};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use tosmerl_server::{
    accounts,
    config::{
        self, AppEnv, Config, DbConfig, LoginLimits, SecretString, ServerMode, SimklConfig,
        SimklTtl,
    },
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
        let admin_pool = db::connect(&db_config).await.expect("connect PostgreSQL");
        let schema = format!("tosmerl_domain_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(12)
            .connect_with(options)
            .await
            .expect("connect schema");
        db::migrate(&pool).await.expect("migrate");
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

#[derive(Clone)]
struct FakeReply {
    status: u16,
    body: Value,
}

struct FakeSimkl {
    base_url: String,
    routes: Arc<Mutex<HashMap<String, FakeReply>>>,
    hits: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl FakeSimkl {
    async fn start() -> Self {
        let routes: Arc<Mutex<HashMap<String, FakeReply>>> = Arc::new(Mutex::new(HashMap::new()));
        let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new()
            .fallback(fake_handler)
            .with_state((Arc::clone(&routes), Arc::clone(&hits)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            base_url: format!("http://{addr}"),
            routes,
            hits,
            task,
        }
    }

    fn set(&self, path: &str, status: u16, body: Value) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), FakeReply { status, body });
    }

    fn hits(&self, path: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|hit| hit.as_str() == path)
            .count()
    }
}

impl Drop for FakeSimkl {
    fn drop(&mut self) {
        self.task.abort();
    }
}

type FakeState = (
    Arc<Mutex<HashMap<String, FakeReply>>>,
    Arc<Mutex<Vec<String>>>,
);

async fn fake_handler(State((routes, hits)): State<FakeState>, uri: Uri) -> Response {
    let path = uri.path().to_string();
    hits.lock().unwrap().push(path.clone());
    let Some(reply) = routes.lock().unwrap().get(&path).cloned() else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("content-type", "application/json")
            .body(Body::from(json!({"error": "not_found"}).to_string()))
            .unwrap();
    };
    Response::builder()
        .status(reply.status)
        .header("content-type", "application/json")
        .body(Body::from(reply.body.to_string()))
        .unwrap()
}

fn app_config(db_config: DbConfig, base_url: &str) -> Config {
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
        simkl: Some(SimklConfig {
            client_id: SecretString::new("test-client-id-not-real"),
            max_requests_per_second: 10,
            cache_memory_mb: 2,
            cache_max_rows: 500,
            ttl: SimklTtl {
                trending_seconds: 3600,
                search_seconds: 21600,
                detail_active_seconds: 21600,
                detail_finished_seconds: 86400,
                external_id_seconds: 604800,
                not_found_seconds: 1800,
                stale_max_seconds: 604800,
            },
            airing_max_fresh_seconds: 1800,
            next_air_grace_seconds: 900,
            base_url: base_url.to_string(),
            data_base_url: base_url.to_string(),
        }),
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

fn make_app(db: &TestDb, base_url: &str) -> Router {
    let config = app_config(db.db_config.clone(), base_url);
    let state = AppState::new(config, db.pool.clone()).expect("app state");
    build_router(state)
}

fn request(
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method.clone()).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if method != Method::GET {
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

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}

async fn json_body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn cookie_token(response: &Response, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for value in response.headers().get_all(header::SET_COOKIE).iter() {
        let Ok(text) = value.to_str() else {
            continue;
        };
        if let Some(rest) = text.strip_prefix(&prefix) {
            let token = rest.split(';').next().unwrap_or("").to_string();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    None
}

async fn login(app: &Router, username: &str, password: &str) -> (String, String) {
    let response = send(
        app,
        request(Method::GET, "/api/auth/csrf", None, None, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let preauth = cookie_token(&response, "tosmerl_preauth").expect("preauth cookie");
    let body = json_body(response).await;
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    let response = send(
        app,
        request(
            Method::POST,
            "/api/auth/login",
            Some(&format!("tosmerl_preauth={preauth}")),
            Some(&csrf),
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "login failed");
    let session = cookie_token(&response, "tosmerl_session").expect("session cookie");
    let body = json_body(response).await;
    let csrf = body["csrf_token"].as_str().unwrap().to_string();
    (session, csrf)
}

async fn create_user(db: &TestDb, username: &str, password: &str) -> Uuid {
    accounts::create_user(&db.pool, "test", username, Some(password))
        .await
        .expect("create user")
        .id
}

fn movie_detail(id: i64, title: &str) -> Value {
    json!({
        "title": title,
        "year": 1999,
        "runtime": 136,
        "overview": "A test movie overview.",
        "poster": "80/8008234e702d8ed33",
        "fanart": "12/12560269d5c490d440",
        "genres": ["Action", "Science Fiction"],
        "ratings": {"simkl": {"rating": 8.6, "votes": 100}},
        "status": "released",
        "released": "1999-03-31",
        "ids": {"simkl": id, "slug": "the-matrix", "tmdb": "603", "imdb": "tt0133093"},
        "url": "/movies/53992/the-matrix"
    })
}

#[tokio::test]
async fn catalog_routes_serve_trending_search_details_episodes_browse_airing_and_genres() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    let card = |id: i64, title: &str| {
        json!({
            "title": title,
            "year": 1999,
            "poster": "80/8008234e702d8ed33",
            "fanart": "12/12560269d5c490d440",
            "overview": "Overview",
            "genres": ["Action"],
            "ratings": {"simkl": {"rating": 8.0}},
            "status": "released",
            "ids": {"simkl_id": id, "slug": "test", "tmdb": "603"},
            "url": format!("/movies/{id}/test")
        })
    };
    fake.set(
        "/discover/trending/movies/today_100.json",
        200,
        json!([card(53992, "Trend Matrix"), card(53993, "Trend Two")]),
    );
    fake.set(
        "/search/movie",
        200,
        json!([card(53992, "Searched Matrix")]),
    );
    fake.set("/movies/53992", 200, movie_detail(53992, "The Matrix"));
    fake.set(
        "/tv/11121",
        200,
        json!({
            "title": "Test Show", "year": 2020, "runtime": 45, "status": "ended",
            "overview": "Show overview", "poster": "97/978264e8bbc2303",
            "genres": ["Drama"], "ratings": {"simkl": {"rating": 9.2}},
            "ids": {"simkl": 11121, "slug": "test-show", "tmdb": "1396"},
            "first_aired": "2020-01-01T00:00:00Z"
        }),
    );
    fake.set(
        "/tv/episodes/11121",
        200,
        json!([
            {"title": "Pilot", "description": "First episode", "season": 1, "episode": 1, "aired": true, "date": "2020-01-01T00:00:00Z", "runtime": 45, "img": "33/33681465b4843c3fd", "ids": {"simkl_id": 1}}
        ]),
    );
    fake.set(
        "/movies/genres/all/movies/all/all/release-date",
        200,
        json!([card(53992, "Newest Matrix")]),
    );
    fake.set("/tv/airing", 200, json!([card(11121, "Airing Show")]));
    let app = make_app(&db, &fake.base_url);
    let user_id = create_user(&db, "catalog_user", "Passw0rd!test").await;
    assert!(!user_id.is_nil());
    let (session, csrf) = login(&app, "catalog_user", "Passw0rd!test").await;
    let cookie = format!("tosmerl_session={session}");

    let unauth = send(
        &app,
        request(Method::GET, "/api/trending?type=movie", None, None, None),
    )
    .await;
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/trending?type=movie&window=today",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    assert_eq!(body["attribution"]["source"], "simkl");
    assert_eq!(body["stale"], false);
    assert!(body.get("fetched_at").is_some());
    let hits = fake.hits("/discover/trending/movies/today_100.json");
    let cached = send(
        &app,
        request(
            Method::GET,
            "/api/trending?type=movie&window=today",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(cached.status(), StatusCode::OK);
    assert_eq!(fake.hits("/discover/trending/movies/today_100.json"), hits);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/search?q=matrix&type=movie&page=1&limit=24",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"][0]["title"], "Searched Matrix");
    assert_eq!(body["query"], "matrix");
    assert_eq!(body["page"], 1);
    assert_eq!(body["limit"], 24);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/titles/movie/53992",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["title"], "The Matrix");
    assert_eq!(body["type"], "movie");
    assert_eq!(body["ids"]["tmdb"], "603");
    assert_eq!(
        body["poster_url"],
        "https://simkl.in/posters/80/8008234e702d8ed33_m.webp"
    );
    assert_eq!(body["user_state"]["favorited"], false);
    assert!(body["user_state"]["progress"].is_null());

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/titles/tv/11121/episodes",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"][0]["title"], "Pilot");
    assert_eq!(body["items"][0]["season"], 1);
    assert_eq!(
        body["items"][0]["still_url"],
        "https://simkl.in/episodes/33/33681465b4843c3fd_w.webp"
    );

    let missing_season = send(
        &app,
        request(
            Method::GET,
            "/api/titles/tv/11121/episodes?season=9",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(missing_season.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(missing_season).await["error"]["code"],
        "SEASON_NOT_FOUND"
    );

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/browse?type=movie&genre=all&country=all&network=all&year=all&sort=newest&page=1&limit=24",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"][0]["title"], "Newest Matrix");
    assert_eq!(body["source"], "simkl");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/airing?type=tv&date=today&sort=time",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"][0]["title"], "Airing Show");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/genres?type=movie",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert!(body["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["id"] == "action" && g["name"] == "Action"));

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/recommendations?limit=5",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["source"], "local");

    // No response leaks the client id.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/titles/movie/53992",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    let text = serde_json::to_string(&json_body(response).await).unwrap();
    assert!(!text.contains("test-client-id-not-real"));
    let _ = csrf;
    db.cleanup().await;
}

#[tokio::test]
async fn favorites_categories_progress_and_title_user_state_routes() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set("/movies/53992", 200, movie_detail(53992, "The Matrix"));
    let app = make_app(&db, &fake.base_url);
    create_user(&db, "fav_user", "Passw0rd!test").await;
    let (session, csrf) = login(&app, "fav_user", "Passw0rd!test").await;
    let cookie = format!("tosmerl_session={session}");

    // Populate titles via detail route.
    let detail = send(
        &app,
        request(
            Method::GET,
            "/api/titles/movie/53992",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(detail.status(), StatusCode::OK);
    let _ = json_body(detail).await;

    let response = send(
        &app,
        request(Method::GET, "/api/categories", Some(&cookie), None, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    let default_id = body["items"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(body["items"][0]["is_default"], true);

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/categories",
            Some(&cookie),
            Some(&csrf),
            Some(json!({"name": "Watch later"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = json_body(response).await;
    let custom_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["name"], "Watch later");
    assert_eq!(body["favorite_count"], 0);

    let response = send(
        &app,
        request(
            Method::PUT,
            "/api/favorites/simkl%3A53992",
            Some(&cookie),
            Some(&csrf),
            Some(json!({"type": "movie"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["title_ref"], "simkl:53992");
    assert_eq!(body["category_ids"], json!([default_id]));
    assert_eq!(body["title"]["title"], "The Matrix");

    let response = send(
        &app,
        request(
            Method::PUT,
            "/api/favorites/simkl%3A53992/categories",
            Some(&cookie),
            Some(&csrf),
            Some(json!({"category_ids": [default_id, custom_id]})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["category_ids"].as_array().unwrap().len(), 2);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/favorites?limit=50&page=1",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"][0]["title"]["title"], "The Matrix");
    assert_eq!(
        body["items"][0]["category_ids"].as_array().unwrap().len(),
        2
    );
    assert_eq!(body["has_more"], false);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/favorites?uncategorized=true",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(
        json_body(response).await["items"].as_array().unwrap().len(),
        0
    );

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/categories/{custom_id}"),
            Some(&cookie),
            Some(&csrf),
            Some(json!({"name": "Later"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["name"], "Later");

    let response = send(
        &app,
        request(
            Method::PUT,
            "/api/categories/reorder",
            Some(&cookie),
            Some(&csrf),
            Some(json!({"category_ids": [default_id, custom_id]})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["items"][0]["is_default"], true);

    let default_delete = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/categories/{default_id}"),
            Some(&cookie),
            Some(&csrf),
            None,
        ),
    )
    .await;
    assert_eq!(default_delete.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(default_delete).await["error"]["code"],
        "CATEGORY_DEFAULT_IMMUTABLE"
    );

    let delete_custom = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/categories/{custom_id}"),
            Some(&cookie),
            Some(&csrf),
            None,
        ),
    )
    .await;
    assert_eq!(delete_custom.status(), StatusCode::NO_CONTENT);
    let after_delete = send(
        &app,
        request(Method::GET, "/api/favorites", Some(&cookie), None, None),
    )
    .await;
    let after = json_body(after_delete).await;
    assert_eq!(after["items"].as_array().unwrap().len(), 1);
    assert_eq!(after["items"][0]["category_ids"], json!([default_id]));

    // Mark watched with null position/duration (no-progress provider).
    let response = send(
        &app,
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:53992", "type": "movie",
                "season": null, "episode": null,
                "position_seconds": null, "duration_seconds": null,
                "watched": true, "provider_id": "internet_archive",
                "client_updated_at": chrono::Utc::now().to_rfc3339()
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["applied"], true);
    assert_eq!(body["progress"]["watched"], true);
    assert!(body["progress"]["position_seconds"].is_null());
    assert!(body["progress"]["duration_seconds"].is_null());
    assert_eq!(body["progress"]["provider_id"], "internet_archive");
    assert_eq!(body["progress"]["title"]["title"], "The Matrix");

    let response = send(
        &app,
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:53992", "type": "movie",
                "position_seconds": 100.0, "duration_seconds": 1000.0,
                "watched": false, "provider_id": "framextv",
                "client_updated_at": chrono::Utc::now().to_rfc3339()
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["applied"], true);
    assert_eq!(body["progress"]["watched"], false);
    let progress_id = body["progress"]["id"].as_str().unwrap().to_string();
    let accepted_at = body["progress"]["client_updated_at"]
        .as_str()
        .unwrap()
        .to_string();

    let stale = send(
        &app,
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:53992", "type": "movie",
                "position_seconds": 500.0, "duration_seconds": 1000.0,
                "watched": false,
                "client_updated_at": "2020-01-01T00:00:00.000Z"
            })),
        ),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::OK);
    let stale_body = json_body(stale).await;
    assert_eq!(stale_body["applied"], false);
    assert_eq!(stale_body["progress"]["position_seconds"], 100.0);
    assert_eq!(stale_body["progress"]["client_updated_at"], accepted_at);

    // Progress is only persisted for titles in the user's favorites.
    let unfavorited_progress = send(
        &app,
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:601", "type": "tv", "season": 1, "episode": 1,
                "position_seconds": 50.0, "duration_seconds": 100.0,
                "client_updated_at": chrono::Utc::now().to_rfc3339()
            })),
        ),
    )
    .await;
    assert_eq!(unfavorited_progress.status(), StatusCode::OK);
    let unfavorited_body = json_body(unfavorited_progress).await;
    assert_eq!(unfavorited_body["applied"], false);
    assert!(unfavorited_body["progress"].is_null());

    let favorite_tv = send(
        &app,
        request(
            Method::PUT,
            "/api/favorites/simkl%3A600",
            Some(&cookie),
            Some(&csrf),
            Some(json!({"type": "tv"})),
        ),
    )
    .await;
    assert_eq!(favorite_tv.status(), StatusCode::OK);

    let tv_progress = send(
        &app,
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:600", "type": "tv", "season": 1, "episode": 2,
                "position_seconds": 50.0, "duration_seconds": 100.0,
                "client_updated_at": chrono::Utc::now().to_rfc3339()
            })),
        ),
    )
    .await;
    assert_eq!(tv_progress.status(), StatusCode::OK);
    assert_eq!(json_body(tv_progress).await["progress"]["type"], "tv");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/progress?view=continue&limit=50&page=1",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    assert!(body["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["title_ref"] == "simkl:53992" && item["title"]["title"] == "The Matrix"));

    let filtered = send(
        &app,
        request(
            Method::GET,
            "/api/progress?view=history&title_ref=simkl%3A600",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(filtered.status(), StatusCode::OK);
    let body = json_body(filtered).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["items"][0]["title_ref"], "simkl:600");
    assert_eq!(body["items"][0]["season"], 1);
    assert_eq!(body["items"][0]["episode"], 2);

    let trailer = send(
        &app,
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:53992", "type": "movie",
                "position_seconds": 10.0, "duration_seconds": 100.0,
                "is_trailer": true,
                "client_updated_at": chrono::Utc::now().to_rfc3339()
            })),
        ),
    )
    .await;
    assert_eq!(trailer.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(trailer).await["error"]["code"],
        "VALIDATION_ERROR"
    );

    let detail = send(
        &app,
        request(
            Method::GET,
            "/api/titles/movie/53992",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(detail.status(), StatusCode::OK);
    let body = json_body(detail).await;
    assert_eq!(body["user_state"]["favorited"], true);
    assert_eq!(
        body["user_state"]["favorite_category_ids"],
        json!([default_id])
    );
    assert_eq!(body["user_state"]["progress"]["title_ref"], "simkl:53992");
    assert_eq!(body["user_state"]["progress"]["position_seconds"], 100.0);

    let deleted = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/progress/{progress_id}"),
            Some(&cookie),
            Some(&csrf),
            None,
        ),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let missing = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/progress/{progress_id}"),
            Some(&cookie),
            Some(&csrf),
            None,
        ),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(missing).await["error"]["code"],
        "PROGRESS_NOT_FOUND"
    );
    assert_eq!(
        fake.hits("/movies/53992"),
        1,
        "favorites/progress cards must come from titles without extra Simkl calls"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn continue_watching_advances_series_past_watched_episodes() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/tv/episodes/600",
        200,
        json!([
            {"title": "One", "season": 1, "episode": 1, "aired": true},
            {"title": "Two", "season": 1, "episode": 2, "aired": true},
            {"title": "Three", "season": 2, "episode": 1, "aired": true}
        ]),
    );
    let app = make_app(&db, &fake.base_url);
    create_user(&db, "continue_user", "Passw0rd!test").await;
    let (session, csrf) = login(&app, "continue_user", "Passw0rd!test").await;
    let cookie = format!("tosmerl_session={session}");

    let favorite = send(
        &app,
        request(
            Method::PUT,
            "/api/favorites/simkl%3A600",
            Some(&cookie),
            Some(&csrf),
            Some(json!({"type": "tv"})),
        ),
    )
    .await;
    assert_eq!(favorite.status(), StatusCode::OK);

    let put_progress = |season: i64, episode: i64, position: Option<f64>, watched: bool| {
        request(
            Method::PUT,
            "/api/progress",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "title_ref": "simkl:600",
                "type": "tv",
                "season": season,
                "episode": episode,
                "position_seconds": position,
                "duration_seconds": position.map(|_| 100.0),
                "watched": watched,
                "client_updated_at": chrono::Utc::now().to_rfc3339()
            })),
        )
    };

    let in_progress = send(&app, put_progress(1, 1, Some(50.0), false)).await;
    assert_eq!(in_progress.status(), StatusCode::OK);
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/progress?view=continue&limit=50&page=1",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    let body = json_body(response).await;
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["season"], 1);
    assert_eq!(items[0]["episode"], 1);
    assert_eq!(items[0]["watched"], false);

    // Marking episode 1 watched moves the show to episode 2.
    let watched_one = send(&app, put_progress(1, 1, Some(95.0), true)).await;
    assert_eq!(watched_one.status(), StatusCode::OK);
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/progress?view=continue&limit=50&page=1",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    let body = json_body(response).await;
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["season"], 1);
    assert_eq!(items[0]["episode"], 2);
    assert_eq!(items[0]["watched"], false);
    assert!(items[0]["position_seconds"].is_null());

    // Next episode crosses into season 2, then the finished show drops out.
    let watched_two = send(&app, put_progress(1, 2, None, true)).await;
    assert_eq!(watched_two.status(), StatusCode::OK);
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/progress?view=continue&limit=50&page=1",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    let body = json_body(response).await;
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["season"], 2);
    assert_eq!(items[0]["episode"], 1);

    let watched_last = send(&app, put_progress(2, 1, None, true)).await;
    assert_eq!(watched_last.status(), StatusCode::OK);
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/progress?view=continue&limit=50&page=1",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    let body = json_body(response).await;
    assert!(body["items"].as_array().unwrap().is_empty());

    db.cleanup().await;
}

#[tokio::test]
async fn provider_routes_admin_provider_mappings_and_simkl_admin_routes() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set("/movies/53992", 200, movie_detail(53992, "The Matrix"));
    let app = make_app(&db, &fake.base_url);
    let admin_id = create_user(&db, "admin_ops", "Passw0rd!test").await;
    sqlx::query("UPDATE users SET role = 'admin' WHERE id = $1")
        .bind(admin_id)
        .execute(&db.pool)
        .await
        .unwrap();
    create_user(&db, "regular_ops", "Passw0rd!test").await;
    let (admin_session, admin_csrf) = login(&app, "admin_ops", "Passw0rd!test").await;
    let admin_cookie = format!("tosmerl_session={admin_session}");
    let (user_session, _) = login(&app, "regular_ops", "Passw0rd!test").await;
    let user_cookie = format!("tosmerl_session={user_session}");

    sqlx::query(
        r#"
        INSERT INTO titles (type, simkl_id, title, tmdb_id)
        VALUES ('movie', 53992, 'The Matrix', '603')
        ON CONFLICT (type, simkl_id) DO UPDATE SET tmdb_id = '603'
        "#,
    )
    .execute(&db.pool)
    .await
    .unwrap();

    let providers = send(
        &app,
        request(
            Method::GET,
            "/api/providers",
            Some(&admin_cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(providers.status(), StatusCode::OK);
    let providers_body = json_body(providers).await;
    assert_eq!(providers_body["items"][0]["id"], "framextv");
    assert_eq!(
        providers_body["items"][0]["capabilities"]["subtitles"],
        true
    );
    assert_eq!(
        providers_body["items"][0]["allowed_origins"],
        json!(["https://framextv.app"])
    );

    let resolve = send(
        &app,
        request(
            Method::GET,
            "/api/providers/resolve?title_ref=simkl%3A53992&type=movie",
            Some(&admin_cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(resolve.status(), StatusCode::OK);
    let resolve_body = json_body(resolve).await;
    assert_eq!(resolve_body["availability"], "playable");
    assert_eq!(resolve_body["selected_provider_id"], "framextv");
    assert_eq!(
        resolve_body["sources"][0]["url"],
        "https://framextv.app/embed/603?type=movie&id=603"
    );
    assert_eq!(resolve_body["sources"][0]["is_trailer"], false);

    let unauth = send(
        &app,
        request(
            Method::GET,
            "/api/providers/resolve?title_ref=simkl%3A53992&type=movie",
            None,
            None,
            None,
        ),
    )
    .await;
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let non_admin = send(
        &app,
        request(
            Method::GET,
            "/api/admin/providers",
            Some(&user_cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(non_admin.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(non_admin).await["error"]["code"], "ROLE_REQUIRED");

    let admin_providers = send(
        &app,
        request(
            Method::GET,
            "/api/admin/providers",
            Some(&admin_cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(admin_providers.status(), StatusCode::OK);
    let admin_providers_body = json_body(admin_providers).await;
    assert_eq!(admin_providers_body["items"].as_array().unwrap().len(), 8);
    assert_eq!(admin_providers_body["defaults"]["movie"], "framextv");
    assert_eq!(admin_providers_body["defaults"]["tv"], "framextv");
    assert_eq!(admin_providers_body["defaults"]["anime"], "framextv");

    let patch_defaults = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/provider-defaults",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"anime": "anisrc", "movie": "vidsrc"})),
        ),
    )
    .await;
    assert_eq!(patch_defaults.status(), StatusCode::OK);
    let defaults_body = json_body(patch_defaults).await;
    assert_eq!(defaults_body["defaults"]["anime"], "anisrc");
    assert_eq!(defaults_body["defaults"]["movie"], "vidsrc");
    assert_eq!(defaults_body["defaults"]["tv"], "framextv");

    let bad_default = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/provider-defaults",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"movie": "anisrc"})),
        ),
    )
    .await;
    assert_eq!(bad_default.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(bad_default).await["error"]["details"]["field"],
        "movie"
    );

    let reset_defaults = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/provider-defaults",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"movie": "framextv", "tv": "framextv", "anime": "framextv"})),
        ),
    )
    .await;
    assert_eq!(reset_defaults.status(), StatusCode::OK);

    let patch_youtube = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/youtube",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({
                "name": "YouTube Official",
                "enabled": true,
                "priority": 15,
                "rights_source": "Operator license"
            })),
        ),
    )
    .await;
    assert_eq!(patch_youtube.status(), StatusCode::OK);
    let body = json_body(patch_youtube).await;
    assert_eq!(body["id"], "youtube");
    assert_eq!(body["name"], "YouTube Official");
    assert_eq!(body["enabled"], true);
    assert_eq!(body["priority"], 15);
    assert_eq!(body["supports_admin_mappings"], true);

    let bad_rights = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/youtube",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"enabled": true, "rights_source": "x"})),
        ),
    )
    .await;
    assert_eq!(bad_rights.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(bad_rights).await["error"]["code"],
        "VALIDATION_ERROR"
    );

    let bad_name = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/youtube",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"name": "   "})),
        ),
    )
    .await;
    assert_eq!(bad_name.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(bad_name).await["error"]["details"]["field"],
        "name"
    );

    let missing_provider = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/nope",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"enabled": false})),
        ),
    )
    .await;
    assert_eq!(missing_provider.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(missing_provider).await["error"]["code"],
        "PROVIDER_NOT_FOUND"
    );

    let torrent = send(
        &app,
        request(
            Method::POST,
            "/api/admin/provider-mappings",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({
                "provider_id": "youtube", "title_ref": "simkl:53992",
                "type": "movie", "video_id": "dQw4w9WgXcQ",
                "rights_source": "license", "source_type": "torrent"
            })),
        ),
    )
    .await;
    assert_eq!(torrent.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(torrent).await["error"]["code"],
        "PROVIDER_SOURCE_TYPE_DISABLED"
    );

    let framextv_mapping = send(
        &app,
        request(
            Method::POST,
            "/api/admin/provider-mappings",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({
                "provider_id": "framextv", "title_ref": "simkl:53992",
                "type": "movie", "video_id": "603", "rights_source": "license"
            })),
        ),
    )
    .await;
    assert_eq!(framextv_mapping.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(framextv_mapping).await["error"]["code"],
        "PROVIDER_MAPPING_UNSUPPORTED"
    );

    let create_mapping = send(
        &app,
        request(
            Method::POST,
            "/api/admin/provider-mappings",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({
                "provider_id": "youtube", "title_ref": "simkl:53992",
                "type": "movie", "video_id": "dQw4w9WgXcQ",
                "rights_source": "official upload"
            })),
        ),
    )
    .await;
    assert_eq!(create_mapping.status(), StatusCode::CREATED);
    let mapping = json_body(create_mapping).await;
    assert_eq!(mapping["active"], true);
    assert_eq!(mapping["provider_id"], "youtube");
    assert_eq!(mapping["title_ref"], "simkl:53992");
    assert_eq!(mapping["type"], "movie");
    let mapping_id = mapping["id"].as_str().unwrap().to_string();

    let list_mappings = send(
        &app,
        request(
            Method::GET,
            "/api/admin/provider-mappings?page=1&limit=100",
            Some(&admin_cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(list_mappings.status(), StatusCode::OK);
    assert_eq!(json_body(list_mappings).await["items"][0]["id"], mapping_id);

    let with_mapping = send(
        &app,
        request(
            Method::GET,
            "/api/providers/resolve?title_ref=simkl%3A53992&type=movie",
            Some(&admin_cookie),
            None,
            None,
        ),
    )
    .await;
    let body = json_body(with_mapping).await;
    let provider_ids: Vec<&str> = body["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| source["provider_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        provider_ids,
        vec!["framextv", "vidsrc", "youtube", "superembed"]
    );
    assert_eq!(body["selected_provider_id"], "framextv");

    let disable_mapping = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/admin/provider-mappings/{mapping_id}"),
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"active": false})),
        ),
    )
    .await;
    assert_eq!(disable_mapping.status(), StatusCode::OK);
    assert_eq!(json_body(disable_mapping).await["active"], false);

    let delete_mapping = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/admin/provider-mappings/{mapping_id}"),
            Some(&admin_cookie),
            Some(&admin_csrf),
            None,
        ),
    )
    .await;
    assert_eq!(delete_mapping.status(), StatusCode::NO_CONTENT);
    let repeat_delete = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/admin/provider-mappings/{mapping_id}"),
            Some(&admin_cookie),
            Some(&admin_csrf),
            None,
        ),
    )
    .await;
    assert_eq!(repeat_delete.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(repeat_delete).await["error"]["code"],
        "MAPPING_NOT_FOUND"
    );

    // Default providers cannot be deleted until reassigned; idle providers can be deleted.
    let delete_default = send(
        &app,
        request(
            Method::DELETE,
            "/api/admin/providers/framextv",
            Some(&admin_cookie),
            Some(&admin_csrf),
            None,
        ),
    )
    .await;
    assert_eq!(delete_default.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(delete_default).await["error"]["details"]["field"],
        "provider"
    );
    let delete_idle = send(
        &app,
        request(
            Method::DELETE,
            "/api/admin/providers/superembed",
            Some(&admin_cookie),
            Some(&admin_csrf),
            None,
        ),
    )
    .await;
    assert_eq!(delete_idle.status(), StatusCode::NO_CONTENT);
    let repeat_provider_delete = send(
        &app,
        request(
            Method::DELETE,
            "/api/admin/providers/superembed",
            Some(&admin_cookie),
            Some(&admin_csrf),
            None,
        ),
    )
    .await;
    assert_eq!(repeat_provider_delete.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        json_body(repeat_provider_delete).await["error"]["code"],
        "PROVIDER_NOT_FOUND"
    );

    // Simkl admin status / refresh / cache clear.
    let refresh = send(
        &app,
        request(
            Method::POST,
            "/api/admin/simkl/refresh",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"type": "movie", "simkl_id": "53992"})),
        ),
    )
    .await;
    assert_eq!(refresh.status(), StatusCode::OK);
    assert_eq!(json_body(refresh).await["refreshed"], true);
    assert_eq!(fake.hits("/movies/53992"), 1);

    let refresh_int = send(
        &app,
        request(
            Method::POST,
            "/api/admin/simkl/refresh",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"type": "movie", "simkl_id": 53992})),
        ),
    )
    .await;
    assert_eq!(refresh_int.status(), StatusCode::OK);
    assert_eq!(fake.hits("/movies/53992"), 2);

    let bad_id = send(
        &app,
        request(
            Method::POST,
            "/api/admin/simkl/refresh",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"type": "movie", "simkl_id": "abc"})),
        ),
    )
    .await;
    assert_eq!(bad_id.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json_body(bad_id).await["error"]["code"], "VALIDATION_ERROR");

    let status = send(
        &app,
        request(
            Method::GET,
            "/api/admin/simkl/status",
            Some(&admin_cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(status.status(), StatusCode::OK);
    let status_body = json_body(status).await;
    assert_eq!(status_body["configured"], true);
    assert!(status_body["cache"]["db_rows"].as_u64().unwrap() >= 1);
    assert!(status_body["calls_today"].as_u64().unwrap() >= 2);

    let cache_clear = send(
        &app,
        request(
            Method::POST,
            "/api/admin/simkl/cache/clear",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"scope": "all"})),
        ),
    )
    .await;
    assert_eq!(cache_clear.status(), StatusCode::OK);
    let body = json_body(cache_clear).await;
    assert!(body["cleared_db_rows"].as_u64().unwrap() >= 1);

    let bad_clear = send(
        &app,
        request(
            Method::POST,
            "/api/admin/simkl/cache/clear",
            Some(&admin_cookie),
            Some(&admin_csrf),
            Some(json!({"scope": "everything"})),
        ),
    )
    .await;
    assert_eq!(bad_clear.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json_body(bad_clear).await["error"]["code"],
        "VALIDATION_ERROR"
    );

    let audit_actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_logs WHERE action LIKE 'admin.%' ORDER BY id")
            .fetch_all(&db.pool)
            .await
            .unwrap();
    for expected in [
        "admin.provider.update",
        "admin.provider.delete",
        "admin.provider_defaults.update",
        "admin.provider_mapping.create",
        "admin.provider_mapping.update",
        "admin.provider_mapping.delete",
        "admin.simkl.refresh",
        "admin.simkl.cache_clear",
    ] {
        assert!(
            audit_actions.iter().any(|action| action == expected),
            "missing audit action {expected}: {audit_actions:?}"
        );
    }
    db.cleanup().await;
}

#[tokio::test]
async fn admin_disabled_mapping_feeds_where_to_watch_and_personal_library_is_playable() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    let app = make_app(&db, &fake.base_url);
    let admin_id = create_user(&db, "admin_library", "Passw0rd!test").await;
    sqlx::query("UPDATE users SET role = 'admin' WHERE id = $1")
        .bind(admin_id)
        .execute(&db.pool)
        .await
        .unwrap();
    let (session, csrf) = login(&app, "admin_library", "Passw0rd!test").await;
    let cookie = format!("tosmerl_session={session}");

    let disabled_mapping = send(
        &app,
        request(
            Method::POST,
            "/api/admin/provider-mappings",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "provider_id": "vimeo", "title_ref": "simkl:70001",
                "type": "movie", "video_id": "12345",
                "url": "https://player.vimeo.com/video/12345",
                "rights_source": "licensed link"
            })),
        ),
    )
    .await;
    assert_eq!(disabled_mapping.status(), StatusCode::CREATED);
    let where_to_watch = send(
        &app,
        request(
            Method::GET,
            "/api/providers/resolve?title_ref=simkl%3A70001&type=movie",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(where_to_watch.status(), StatusCode::OK);
    let body = json_body(where_to_watch).await;
    assert_eq!(body["availability"], "where_to_watch");
    assert!(body["sources"].as_array().unwrap().is_empty());
    assert_eq!(body["where_to_watch"].as_array().unwrap().len(), 1);
    assert_eq!(body["where_to_watch"][0]["name"], "Vimeo");
    assert_eq!(
        body["where_to_watch"][0]["url"],
        "https://player.vimeo.com/video/12345"
    );
    assert_eq!(body["where_to_watch"][0]["source"], "provider_mapping");

    // Admin enables and maps the built-in personal library direct HTML5 source.
    let enable = send(
        &app,
        request(
            Method::PATCH,
            "/api/admin/providers/personal_library",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "enabled": true, "priority": 50, "rights_source": "Owned personal media"
            })),
        ),
    )
    .await;
    assert_eq!(enable.status(), StatusCode::OK);
    let enabled = json_body(enable).await;
    assert_eq!(enabled["id"], "personal_library");
    assert_eq!(enabled["enabled"], true);
    assert_eq!(enabled["supported_types"][0], "movie");

    let direct_url = "https://media.example.com/owned/movie.mp4";
    let mapping = send(
        &app,
        request(
            Method::POST,
            "/api/admin/provider-mappings",
            Some(&cookie),
            Some(&csrf),
            Some(json!({
                "provider_id": "personal_library", "title_ref": "simkl:70002",
                "type": "movie", "video_id": "owned-movie",
                "url": direct_url, "rights_source": "owned local file"
            })),
        ),
    )
    .await;
    assert_eq!(mapping.status(), StatusCode::CREATED);
    assert_eq!(json_body(mapping).await["provider_id"], "personal_library");

    let resolve = send(
        &app,
        request(
            Method::GET,
            "/api/providers/resolve?title_ref=simkl%3A70002&type=movie",
            Some(&cookie),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(resolve.status(), StatusCode::OK);
    let body = json_body(resolve).await;
    assert_eq!(body["availability"], "playable");
    assert_eq!(body["selected_provider_id"], "personal_library");
    assert_eq!(body["sources"].as_array().unwrap().len(), 1);
    let source = &body["sources"][0];
    assert_eq!(source["provider_id"], "personal_library");
    assert_eq!(source["url"], direct_url);
    assert_eq!(source["source_type"], "direct");
    assert_eq!(source["is_trailer"], false);
    assert_eq!(source["capabilities"]["progress"], true);
    assert_eq!(source["capabilities"]["seek"], true);
    assert_eq!(source["capabilities"]["resume"], true);
    assert_eq!(source["capabilities"]["subtitles"], false);
    assert_eq!(source["allowed_origins"], json!([]));
    db.cleanup().await;
}
