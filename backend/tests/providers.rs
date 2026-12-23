use sqlx::{postgres::PgPoolOptions, PgPool};
use uuid::Uuid;

use tosmerl_server::{
    config::{self, DbConfig, ServerMode},
    db, provider_origins,
    providers::{self, parse_resolve_target, ResolutionMode, ResolveTarget},
};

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
        let admin_pool = db::connect(&db_config).await.expect("connect PostgreSQL");
        let schema = format!("tosmerl_provider_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .connect_with(options)
            .await
            .expect("connect schema");
        db::migrate(&pool).await.expect("migrate");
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

async fn insert_title(
    pool: &PgPool,
    media_type: &str,
    simkl_id: i64,
    tmdb: Option<&str>,
    anilist: Option<&str>,
    watch_links: Option<serde_json::Value>,
) -> Uuid {
    sqlx::query_scalar(
        r#"
        INSERT INTO titles (type, simkl_id, title, tmdb_id, anilist_id, watch_links)
        VALUES ($1, $2, $3, $4, $5, COALESCE($6, '[]'::jsonb))
        RETURNING id
        "#,
    )
    .bind(media_type)
    .bind(simkl_id)
    .bind(format!("Title {simkl_id}"))
    .bind(tmdb)
    .bind(anilist)
    .bind(watch_links)
    .fetch_one(pool)
    .await
    .expect("insert title")
}

#[allow(clippy::too_many_arguments)]
async fn insert_mapping(
    pool: &PgPool,
    provider_id: &str,
    title_id: Uuid,
    season: Option<i32>,
    episode: Option<i32>,
    video_id: &str,
    url: Option<&str>,
    is_trailer: bool,
) -> Uuid {
    sqlx::query_scalar(
        r#"
        INSERT INTO provider_mappings
            (provider_id, title_id, season_number, episode_number, video_id,
             url, source_type, rights_source, is_trailer, enabled)
        VALUES ($1, $2, $3, $4, $5, $6, 'direct', 'test rights', $7, true)
        RETURNING id
        "#,
    )
    .bind(provider_id)
    .bind(title_id)
    .bind(season)
    .bind(episode)
    .bind(video_id)
    .bind(url)
    .bind(is_trailer)
    .fetch_one(pool)
    .await
    .expect("insert mapping")
}

async fn enable_provider(pool: &PgPool, provider_id: &str) {
    sqlx::query("UPDATE providers SET enabled = true, rights_source = 'test rights' WHERE id = $1")
        .bind(provider_id)
        .execute(pool)
        .await
        .expect("enable provider");
}

fn target(
    title_ref: &str,
    media_type: &str,
    season: Option<i32>,
    episode: Option<i32>,
) -> ResolveTarget {
    ResolveTarget {
        title_ref: title_ref.to_string(),
        media_type: media_type.to_string(),
        season,
        episode,
        audio: None,
        start_at: None,
        provider_id: None,
    }
}

#[tokio::test]
async fn registry_matches_frontend_contract_and_origins() {
    let ids: Vec<&str> = providers::all_providers()
        .iter()
        .map(|meta| meta.id)
        .collect();
    assert_eq!(
        ids,
        vec![
            "framextv",
            "anisrc",
            "vidsrc",
            "superembed",
            "youtube",
            "vimeo",
            "internet_archive",
            "personal_library"
        ]
    );
    let framextv = providers::find_provider("framextv").unwrap();
    assert_eq!(framextv.supported_types, &["movie", "tv", "anime"]);
    assert!(framextv.capabilities.progress);
    assert!(framextv.capabilities.seek);
    assert!(framextv.capabilities.resume);
    assert!(framextv.capabilities.subtitles);
    assert_eq!(framextv.allowed_origins, &["https://framextv.app"]);
    assert_eq!(framextv.resolution_mode, ResolutionMode::ExternalId);
    assert!(!framextv.supports_admin_mappings);
    assert_eq!(framextv.default_priority, 10);

    let anisrc = providers::find_provider("anisrc").unwrap();
    assert_eq!(anisrc.name, "AniSrc");
    assert_eq!(anisrc.supported_types, &["anime"]);
    assert_eq!(anisrc.allowed_origins, &["https://anisrc.ru"]);
    assert_eq!(anisrc.resolution_mode, ResolutionMode::ExternalId);
    assert!(anisrc.capabilities.progress);
    assert!(!anisrc.capabilities.seek);
    assert!(!anisrc.capabilities.resume);
    assert!(anisrc.capabilities.subtitles);
    assert!(!anisrc.supports_admin_mappings);
    assert_eq!(anisrc.default_priority, 11);

    let vidsrc = providers::find_provider("vidsrc").unwrap();
    assert_eq!(vidsrc.name, "VidSrc");
    assert_eq!(vidsrc.supported_types, &["movie", "tv"]);
    assert_eq!(vidsrc.allowed_origins, &["https://vidsrc.to"]);
    assert_eq!(vidsrc.resolution_mode, ResolutionMode::ExternalId);
    assert!(!vidsrc.capabilities.progress);
    assert!(!vidsrc.supports_admin_mappings);
    assert!(vidsrc.default_priority > framextv.default_priority);

    let superembed = providers::find_provider("superembed").unwrap();
    assert_eq!(superembed.name, "SuperEmbed");
    assert_eq!(superembed.supported_types, &["movie", "tv"]);
    assert_eq!(
        superembed.allowed_origins,
        &["https://multiembed.mov", "https://streamingnow.mov"]
    );
    assert_eq!(superembed.resolution_mode, ResolutionMode::ExternalId);
    assert!(!superembed.capabilities.progress);
    assert!(!superembed.supports_admin_mappings);
    assert!(superembed.default_priority > framextv.default_priority);

    let youtube = providers::find_provider("youtube").unwrap();
    assert_eq!(
        youtube.allowed_origins,
        &[
            "https://www.youtube-nocookie.com",
            "https://www.youtube.com"
        ]
    );
    let archive = providers::find_provider("internet_archive").unwrap();
    assert!(!archive.capabilities.progress);
    assert!(!archive.capabilities.seek);
    assert_eq!(archive.allowed_origins, &["https://archive.org"]);

    let personal = providers::find_provider("personal_library").unwrap();
    assert_eq!(personal.name, "Personal Library");
    assert_eq!(personal.allowed_origins, &[] as &[&str]);
    assert_eq!(personal.default_priority, 50);
    assert!(personal.supports_admin_mappings);
    assert!(personal.capabilities.progress);
    assert!(personal.capabilities.seek);
    assert!(personal.capabilities.resume);
    assert!(!personal.capabilities.subtitles);
}

#[tokio::test]
async fn framextv_builds_movie_tv_and_anime_urls_from_stored_ids() {
    let db = TestDb::new().await;
    let movie = insert_title(&db.pool, "movie", 1001, Some("603"), None, None).await;
    let tv = insert_title(&db.pool, "tv", 1002, Some("12345"), None, None).await;
    let anime = insert_title(&db.pool, "anime", 1003, Some("30991"), Some("1"), None).await;
    sqlx::query("UPDATE titles SET mal_id = '21' WHERE id = $1")
        .bind(anime)
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(!movie.is_nil() && !tv.is_nil() && !anime.is_nil());

    let movie_resp = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1001", "movie", None, None),
    )
    .await
    .expect("movie resolve");
    assert_eq!(movie_resp.availability, "playable");
    assert_eq!(movie_resp.selected_provider_id.as_deref(), Some("framextv"));
    assert_eq!(movie_resp.sources.len(), 3);
    let source = &movie_resp.sources[0];
    assert_eq!(source.provider_id, "framextv");
    assert_eq!(
        source.url,
        "https://framextv.app/embed/603?type=movie&id=603"
    );
    assert_eq!(source.source_type, "direct");
    assert!(!source.is_trailer);
    assert!(source.capabilities.progress && source.capabilities.seek);
    assert_eq!(source.allowed_origins, vec!["https://framextv.app"]);
    assert_eq!(movie_resp.sources[1].provider_id, "vidsrc");
    assert_eq!(
        movie_resp.sources[1].url,
        "https://vidsrc.to/embed/movie/603"
    );
    assert_eq!(movie_resp.sources[2].provider_id, "superembed");
    assert_eq!(
        movie_resp.sources[2].url,
        "https://multiembed.mov/?video_id=603&tmdb=1"
    );

    let tv_resp = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1002", "tv", Some(2), Some(3)),
    )
    .await
    .expect("tv resolve");
    assert_eq!(
        tv_resp.sources[0].url,
        "https://framextv.app/embed/12345/2/3?type=tv&id=12345&season=2&episode=3"
    );
    assert_eq!(
        tv_resp.sources[1].url,
        "https://vidsrc.to/embed/tv/12345/2/3"
    );
    assert_eq!(
        tv_resp.sources[2].url,
        "https://multiembed.mov/?video_id=12345&tmdb=1&s=2&e=3"
    );

    let anime_resp = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1003", "anime", Some(1), Some(1)),
    )
    .await
    .expect("anime resolve");
    assert_eq!(anime_resp.sources.len(), 2);
    assert_eq!(
        anime_resp.sources[0].url,
        "https://framextv.app/embed/anime/1?type=anime&id=1&season=1&episode=1"
    );
    assert_eq!(anime_resp.sources[1].provider_id, "anisrc");
    assert_eq!(
        anime_resp.sources[1].url,
        "https://anisrc.ru/embed/anime/21/1-sub"
    );
    assert_eq!(
        anime_resp.sources[1].allowed_origins,
        vec!["https://anisrc.ru"]
    );
    assert!(anime_resp.sources[1].capabilities.progress);
    assert!(!anime_resp.sources[1].capabilities.seek);

    let mut dub_target = target("simkl:1003", "anime", Some(1), Some(2));
    dub_target.audio = Some("dub".to_string());
    dub_target.start_at = Some(42);
    let dub_resp =
        providers::resolve_providers(&db.pool, Some("http://localhost:5173"), dub_target)
            .await
            .expect("anime dub resolve");
    let anisrc_dub = dub_resp
        .sources
        .iter()
        .find(|source| source.provider_id == "anisrc")
        .unwrap();
    assert_eq!(
        anisrc_dub.url,
        "https://anisrc.ru/embed/anime/21/2-dub?startAt=42"
    );

    sqlx::query(
        "UPDATE provider_type_defaults SET provider_id = 'anisrc' WHERE media_type = 'anime'",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let default_resp = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1003", "anime", Some(1), Some(1)),
    )
    .await
    .expect("anime default resolve");
    assert_eq!(default_resp.selected_provider_id.as_deref(), Some("anisrc"));
    db.cleanup().await;
}

