use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::State,
    http::{HeaderValue, StatusCode, Uri},
    response::Response,
    Router,
};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tokio::net::TcpListener;
use uuid::Uuid;

use tosmerl_server::{
    config::{self, DbConfig, SecretString, ServerMode, SimklConfig, SimklTtl},
    db,
    simkl::{SimklError, SimklService, PAYLOAD_VERSION},
};

#[derive(Clone)]
struct FakeReply {
    status: StatusCode,
    body: Value,
    headers: Vec<(String, String)>,
    delay: Duration,
}

impl FakeReply {
    fn json(status: u16, body: Value) -> Self {
        Self {
            status: StatusCode::from_u16(status).unwrap(),
            body,
            headers: Vec::new(),
            delay: Duration::ZERO,
        }
    }

    fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

struct FakeState {
    routes: Mutex<HashMap<String, FakeReply>>,
    sequences: Mutex<HashMap<String, VecDeque<FakeReply>>>,
    hits: Mutex<Vec<String>>,
}

impl FakeState {
    fn count(&self) -> usize {
        self.hits.lock().unwrap().len()
    }

    fn count_for(&self, path: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|hit| hit.as_str() == path)
            .count()
    }
}

async fn fake_handler(State(state): State<Arc<FakeState>>, uri: Uri) -> Response {
    let path = uri.path().to_string();
    state.hits.lock().unwrap().push(path.clone());

    let reply = {
        let mut sequences = state.sequences.lock().unwrap();
        sequences
            .get_mut(&path)
            .and_then(|queue| queue.pop_front())
            .or_else(|| state.routes.lock().unwrap().get(&path).cloned())
    };
    let Some(reply) = reply else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("content-type", "application/json")
            .body(Body::from(json!({"error": "not_found"}).to_string()))
            .unwrap();
    };
    if !reply.delay.is_zero() {
        tokio::time::sleep(reply.delay).await;
    }
    let mut builder = Response::builder()
        .status(reply.status)
        .header("content-type", "application/json");
    for (name, value) in &reply.headers {
        builder = builder.header(name, HeaderValue::from_str(value).unwrap());
    }
    builder.body(Body::from(reply.body.to_string())).unwrap()
}

struct FakeSimkl {
    base_url: String,
    state: Arc<FakeState>,
    task: tokio::task::JoinHandle<()>,
}

impl FakeSimkl {
    async fn start() -> Self {
        let state = Arc::new(FakeState {
            routes: Mutex::new(HashMap::new()),
            sequences: Mutex::new(HashMap::new()),
            hits: Mutex::new(Vec::new()),
        });
        let app = Router::new()
            .fallback(fake_handler)
            .with_state(Arc::clone(&state));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            base_url: format!("http://{addr}"),
            state,
            task,
        }
    }

    fn set(&self, path: &str, reply: FakeReply) {
        self.state
            .routes
            .lock()
            .unwrap()
            .insert(path.to_string(), reply);
    }

    fn set_sequence(&self, path: &str, replies: Vec<FakeReply>) {
        self.state
            .sequences
            .lock()
            .unwrap()
            .insert(path.to_string(), replies.into());
    }

    fn hits(&self) -> usize {
        self.state.count()
    }

    fn hits_for(&self, path: &str) -> usize {
        self.state.count_for(path)
    }

    fn stop(&self) {
        self.task.abort();
    }
}

impl Drop for FakeSimkl {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct TestDb {
    schema: String,
    admin_pool: PgPool,
    pool: PgPool,
}

impl TestDb {
    async fn new() -> Self {
        let _ = dotenvy::from_filename(".env");
        let management = config::load_management_config(ServerMode::Full)
            .expect("load database config from backend/.env");
        let db_config: DbConfig = management.database.clone();
        let admin_pool = db::connect(&db_config)
            .await
            .expect("connect to PostgreSQL");
        let schema = format!("tosmerl_simkl_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create test schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .connect_with(options)
            .await
            .expect("connect to test schema");
        db::migrate(&pool).await.expect("migrate test schema");
        Self {
            schema,
            admin_pool,
            pool,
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

fn simkl_config(base_url: &str) -> SimklConfig {
    SimklConfig {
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
    }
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
        "ids": {"simkl": id, "slug": "test-movie", "tmdb": "603", "imdb": "tt0133093"},
        "url": "/movies/53992/the-matrix"
    })
}

fn tv_detail(id: i64, status: &str) -> Value {
    json!({
        "title": "Test Show",
        "year": 2020,
        "runtime": 45,
        "overview": "A test show overview.",
        "poster": "15/150134312720467079",
        "fanart": "12/12560269d5c490d440",
        "genres": ["Drama"],
        "ratings": {"simkl": {"rating": 8.2, "votes": 50}},
        "status": status,
        "first_aired": "2020-01-01T00:00:00Z",
        "airs": {"day": "Monday", "time": "09:00 PM", "timezone": "America/New_York"},
        "ids": {"simkl": id, "slug": "test-show", "tmdb": "12345"},
        "url": "/tv/11121/test-show"
    })
}

async fn ttl_seconds_row(db: &TestDb, key: &str) -> (f64, i16, bool, bool) {
    sqlx::query_as::<_, (f64, i16, bool, bool)>(
        r#"
        SELECT EXTRACT(EPOCH FROM (fresh_until - fetched_at))::double precision,
               payload_version, is_negative, payload IS NULL
        FROM simkl_cache WHERE cache_key = $1
        "#,
    )
    .bind(key)
    .fetch_one(&db.pool)
    .await
    .expect("read simkl_cache row")
}

#[tokio::test]
async fn coalesces_100_concurrent_identical_requests_into_one_upstream_call() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/53992",
        FakeReply::json(200, movie_detail(53992, "The Matrix"))
            .with_delay(Duration::from_millis(120)),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");

    let mut tasks = Vec::new();
    for _ in 0..100 {
        let service = Arc::clone(&service);
        tasks.push(tokio::spawn(async move {
            service.title_detail("movie", 53992).await
        }));
    }
    for task in tasks {
        let detail = task.await.expect("join").expect("detail");
        assert_eq!(detail.card.title, "The Matrix");
        assert_eq!(detail.card.simkl_id, "53992");
        assert_eq!(detail.ids.get("tmdb").map(String::as_str), Some("603"));
    }

    assert_eq!(fake.hits_for("/movies/53992"), 1);
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM simkl_cache WHERE cache_key = 'detail:movie:53992'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
    let stored_title: String =
        sqlx::query_scalar("SELECT title FROM titles WHERE type = 'movie' AND simkl_id = 53992")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(stored_title, "The Matrix");
    db.cleanup().await;
}

#[tokio::test]
async fn cache_survives_service_restart_via_postgres() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/53992",
        FakeReply::json(200, movie_detail(53992, "The Matrix")),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");
    let first = service.title_detail("movie", 53992).await.expect("first");
    assert!(!first.card.stale);
    assert_eq!(fake.hits(), 1);
    drop(service);

    // Even if fake Simkl is now broken, the DB row is fresh and survives restart.
    fake.set(
        "/movies/53992",
        FakeReply::json(503, json!({"error": "down"})),
    );
    let restarted = SimklService::new(db.pool.clone(), simkl_config(&fake.base_url))
        .expect("restarted service");
    let second = restarted
        .title_detail("movie", 53992)
        .await
        .expect("detail from DB cache");
    assert_eq!(second.card.title, "The Matrix");
    assert!(!second.card.stale);
    assert_eq!(fake.hits(), 1);
    db.cleanup().await;
}

#[tokio::test]
async fn stale_cache_is_served_when_simkl_is_down() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/70",
        FakeReply::json(200, movie_detail(70, "Stale Movie")),
    );
    let mut config = simkl_config(&fake.base_url);
    config.ttl.detail_finished_seconds = 1;
    let service = SimklService::new(db.pool.clone(), config).expect("service");
    let first = service.title_detail("movie", 70).await.expect("first");
    assert_eq!(first.card.title, "Stale Movie");
    tokio::time::sleep(Duration::from_millis(1200)).await;
    fake.stop();

    let started = Instant::now();
    let stale = service
        .title_detail("movie", 70)
        .await
        .expect("stale detail");
    assert!(stale.card.stale, "expired copy should be served stale");
    assert_eq!(stale.card.title, "Stale Movie");
    assert!(started.elapsed() < Duration::from_secs(2));
    db.cleanup().await;
}