#[tokio::test]
async fn vidsrc_and_superembed_use_tmdb_with_imdb_fallback() {
    let db = TestDb::new().await;
    insert_title(&db.pool, "movie", 1701, Some("603"), None, None).await;
    let imdb_title = insert_title(&db.pool, "movie", 1702, None, None, None).await;
    sqlx::query("UPDATE titles SET imdb_id = 'tt0133093' WHERE id = $1")
        .bind(imdb_title)
        .execute(&db.pool)
        .await
        .unwrap();
    insert_title(&db.pool, "anime", 1703, Some("30991"), None, None).await;

    let movie = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1701", "movie", None, None),
    )
    .await
    .expect("movie resolve");
    let vidsrc = movie
        .sources
        .iter()
        .find(|source| source.provider_id == "vidsrc")
        .unwrap();
    assert_eq!(vidsrc.url, "https://vidsrc.to/embed/movie/603");
    assert_eq!(vidsrc.allowed_origins, vec!["https://vidsrc.to"]);
    assert!(!vidsrc.capabilities.progress);
    let superembed = movie
        .sources
        .iter()
        .find(|source| source.provider_id == "superembed")
        .unwrap();
    assert_eq!(
        superembed.url,
        "https://multiembed.mov/?video_id=603&tmdb=1"
    );
    assert_eq!(
        superembed.allowed_origins,
        vec!["https://multiembed.mov", "https://streamingnow.mov"]
    );

    let imdb = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1702", "movie", None, None),
    )
    .await
    .expect("imdb fallback resolve");
    let vidsrc = imdb
        .sources
        .iter()
        .find(|source| source.provider_id == "vidsrc")
        .unwrap();
    assert_eq!(vidsrc.url, "https://vidsrc.to/embed/movie/tt0133093");
    let superembed = imdb
        .sources
        .iter()
        .find(|source| source.provider_id == "superembed")
        .unwrap();
    assert_eq!(superembed.url, "https://multiembed.mov/?video_id=tt0133093");

    let anime = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1703", "anime", Some(1), Some(1)),
    )
    .await
    .expect("anime resolve");
    assert!(anime
        .sources
        .iter()
        .all(|source| source.provider_id == "framextv"));
    db.cleanup().await;
}

#[tokio::test]
async fn missing_ids_fall_through_and_where_to_watch_or_not_available() {
    let db = TestDb::new().await;
    insert_title(&db.pool, "movie", 1101, None, None, None).await;
    insert_title(
        &db.pool,
        "movie",
        1102,
        None,
        None,
        Some(serde_json::json!([
            {"label": "Streaming Service", "url": "https://watch.example.com/title"},
            {"label": "Bad Link", "url": "javascript:alert(1)"}
        ])),
    )
    .await;
    insert_title(&db.pool, "anime", 1103, Some("30991"), None, None).await;

    let no_source = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1101", "movie", None, None),
    )
    .await
    .expect("resolve");
    assert_eq!(no_source.availability, "not_available");
    assert!(no_source.sources.is_empty());
    assert!(no_source.selected_provider_id.is_none());

    let where_to_watch = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1102", "movie", None, None),
    )
    .await
    .expect("resolve");
    assert_eq!(where_to_watch.availability, "where_to_watch");
    assert_eq!(where_to_watch.where_to_watch.len(), 1);
    assert_eq!(where_to_watch.where_to_watch[0].name, "Streaming Service");
    assert_eq!(
        where_to_watch.where_to_watch[0].url,
        "https://watch.example.com/title"
    );

    let anime_missing = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1103", "anime", None, None),
    )
    .await
    .expect("resolve");
    assert_eq!(anime_missing.availability, "not_available");
    assert!(anime_missing.sources.is_empty());
    db.cleanup().await;
}