#[tokio::test]
async fn upstream_errors_are_never_cached_and_5xx_retries_at_most_five_times() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/80",
        FakeReply::json(503, json!({"error": "unavailable"})),
    );
    fake.set(
        "/movies/81",
        FakeReply::json(401, json!({"error": "client_id_failed"})),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");

    let result = service.title_detail("movie", 80).await;
    assert!(matches!(result, Err(SimklError::Unavailable(_))));
    assert_eq!(fake.hits_for("/movies/80"), 5);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM simkl_cache")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);

    let auth_result = service.title_detail("movie", 81).await;
    assert!(matches!(auth_result, Err(SimklError::AuthError)));
    assert_eq!(fake.hits_for("/movies/81"), 1);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM simkl_cache")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    db.cleanup().await;
}

#[tokio::test]
async fn daily_429_pauses_calls_until_retry_after_and_short_burst_retries_once() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/90",
        FakeReply::json(429, json!({"error": "user_limit_exceeded", "code": 429}))
            .with_header("Retry-After", "1"),
    );
    fake.set(
        "/movies/91",
        FakeReply::json(200, movie_detail(91, "After Pause")),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");

    let paused = service.title_detail("movie", 90).await;
    match paused {
        Err(SimklError::RateLimited {
            retry_after,
            paused,
        }) => {
            assert_eq!(retry_after, 1);
            assert!(paused);
        }
        other => panic!("expected daily rate limit, got {other:?}"),
    }
    assert!(service.paused_until().is_some());
    assert_eq!(fake.hits_for("/movies/90"), 1);

    let blocked = service.title_detail("movie", 91).await;
    assert!(matches!(blocked, Err(SimklError::RateLimited { .. })));
    assert_eq!(fake.hits_for("/movies/91"), 0);

    tokio::time::sleep(Duration::from_millis(1100)).await;
    let after = service
        .title_detail("movie", 91)
        .await
        .expect("after pause");
    assert_eq!(after.card.title, "After Pause");
    assert_eq!(fake.hits_for("/movies/91"), 1);

    let burst_started = Instant::now();
    fake.set_sequence(
        "/movies/92",
        vec![
            FakeReply::json(429, json!({"error": "rate_limit", "code": 429}))
                .with_header("Retry-After", "60"),
            FakeReply::json(200, movie_detail(92, "After Burst")),
        ],
    );
    let burst = service
        .title_detail("movie", 92)
        .await
        .expect("burst retry succeeds");
    assert_eq!(burst.card.title, "After Burst");
    assert_eq!(fake.hits_for("/movies/92"), 2);
    assert!(
        burst_started.elapsed() >= Duration::from_millis(900),
        "short burst should wait about one second before retrying"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn airing_detail_uses_short_cap_and_finished_detail_uses_long_ttl() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set("/tv/101", FakeReply::json(200, tv_detail(101, "airing")));
    fake.set("/tv/102", FakeReply::json(200, tv_detail(102, "ended")));
    let mut config = simkl_config(&fake.base_url);
    config.airing_max_fresh_seconds = 1800;
    config.next_air_grace_seconds = 900;
    let service = SimklService::new(db.pool.clone(), config).expect("service");

    service
        .title_detail("tv", 101)
        .await
        .expect("airing detail");
    service
        .title_detail("tv", 102)
        .await
        .expect("finished detail");
    let (airing_ttl, version, negative, _) = ttl_seconds_row(&db, "detail:tv:101").await;
    assert_eq!(version, PAYLOAD_VERSION);
    assert!(!negative);
    assert!(
        airing_ttl <= 1800.0 + 1.0,
        "airing freshness should be capped below 6h: {airing_ttl}"
    );
    let (finished_ttl, _, _, _) = ttl_seconds_row(&db, "detail:tv:102").await;
    assert!(
        finished_ttl > 21600.0,
        "finished show should keep the long TTL, got {finished_ttl}"
    );
    assert!(finished_ttl <= 86400.0 + 1.0);
    db.cleanup().await;
}

#[tokio::test]
async fn next_episode_date_crossing_triggers_background_refresh_and_new_season() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    let now = chrono::Utc::now();
    let future = (now + chrono::Duration::milliseconds(1100)).to_rfc3339();
    let old_episode = (now - chrono::Duration::days(7)).to_rfc3339();
    fake.set_sequence(
        "/tv/episodes/201",
        vec![
            FakeReply::json(
                200,
                json!([
                    {"title": "Episode 1", "season": 1, "episode": 1, "aired": true, "date": old_episode, "ids": {"simkl_id": 1}},
                    {"title": "Episode 2", "season": 1, "episode": 2, "aired": false, "date": future, "ids": {"simkl_id": 2}}
                ]),
            ),
            FakeReply::json(
                200,
                json!([
                    {"title": "Episode 1", "season": 1, "episode": 1, "aired": true, "date": old_episode, "ids": {"simkl_id": 1}},
                    {"title": "Episode 2", "season": 1, "episode": 2, "aired": true, "date": old_episode, "ids": {"simkl_id": 2}},
                    {"title": "New Season Episode", "season": 2, "episode": 1, "aired": true, "date": old_episode, "ids": {"simkl_id": 3}}
                ]),
            ),
        ],
    );
    let mut config = simkl_config(&fake.base_url);
    config.airing_max_fresh_seconds = 3600;
    config.next_air_grace_seconds = 0;
    let service = SimklService::new(db.pool.clone(), config).expect("service");

    let first = service.episodes("tv", 201).await.expect("first episodes");
    assert_eq!(first.items.len(), 2);
    assert!(!first.stale);
    let (ttl, _, _, _) = ttl_seconds_row(&db, "episodes:tv:201").await;
    assert!(
        ttl <= 2.0,
        "next unaired episode should cap freshness: {ttl}"
    );

    tokio::time::sleep(Duration::from_millis(1300)).await;
    let stale = service.episodes("tv", 201).await.expect("stale episodes");
    assert!(stale.stale, "expired episodes should be served stale once");
    assert_eq!(stale.items.len(), 2);

    tokio::time::sleep(Duration::from_millis(350)).await;
    let refreshed = service
        .episodes("tv", 201)
        .await
        .expect("refreshed episodes");
    assert!(!refreshed.stale, "background refresh should have completed");
    assert_eq!(refreshed.items.len(), 3);
    assert!(refreshed
        .items
        .iter()
        .any(|episode| episode.season == 2 && episode.episode == 1));
    assert_eq!(fake.hits_for("/tv/episodes/201"), 2);
    db.cleanup().await;
}