#[tokio::test]
async fn mappings_respect_priority_slots_passthrough_and_trailers() {
    let db = TestDb::new().await;
    enable_provider(&db.pool, "youtube").await;
    enable_provider(&db.pool, "vimeo").await;
    enable_provider(&db.pool, "internet_archive").await;
    let title = insert_title(&db.pool, "tv", 1201, None, None, None).await;
    insert_mapping(
        &db.pool,
        "youtube",
        title,
        Some(1),
        Some(1),
        "dQw4w9WgXcQ",
        None,
        false,
    )
    .await;
    insert_mapping(
        &db.pool,
        "vimeo",
        title,
        Some(1),
        Some(1),
        "12345",
        None,
        false,
    )
    .await;
    let archive_url = "https://archive.org/download/test/video.mp4";
    insert_mapping(
        &db.pool,
        "internet_archive",
        title,
        Some(2),
        Some(1),
        "ignored-id",
        Some(archive_url),
        false,
    )
    .await;
    insert_mapping(
        &db.pool,
        "youtube",
        title,
        None,
        None,
        "trailer1234",
        None,
        true,
    )
    .await;

    let s1e1 = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1201", "tv", Some(1), Some(1)),
    )
    .await
    .expect("resolve");
    assert_eq!(s1e1.availability, "playable");
    assert_eq!(s1e1.selected_provider_id.as_deref(), Some("youtube"));
    let playable: Vec<_> = s1e1.sources.iter().filter(|s| !s.is_trailer).collect();
    assert_eq!(playable.len(), 2);
    assert_eq!(playable[0].provider_id, "youtube");
    assert_eq!(playable[1].provider_id, "vimeo");
    let yt_url = url::Url::parse(&playable[0].url).unwrap();
    assert_eq!(
        yt_url.origin().ascii_serialization(),
        "https://www.youtube-nocookie.com"
    );
    assert_eq!(yt_url.path(), "/embed/dQw4w9WgXcQ");
    assert!(playable[0].capabilities.progress);
    assert!(!playable[0].capabilities.subtitles);
    let vimeo = &playable[1];
    assert_eq!(vimeo.url, "https://player.vimeo.com/video/12345?controls=1");

    let trailers: Vec<_> = s1e1.sources.iter().filter(|s| s.is_trailer).collect();
    assert_eq!(trailers.len(), 1);
    assert_eq!(trailers[0].provider_id, "youtube");
    assert_eq!(trailers[0].video_id.as_deref(), Some("trailer1234"));

    let s2e1 = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1201", "tv", Some(2), Some(1)),
    )
    .await
    .expect("resolve");
    let playable: Vec<_> = s2e1.sources.iter().filter(|s| !s.is_trailer).collect();
    assert_eq!(playable.len(), 1);
    assert_eq!(playable[0].provider_id, "internet_archive");
    assert_eq!(playable[0].url, archive_url);
    assert!(!playable[0].capabilities.progress);
    assert!(!playable[0].capabilities.resume);

    // Unknown slots have only the title-level trailer, no playable source.
    let s3 = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1201", "tv", Some(3), Some(1)),
    )
    .await
    .expect("resolve");
    assert_eq!(s3.availability, "not_available");
    assert!(s3.selected_provider_id.is_none());
    assert!(s3.sources.iter().all(|source| source.is_trailer));
    db.cleanup().await;
}