#[tokio::test]
async fn unaired_episode_with_passed_date_is_immediately_expired() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    let past = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
    fake.set(
        "/tv/episodes/202",
        FakeReply::json(
            200,
            json!([
                {"title": "Missed", "season": 1, "episode": 1, "aired": false, "date": past, "ids": {"simkl_id": 1}}
            ]),
        ),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");
    let first = service.episodes("tv", 202).await.expect("episodes");
    assert_eq!(first.items.len(), 1);
    let (ttl, _, _, _) = ttl_seconds_row(&db, "episodes:tv:202").await;
    assert!(
        ttl <= 1.0,
        "passed unaired date should be immediately expired: {ttl}"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn admin_refresh_bypasses_ttl_and_updates_detail_and_episodes() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    let old_episode = (chrono::Utc::now() - chrono::Duration::days(7)).to_rfc3339();
    fake.set("/tv/301", FakeReply::json(200, tv_detail(301, "airing")));
    fake.set(
        "/tv/episodes/301",
        FakeReply::json(
            200,
            json!([{"title": "Old Episode", "season": 1, "episode": 1, "aired": true, "date": old_episode, "ids": {"simkl_id": 1}}]),
        ),
    );
    let mut config = simkl_config(&fake.base_url);
    config.airing_max_fresh_seconds = 1800;
    let service = SimklService::new(db.pool.clone(), config).expect("service");
    service.title_detail("tv", 301).await.expect("detail");
    service.episodes("tv", 301).await.expect("episodes");
    assert_eq!(fake.hits(), 2);

    let mut updated_detail = tv_detail(301, "returning");
    updated_detail["title"] = json!("Updated Show");
    fake.set("/tv/301", FakeReply::json(200, updated_detail));
    fake.set(
        "/tv/episodes/301",
        FakeReply::json(
            200,
            json!([{"title": "Refreshed Episode", "season": 1, "episode": 2, "aired": true, "date": old_episode, "ids": {"simkl_id": 2}}]),
        ),
    );
    let outcome = service
        .refresh_title("tv", 301)
        .await
        .expect("admin refresh");
    assert_eq!(outcome["refreshed"], true);
    assert_eq!(fake.hits_for("/tv/301"), 2);
    assert_eq!(fake.hits_for("/tv/episodes/301"), 2);

    let detail = service
        .title_detail("tv", 301)
        .await
        .expect("updated detail");
    assert_eq!(detail.card.title, "Updated Show");
    assert!(!detail.card.stale);
    let episodes = service.episodes("tv", 301).await.expect("updated episodes");
    assert_eq!(episodes.items[0].title, "Refreshed Episode");
    assert_eq!(episodes.items[0].episode, 2);
    db.cleanup().await;
}

#[tokio::test]
async fn negative_not_found_expires_and_cache_version_bump_ignores_old_rows() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/401",
        FakeReply::json(404, json!({"error": "not_found"})),
    );
    let mut config = simkl_config(&fake.base_url);
    config.ttl.not_found_seconds = 1;
    let service = SimklService::new(db.pool.clone(), config.clone()).expect("service");
    let missing = service.title_detail("movie", 401).await;
    assert!(matches!(missing, Err(SimklError::NotFound)));
    let (_, _, negative, payload_null) = ttl_seconds_row(&db, "detail:movie:401").await;
    assert!(negative && payload_null);
    assert_eq!(fake.hits_for("/movies/401"), 1);

    tokio::time::sleep(Duration::from_millis(1100)).await;
    fake.set(
        "/movies/401",
        FakeReply::json(200, movie_detail(401, "Now Exists")),
    );
    let exists = service
        .title_detail("movie", 401)
        .await
        .expect("after negative expiry");
    assert_eq!(exists.card.title, "Now Exists");
    assert_eq!(fake.hits_for("/movies/401"), 2);
    let (_, version, negative, payload_null) = ttl_seconds_row(&db, "detail:movie:401").await;
    assert_eq!(version, PAYLOAD_VERSION);
    assert!(!negative && !payload_null);

    // Bump the stored payload version; a fresh service instance must ignore it.
    sqlx::query("UPDATE simkl_cache SET payload_version = $1 WHERE cache_key = 'detail:movie:401'")
        .bind(PAYLOAD_VERSION + 1)
        .execute(&db.pool)
        .await
        .unwrap();
    drop(service);
    let restarted = SimklService::new(db.pool.clone(), config).expect("restarted");
    let refetched = restarted
        .title_detail("movie", 401)
        .await
        .expect("refetch after version bump");
    assert_eq!(refetched.card.title, "Now Exists");
    assert_eq!(fake.hits_for("/movies/401"), 3);
    let (_, version, _, _) = ttl_seconds_row(&db, "detail:movie:401").await;
    assert_eq!(version, PAYLOAD_VERSION);
    db.cleanup().await;
}

#[tokio::test]
async fn cache_ttl_jitter_row_cap_cleanup_and_clear_work() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    for id in 500..508 {
        fake.set(
            &format!("/movies/{id}"),
            FakeReply::json(200, movie_detail(id, &format!("Movie {id}"))),
        );
    }
    let mut config = simkl_config(&fake.base_url);
    config.cache_max_rows = 5;
    config.ttl.detail_finished_seconds = 3600;
    let service = SimklService::new(db.pool.clone(), config).expect("service");

    let mut ttls = Vec::new();
    for id in 500..506 {
        service
            .title_detail("movie", id)
            .await
            .expect("detail for jitter");
        let (ttl, _, _, _) = ttl_seconds_row(&db, &format!("detail:movie:{id}")).await;
        assert!(ttl <= 3600.0 + 1.0);
        assert!(ttl > 3000.0);
        ttls.push(ttl);
    }
    assert!(
        ttls.iter().any(|ttl| *ttl < 3600.0),
        "jitter should shorten at least one TTL: {ttls:?}"
    );

    for id in 506..508 {
        service.title_detail("movie", id).await.expect("cap detail");
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM simkl_cache")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(rows <= 5 && rows > 0, "row cap should trim cache: {rows}");

    sqlx::query("UPDATE simkl_cache SET fetched_at = now() - interval '3 hours', fresh_until = now() - interval '2 hours', stale_until = now() - interval '1 hour' WHERE cache_key = (SELECT cache_key FROM simkl_cache LIMIT 1)")
        .execute(&db.pool)
        .await
        .unwrap();
    let (removed_memory, removed_db) = service.cleanup_cache().await.expect("cleanup");
    assert!(removed_db >= 1);
    let _ = removed_memory;

    fake.set(
        "/movies/508",
        FakeReply::json(200, movie_detail(508, "After Cleanup")),
    );
    service
        .title_detail("movie", 508)
        .await
        .expect("detail after cleanup");
    let clear = service.clear_cache("all").await.expect("clear all");
    assert!(clear["cleared_db_rows"].as_u64().unwrap() >= 1);
    assert_eq!(service.db_cache_rows().await.unwrap(), 0);
    assert_eq!(service.memory_stats().0, 0);
    db.cleanup().await;
}