#[tokio::test]
async fn blocked_and_disabled_providers_are_skipped_and_filter_errors_are_stable() {
    let db = TestDb::new().await;
    let title = insert_title(&db.pool, "movie", 1301, Some("603"), None, None).await;
    let blocked_title = insert_title(&db.pool, "movie", 1302, Some("604"), None, None).await;
    sqlx::query(
        "INSERT INTO provider_title_blocks (provider_id, title_id, reason) VALUES ('framextv', $1, 'rights block')",
    )
    .bind(blocked_title)
    .execute(&db.pool)
    .await
    .unwrap();

    let blocked = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1302", "movie", None, None),
    )
    .await
    .expect("blocked resolve");
    assert_eq!(blocked.availability, "playable");
    assert!(blocked
        .sources
        .iter()
        .all(|source| source.provider_id != "framextv"));
    assert_eq!(blocked.selected_provider_id.as_deref(), Some("vidsrc"));

    sqlx::query(
        "UPDATE providers SET enabled = false WHERE id IN ('framextv', 'vidsrc', 'superembed')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let disabled = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1301", "movie", None, None),
    )
    .await
    .expect("disabled resolve");
    assert!(disabled.sources.is_empty());

    let mut filtered = target("simkl:1301", "movie", None, None);
    filtered.provider_id = Some("framextv".to_string());
    let error = providers::resolve_providers(&db.pool, Some("http://localhost:5173"), filtered)
        .await
        .expect_err("disabled provider filter must error");
    assert_eq!(error.code(), "PROVIDER_DISABLED");
    assert_eq!(error.status_code(), axum::http::StatusCode::FORBIDDEN);

    let mut unknown = target("simkl:1301", "movie", None, None);
    unknown.provider_id = Some("nope".to_string());
    let error = providers::resolve_providers(&db.pool, None, unknown)
        .await
        .expect_err("unknown provider");
    assert_eq!(error.code(), "PROVIDER_NOT_FOUND");
    assert_eq!(error.status_code(), axum::http::StatusCode::NOT_FOUND);

    let parsed = parse_resolve_target("simkl:1301", "movie", None, None, None, None, None)
        .expect("parse valid target");
    assert_eq!(parsed.title_ref, "simkl:1301");
    let bad_ref = parse_resolve_target("simkl:01", "movie", None, None, None, None, None)
        .expect_err("invalid ref");
    assert_eq!(bad_ref.code(), "TITLE_REF_INVALID");
    let bad_slot = parse_resolve_target("simkl:1301", "tv", Some("1"), None, None, None, None)
        .expect_err("season without episode");
    assert_eq!(bad_slot.code(), "VALIDATION_ERROR");
    let bad_audio = parse_resolve_target(
        "simkl:1301",
        "anime",
        Some("1"),
        Some("1"),
        Some("raw"),
        None,
        None,
    )
    .expect_err("invalid audio");
    assert_eq!(bad_audio.code(), "INVALID_QUERY");
    let bad_start = parse_resolve_target(
        "simkl:1301",
        "anime",
        Some("1"),
        Some("1"),
        Some("sub"),
        Some("-1"),
        None,
    )
    .expect_err("invalid start_at");
    assert_eq!(bad_start.code(), "INVALID_QUERY");
    let _ = title;
    db.cleanup().await;
}

#[tokio::test]
async fn enabled_origins_and_csp_include_framextv_media_src_and_no_wildcards() {
    let db = TestDb::new().await;
    let origins = provider_origins::enabled_provider_origins(&db.pool)
        .await
        .expect("enabled origins");
    assert_eq!(
        origins,
        vec![
            "https://framextv.app",
            "https://anisrc.ru",
            "https://vidsrc.to",
            "https://multiembed.mov",
            "https://streamingnow.mov"
        ]
    );
    let csp = provider_origins::build_csp("test-nonce", &origins);
    assert!(csp.contains("style-src 'self' 'nonce-test-nonce'"));
    assert!(csp.contains("font-src 'self'"));
    assert!(csp.contains("img-src 'self' data: https://simkl.in"));
    assert!(csp.contains(
        "frame-src https://framextv.app https://anisrc.ru https://vidsrc.to https://multiembed.mov https://streamingnow.mov"
    ));
    assert!(csp.contains(
        "media-src 'self' blob: https://framextv.app https://anisrc.ru https://vidsrc.to https://multiembed.mov https://streamingnow.mov"
    ));
    assert!(!csp.contains('*'));

    enable_provider(&db.pool, "internet_archive").await;
    enable_provider(&db.pool, "youtube").await;
    let origins = provider_origins::enabled_provider_origins(&db.pool)
        .await
        .expect("enabled origins");
    assert!(origins.contains(&"https://archive.org".to_string()));
    assert!(origins.contains(&"https://www.youtube-nocookie.com".to_string()));
    assert!(origins.contains(&"https://www.youtube.com".to_string()));
    let csp = provider_origins::build_csp("n", &origins);
    assert!(csp.contains("media-src 'self' blob:"));
    assert!(csp.contains("https://archive.org"));
    assert!(csp.contains("frame-src "));
    assert!(!csp.contains('*'));
    db.cleanup().await;
}