#[tokio::test]
async fn redirect_lookup_parses_location_strips_client_id_and_caches() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/redirect",
        FakeReply::json(301, json!({})).with_header(
            "Location",
            "https://simkl.com/anime/37089/cowboy-bebop?client_id=should-not-leak",
        ),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");
    let result = service
        .resolve_external_id("anilist", "1", Some("anime"))
        .await
        .expect("redirect lookup");
    assert_eq!(result.media_type, "anime");
    assert_eq!(result.simkl_id, 37089);
    assert_eq!(
        result.simkl_url,
        "https://simkl.com/anime/37089/cowboy-bebop"
    );
    assert!(!result.simkl_url.contains("client_id"));
    let again = service
        .resolve_external_id("anilist", "1", Some("anime"))
        .await
        .expect("cached redirect");
    assert_eq!(again.simkl_id, 37089);
    assert_eq!(fake.hits_for("/redirect"), 1);
    db.cleanup().await;
}

#[tokio::test]
async fn cancelled_leader_releases_inflight_and_next_request_succeeds() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/900",
        FakeReply::json(200, movie_detail(900, "Slow Movie")).with_delay(Duration::from_secs(5)),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");
    let leader_service = Arc::clone(&service);
    let leader = tokio::spawn(async move { leader_service.title_detail("movie", 900).await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    leader.abort();
    let _ = leader.await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    fake.set(
        "/movies/900",
        FakeReply::json(200, movie_detail(900, "Recovered Movie")),
    );
    let detail = tokio::time::timeout(Duration::from_secs(3), service.title_detail("movie", 900))
        .await
        .expect("inflight entry must not wedge the next request")
        .expect("next request succeeds");
    assert_eq!(detail.card.title, "Recovered Movie");
    db.cleanup().await;
}

#[tokio::test]
async fn l1_cache_hits_are_from_cache_and_do_not_rewrite_titles() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/movies/910",
        FakeReply::json(200, movie_detail(910, "Detail Original")),
    );
    fake.set(
        "/search/movie",
        FakeReply::json(
            200,
            json!([{
                "title": "Search Original",
                "year": 1999,
                "poster": "80/8008234e702d8ed33",
                "overview": "Search overview",
                "genres": ["Action"],
                "ratings": {"simkl": {"rating": 8.0}},
                "status": "released",
                "ids": {"simkl_id": 911, "slug": "search-original", "tmdb": "603"},
                "url": "/movies/911/search-original"
            }]),
        ),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");

    service
        .title_detail("movie", 910)
        .await
        .expect("first detail");
    sqlx::query("UPDATE titles SET title = 'Manual Title', overview = 'Manual Overview' WHERE type = 'movie' AND simkl_id = 910")
        .execute(&db.pool)
        .await
        .unwrap();
    service
        .title_detail("movie", 910)
        .await
        .expect("cached detail");
    let (title, overview): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT title, overview FROM titles WHERE type = 'movie' AND simkl_id = 910",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(title.as_deref(), Some("Manual Title"));
    assert_eq!(overview.as_deref(), Some("Manual Overview"));

    service
        .search("cached search", Some("movie"), None, 1, 24)
        .await
        .expect("first search");
    sqlx::query(
        "UPDATE titles SET title = 'Manual Search Title' WHERE type = 'movie' AND simkl_id = 911",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    service
        .search("cached search", Some("movie"), None, 1, 24)
        .await
        .expect("cached search");
    let title: Option<String> =
        sqlx::query_scalar("SELECT title FROM titles WHERE type = 'movie' AND simkl_id = 911")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(title.as_deref(), Some("Manual Search Title"));
    assert!(service.cache_stats().l1_hits >= 2);
    db.cleanup().await;
}

#[tokio::test]
async fn redirect_lookup_retries_transient_errors_and_negative_caches_not_found() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");

    fake.set_sequence(
        "/redirect",
        vec![
            FakeReply::json(503, json!({"error": "unavailable"})),
            FakeReply::json(301, json!({})).with_header(
                "Location",
                "https://simkl.com/movies/603/the-matrix?client_id=should-not-leak",
            ),
        ],
    );
    let retried = service
        .resolve_external_id("tmdb", "603", Some("movie"))
        .await
        .expect("redirect retries 503");
    assert_eq!(retried.media_type, "movie");
    assert_eq!(retried.simkl_id, 603);
    assert_eq!(fake.hits_for("/redirect"), 2);
    assert!(!retried.simkl_url.contains("client_id"));

    fake.set_sequence(
        "/redirect",
        vec![
            FakeReply::json(429, json!({"error": "rate_limit"})).with_header("Retry-After", "60"),
            FakeReply::json(301, json!({}))
                .with_header("Location", "https://simkl.com/anime/37089/cowboy-bebop"),
        ],
    );
    let started = Instant::now();
    let burst = service
        .resolve_external_id("anilist", "1", Some("anime"))
        .await
        .expect("redirect burst retry");
    assert_eq!(burst.simkl_id, 37089);
    assert!(started.elapsed() >= Duration::from_millis(900));
    assert_eq!(fake.hits_for("/redirect"), 4);
    assert!(service.paused_until().is_none());

    fake.set(
        "/redirect",
        FakeReply::json(404, json!({"error": "not_found"})),
    );
    let first = service.resolve_external_id("tvdb", "999", None).await;
    assert!(matches!(first, Err(SimklError::NotFound)));
    let hits_after_first = fake.hits_for("/redirect");
    let second = service.resolve_external_id("tvdb", "999", None).await;
    assert!(matches!(second, Err(SimklError::NotFound)));
    assert_eq!(fake.hits_for("/redirect"), hits_after_first);
    db.cleanup().await;
}

#[tokio::test]
async fn list_not_found_is_negative_cached_with_not_found_ttl() {
    let db = TestDb::new().await;
    let fake = FakeSimkl::start().await;
    fake.set(
        "/search/movie",
        FakeReply::json(404, json!({"error": "not_found"})),
    );
    let service =
        SimklService::new(db.pool.clone(), simkl_config(&fake.base_url)).expect("service");
    let first = service
        .search("missing movie", Some("movie"), None, 1, 24)
        .await;
    assert!(matches!(first, Err(SimklError::NotFound)));
    assert_eq!(fake.hits_for("/search/movie"), 1);
    let (_, _, negative, payload_null) =
        ttl_seconds_row(&db, "search:movie:missing movie:relevance:1:24").await;
    assert!(negative && payload_null);
    let second = service
        .search("missing movie", Some("movie"), None, 1, 24)
        .await;
    assert!(matches!(second, Err(SimklError::NotFound)));
    assert_eq!(fake.hits_for("/search/movie"), 1);
    db.cleanup().await;
}