#[tokio::test]
async fn same_simkl_id_selects_title_row_by_media_type() {
    let db = TestDb::new().await;
    insert_title(&db.pool, "movie", 1401, Some("111"), None, None).await;
    insert_title(&db.pool, "tv", 1401, Some("222"), None, None).await;

    let tv = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1401", "tv", Some(1), Some(2)),
    )
    .await
    .expect("tv resolve");
    assert_eq!(tv.availability, "playable");
    assert_eq!(
        tv.sources[0].url,
        "https://framextv.app/embed/222/1/2?type=tv&id=222&season=1&episode=2"
    );

    let movie = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1401", "movie", None, None),
    )
    .await
    .expect("movie resolve");
    assert_eq!(
        movie.sources[0].url,
        "https://framextv.app/embed/111?type=movie&id=111"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn personal_library_mapping_resolves_direct_html5_url_playable() {
    let db = TestDb::new().await;
    enable_provider(&db.pool, "personal_library").await;
    let title = insert_title(&db.pool, "movie", 1501, None, None, None).await;
    let url = "https://media.example.com/owned/movie.mp4";
    insert_mapping(
        &db.pool,
        "personal_library",
        title,
        None,
        None,
        "owned-movie",
        Some(url),
        false,
    )
    .await;
    let response = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1501", "movie", None, None),
    )
    .await
    .expect("personal library resolve");
    assert_eq!(response.availability, "playable");
    assert_eq!(
        response.selected_provider_id.as_deref(),
        Some("personal_library")
    );
    assert_eq!(response.sources.len(), 1);
    let source = &response.sources[0];
    assert_eq!(source.provider_id, "personal_library");
    assert_eq!(source.url, url);
    assert_eq!(source.source_type, "direct");
    assert!(source.capabilities.progress);
    assert!(source.capabilities.seek);
    assert!(source.capabilities.resume);
    assert!(!source.capabilities.subtitles);
    assert!(source.allowed_origins.is_empty());
    db.cleanup().await;
}

#[tokio::test]
async fn disabled_provider_url_mapping_feeds_where_to_watch_and_validates_urls() {
    let db = TestDb::new().await;
    let title = insert_title(&db.pool, "movie", 1601, None, None, None).await;
    let url = "https://player.vimeo.com/video/12345";
    insert_mapping(
        &db.pool,
        "vimeo",
        title,
        None,
        None,
        "12345",
        Some(url),
        false,
    )
    .await;
    let response = providers::resolve_providers(
        &db.pool,
        Some("http://localhost:5173"),
        target("simkl:1601", "movie", None, None),
    )
    .await
    .expect("where to watch resolve");
    assert_eq!(response.availability, "where_to_watch");
    assert!(response.sources.is_empty());
    assert_eq!(response.where_to_watch.len(), 1);
    assert_eq!(response.where_to_watch[0].name, "Vimeo");
    assert_eq!(response.where_to_watch[0].url, url);
    assert_eq!(response.where_to_watch[0].source, "provider_mapping");

    assert!(providers::validate_mapping_url(
        "personal_library",
        "https://media.example.com/owned.mp4"
    )
    .is_ok());
    assert!(providers::validate_mapping_url("personal_library", "/media/owned.mp4").is_ok());
    assert!(
        providers::validate_mapping_url("personal_library", "http://example.com/a.mp4").is_err()
    );
    assert!(providers::validate_mapping_url("personal_library", "javascript:alert(1)").is_err());
    assert!(providers::validate_mapping_url("youtube", "https://evil.example/embed/x").is_err());
    assert!(providers::validate_mapping_url("personal_library", "//evil.example/a.mp4").is_err());
    db.cleanup().await;
}
