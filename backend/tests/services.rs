use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tosmerl_server::{
    accounts,
    config::{self, ServerMode},
    db,
    services::{self, categories, favorites, progress, sync, tokens, ServiceError},
    time::format_timestamp,
};
use uuid::Uuid;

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
        let db_config = management.database.clone();
        let admin_pool = db::connect(&db_config)
            .await
            .expect("connect to PostgreSQL");
        let schema = format!("tosmerl_services_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin_pool)
            .await
            .expect("create isolated test schema");
        let options = db_config
            .connect_options()
            .options([("search_path", schema.clone())]);
        let pool = PgPoolOptions::new()
            .max_connections(5)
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

fn unique(prefix: &str) -> String {
    let id = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &id[..8])
}

async fn make_user(pool: &PgPool) -> Uuid {
    let username = unique("svc");
    accounts::create_user(pool, "test", &username, None)
        .await
        .expect("create test user")
        .id
}

fn actor<'a>(label: &'a str) -> tokens::TokenActor<'a> {
    tokens::TokenActor {
        actor_type: "user",
        actor_user_id: None,
        actor_label: label,
        ip: None,
    }
}

#[test]
fn title_ref_parsing_rules() {
    assert_eq!(services::parse_title_ref("simkl:1").unwrap(), 1);
    assert_eq!(
        services::parse_title_ref("simkl:1959961").unwrap(),
        1_959_961
    );
    assert_eq!(
        services::parse_title_ref("simkl:9223372036854775807").unwrap(),
        i64::MAX
    );
    assert_eq!(services::format_title_ref(42), "simkl:42");

    for invalid in [
        "",
        "simkl:",
        "simkl:0",
        "simkl:01",
        "simkl:-1",
        "simkl:+1",
        "simkl:abc",
        "SIMKL:1",
        "simkl: 1",
        "simkl:1 ",
        "tmdb:1",
        "simkl:9223372036854775808",
        "simkl:10000000000000000000",
        "simkl:123456789012345678901",
    ] {
        assert!(
            matches!(
                services::parse_title_ref(invalid),
                Err(ServiceError::TitleRefInvalid(_))
            ),
            "{invalid} must be rejected"
        );
    }
    let long = format!("simkl:{}", "1".repeat(64));
    assert!(matches!(
        services::parse_title_ref(&long),
        Err(ServiceError::TitleRefInvalid(_))
    ));
}

#[test]
fn timestamp_parsing_requires_timezone_and_truncates_to_micros() {
    let parsed = services::parse_rfc3339_micros("2026-12-22T12:00:00.123456789Z", "ts").unwrap();
    assert_eq!(format_timestamp(parsed), "2026-12-22T12:00:00.123Z");
    assert_eq!(parsed.timestamp_subsec_micros(), 123_456);
    let offset = services::parse_rfc3339_micros("2026-12-22T19:00:00.123456+07:00", "ts").unwrap();
    assert_eq!(offset.timestamp_subsec_micros(), 123_456);
    assert_eq!(format_timestamp(offset), "2026-12-22T12:00:00.123Z");
    for invalid in ["2026-12-22T12:00:00", "not-a-date", "2026-13-01T00:00:00Z"] {
        assert!(
            services::parse_rfc3339_micros(invalid, "ts").is_err(),
            "{invalid} must be invalid"
        );
    }
}

#[test]
fn category_name_normalization() {
    assert_eq!(
        services::normalize_category_name("  Watch later  ").unwrap(),
        "Watch later"
    );
    let fifty = "ក".repeat(50);
    assert_eq!(services::normalize_category_name(&fifty).unwrap(), fifty);
    assert!(services::normalize_category_name(&"a".repeat(51)).is_err());
    assert!(services::normalize_category_name("   ").is_err());
    assert!(services::normalize_category_name("").is_err());

    // Unicode NFC before trim/length checks: decomposed combining input
    // normalizes to its composed form and counts as the composed length.
    let decomposed = "Cafe\u{301}";
    let composed = "Caf\u{e9}";
    assert_eq!(
        services::normalize_category_name(decomposed).unwrap(),
        composed
    );
    assert_eq!(
        services::normalize_category_name(&format!("  {decomposed}  ")).unwrap(),
        composed
    );
    assert_eq!(
        services::normalize_token_name(decomposed).unwrap(),
        composed
    );
    let fifty_decomposed = "e\u{301}".repeat(50);
    let fifty_composed = "\u{e9}".repeat(50);
    assert_eq!(
        services::normalize_category_name(&fifty_decomposed).unwrap(),
        fifty_composed
    );
    assert!(services::normalize_category_name(&"e\u{301}".repeat(51)).is_err());
    assert!(services::normalize_token_name(&"e\u{301}".repeat(51)).is_err());
}

#[test]
fn watched_computation_at_ninety_percent() {
    assert!(progress::compute_watched(Some(90.0), Some(100.0), None));
    assert!(progress::compute_watched(Some(900.0), Some(1000.0), None));
    assert!(!progress::compute_watched(Some(89.99), Some(100.0), None));
    assert!(progress::compute_watched(Some(0.0), None, Some(true)));
    assert!(!progress::compute_watched(
        Some(90.0),
        Some(100.0),
        Some(false)
    ));
    assert!(!progress::compute_watched(None, None, None));
    assert!(!progress::compute_watched(Some(500.0), None, None));
    assert!(progress::compute_watched(None, None, Some(true)));
}

#[test]
fn cursor_encode_decode_tamper_filter_and_expiry() {
    let user = Uuid::new_v4();
    let entity = Uuid::new_v4();
    let position = sync::CursorPosition {
        change_at: DateTime::from_timestamp_micros(1_767_000_000_123_456).unwrap(),
        entity_id: entity,
        is_deleted: true,
    };
    let now = Utc::now();
    let cursor = sync::encode_cursor("favorites", "fp-a", &position, now).unwrap();
    let decoded = sync::decode_cursor(&cursor, "favorites", "fp-a", now).unwrap();
    assert_eq!(decoded, position);

    assert!(matches!(
        sync::decode_cursor(&cursor, "categories", "fp-a", now),
        Err(ServiceError::InvalidCursor)
    ));
    assert!(matches!(
        sync::decode_cursor(&cursor, "favorites", "fp-b", now),
        Err(ServiceError::InvalidCursor)
    ));

    // Tampering with any base64 character breaks the checksum or format.
    let mut tampered: Vec<char> = cursor.chars().collect();
    let last = tampered.len() - 1;
    tampered[last] = if tampered[last] == 'A' { 'B' } else { 'A' };
    let tampered: String = tampered.into_iter().collect();
    assert!(matches!(
        sync::decode_cursor(&tampered, "favorites", "fp-a", now),
        Err(ServiceError::InvalidCursor)
    ));
    assert!(matches!(
        sync::decode_cursor("not-a-cursor", "favorites", "fp-a", now),
        Err(ServiceError::InvalidCursor)
    ));
    assert!(matches!(
        sync::decode_cursor("", "favorites", "fp-a", now),
        Err(ServiceError::InvalidCursor)
    ));

    // 24h expiry: issued two days ago, decode now fails.
    let old = sync::encode_cursor(
        "progress",
        &format!("u={user}"),
        &position,
        now - ChronoDuration::days(2),
    )
    .unwrap();
    assert!(matches!(
        sync::decode_cursor(&old, "progress", &format!("u={user}"), now),
        Err(ServiceError::InvalidCursor)
    ));

    // Fingerprint functions change when filters change.
    let base = sync::FavoriteSyncFilter {
        media_type: Some("movie".to_string()),
        category_id: None,
        uncategorized: false,
        updated_since: None,
    };
    let fp = sync::favorites_fingerprint(user, &base);
    let changed_type = sync::FavoriteSyncFilter {
        media_type: Some("tv".to_string()),
        ..base.clone()
    };
    assert_ne!(fp, sync::favorites_fingerprint(user, &changed_type));
    let changed_since = sync::FavoriteSyncFilter {
        updated_since: Some(now),
        ..base.clone()
    };
    assert_ne!(fp, sync::favorites_fingerprint(user, &changed_since));
    assert_ne!(fp, sync::favorites_fingerprint(Uuid::new_v4(), &base));
}

#[tokio::test]
async fn category_rules_default_immutability_conflict_and_reorder() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;

    let categories = categories::list_categories(&db.pool, user_id)
        .await
        .unwrap();
    assert_eq!(categories.len(), 1);
    let default = &categories[0];
    assert!(default.is_default);
    assert_eq!(default.name, "Default");
    assert_eq!(default.sort_order, 0);

    let custom = categories::create_category(&db.pool, user_id, "  Watch later  ")
        .await
        .unwrap();
    assert_eq!(custom.name, "Watch later");
    assert!(!custom.is_default);
    assert_eq!(custom.sort_order, 1);

    let duplicate = categories::create_category(&db.pool, user_id, "WATCH LATER").await;
    assert!(matches!(duplicate, Err(ServiceError::CategoryNameConflict)));
    let reserved = categories::create_category(&db.pool, user_id, "default").await;
    assert!(matches!(reserved, Err(ServiceError::CategoryNameConflict)));
    let invalid = categories::create_category(&db.pool, user_id, "   ").await;
    assert!(matches!(invalid, Err(ServiceError::Validation { .. })));
    let too_long = categories::create_category(&db.pool, user_id, &"a".repeat(51)).await;
    assert!(matches!(too_long, Err(ServiceError::Validation { .. })));

    // Default is immutable for update and delete.
    let rename_default = categories::update_category(
        &db.pool,
        user_id,
        default.id,
        categories::CategoryPatch {
            name: Some("Renamed".to_string()),
            sort_order: None,
        },
    )
    .await;
    assert!(matches!(
        rename_default,
        Err(ServiceError::CategoryDefaultImmutable)
    ));
    let reorder_default = categories::update_category(
        &db.pool,
        user_id,
        default.id,
        categories::CategoryPatch {
            name: None,
            sort_order: Some(3),
        },
    )
    .await;
    assert!(matches!(
        reorder_default,
        Err(ServiceError::CategoryDefaultImmutable)
    ));
    let delete_default = categories::delete_category(&db.pool, user_id, default.id).await;
    assert!(matches!(
        delete_default,
        Err(ServiceError::CategoryDefaultImmutable)
    ));

    let second = categories::create_category(&db.pool, user_id, "Second")
        .await
        .unwrap();
    let third = categories::create_category(&db.pool, user_id, "Third")
        .await
        .unwrap();

    // Update requires at least one field and validates ranges.
    let empty_patch = categories::update_category(
        &db.pool,
        user_id,
        custom.id,
        categories::CategoryPatch::default(),
    )
    .await;
    assert!(matches!(empty_patch, Err(ServiceError::Validation { .. })));
    let bad_sort = categories::update_category(
        &db.pool,
        user_id,
        custom.id,
        categories::CategoryPatch {
            name: None,
            sort_order: Some(-1),
        },
    )
    .await;
    assert!(matches!(bad_sort, Err(ServiceError::Validation { .. })));

    let renamed = categories::update_category(
        &db.pool,
        user_id,
        custom.id,
        categories::CategoryPatch {
            name: Some("Later".to_string()),
            sort_order: Some(5),
        },
    )
    .await
    .unwrap();
    assert_eq!(renamed.name, "Later");
    assert_eq!(renamed.sort_order, 5);

    let conflict = categories::update_category(
        &db.pool,
        user_id,
        second.id,
        categories::CategoryPatch {
            name: Some("later".to_string()),
            sort_order: None,
        },
    )
    .await;
    assert!(matches!(conflict, Err(ServiceError::CategoryNameConflict)));

    // Unknown category.
    let missing = categories::update_category(
        &db.pool,
        user_id,
        Uuid::new_v4(),
        categories::CategoryPatch {
            name: Some("Nope".to_string()),
            sort_order: None,
        },
    )
    .await;
    assert!(matches!(missing, Err(ServiceError::CategoryNotFound)));

    // Reorder: exact active set, Default first.
    let wrong_set =
        categories::reorder_categories(&db.pool, user_id, &[default.id, custom.id]).await;
    assert!(matches!(
        wrong_set,
        Err(ServiceError::CategoryOrderInvalid(_))
    ));
    let wrong_first = categories::reorder_categories(
        &db.pool,
        user_id,
        &[custom.id, default.id, second.id, third.id],
    )
    .await;
    assert!(matches!(
        wrong_first,
        Err(ServiceError::CategoryOrderInvalid(_))
    ));
    let with_foreign = categories::reorder_categories(
        &db.pool,
        user_id,
        &[default.id, custom.id, second.id, Uuid::new_v4()],
    )
    .await;
    assert!(matches!(
        with_foreign,
        Err(ServiceError::CategoryOrderInvalid(_))
    ));
    let duplicate_ids = categories::reorder_categories(
        &db.pool,
        user_id,
        &[default.id, custom.id, custom.id, second.id],
    )
    .await;
    assert!(matches!(
        duplicate_ids,
        Err(ServiceError::CategoryOrderInvalid(_))
    ));

    let ordered = categories::reorder_categories(
        &db.pool,
        user_id,
        &[default.id, third.id, second.id, custom.id],
    )
    .await
    .unwrap();
    let names: Vec<&str> = ordered.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["Default", "Third", "Second", "Later"]);
    let sort_orders: Vec<i32> = ordered.iter().map(|c| c.sort_order).collect();
    assert_eq!(sort_orders, vec![0, 1, 2, 3]);

    // Delete removes only the category.
    categories::delete_category(&db.pool, user_id, second.id)
        .await
        .unwrap();
    let after_delete = categories::list_categories(&db.pool, user_id)
        .await
        .unwrap();
    assert!(!after_delete.iter().any(|c| c.id == second.id));
    let delete_again = categories::delete_category(&db.pool, user_id, second.id).await;
    assert!(matches!(delete_again, Err(ServiceError::CategoryNotFound)));

    db.cleanup().await;
}

#[tokio::test]
async fn nfc_normalized_category_and_token_names_are_equivalent() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    let username = unique("nfc");
    let token_user = accounts::create_user(&db.pool, "test", &username, None)
        .await
        .unwrap();
    accounts::set_api_access(&db.pool, "test", &username, true)
        .await
        .unwrap();
    let a = actor(&username);

    let composed = "Caf\u{e9}";
    let decomposed = "Cafe\u{301}";
    let category = categories::create_category(&db.pool, user_id, composed)
        .await
        .unwrap();
    assert_eq!(category.name, composed);
    let duplicate = categories::create_category(&db.pool, user_id, decomposed).await;
    assert!(
        matches!(duplicate, Err(ServiceError::CategoryNameConflict)),
        "NFC-equivalent category name must conflict"
    );
    // Another user gets their own Default; NFC duplicate check remains per user.
    let other_user = make_user(&db.pool).await;
    let other_category = categories::create_category(&db.pool, other_user, decomposed)
        .await
        .unwrap();
    assert_eq!(other_category.name, composed);

    // Token names are NFC-normalized on create and rename too.
    let created = tokens::create_token(
        &db.pool,
        token_user.id,
        &format!("  {decomposed}  "),
        None,
        30,
        true,
        &a,
        "user.token.create",
    )
    .await
    .unwrap();
    assert_eq!(created.meta.name, composed);
    let renamed = tokens::rename_token(
        &db.pool,
        token_user.id,
        created.meta.id,
        "Rene\u{301}",
        &a,
        "user.token.rename",
    )
    .await
    .unwrap();
    assert_eq!(renamed.name, "Ren\u{e9}");

    db.cleanup().await;
}

#[tokio::test]
async fn category_limit_is_100_including_default() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    for index in 0..99 {
        categories::create_category(&db.pool, user_id, &format!("cat-{index}"))
            .await
            .expect("create under limit");
    }
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM favorite_categories WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(count, 100);
    let over = categories::create_category(&db.pool, user_id, "one-too-many").await;
    assert!(matches!(over, Err(ServiceError::CategoryLimitReached)));
    db.cleanup().await;
}

#[tokio::test]
async fn favorite_lifecycle_memberships_tombstones_and_touch() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    let other_user = make_user(&db.pool).await;

    let default_id = categories::list_categories(&db.pool, user_id)
        .await
        .unwrap()[0]
        .id;
    let custom = categories::create_category(&db.pool, user_id, "Custom")
        .await
        .unwrap();
    let other_category = categories::create_category(&db.pool, other_user, "Foreign")
        .await
        .unwrap();

    let created = favorites::put_favorite(&db.pool, user_id, "simkl:100", "movie")
        .await
        .unwrap();
    assert_eq!(created.simkl_id, 100);
    assert_eq!(created.media_type, "movie");
    assert_eq!(created.ids["simkl"], "100");
    assert_eq!(created.category_ids, vec![default_id]);
    let title_id = created.title_id;

    // Identity-only title row in this mode: no external IDs stored.
    let (imdb, tmdb): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT imdb_id, tmdb_id FROM titles WHERE id = $1")
            .bind(title_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(imdb.is_none() && tmdb.is_none());

    // Existing same type returns unchanged favorite without resetting categories.
    categories::delete_category(&db.pool, user_id, custom.id)
        .await
        .ok();
    let custom = categories::create_category(&db.pool, user_id, "Custom2")
        .await
        .unwrap();
    favorites::set_favorite_categories(&db.pool, user_id, "simkl:100", &[custom.id])
        .await
        .unwrap();
    let existing = favorites::put_favorite(&db.pool, user_id, "simkl:100", "movie")
        .await
        .unwrap();
    assert_eq!(existing.id, created.id);
    assert_eq!(existing.category_ids, vec![custom.id]);

    // Conflicting type.
    let conflict = favorites::put_favorite(&db.pool, user_id, "simkl:100", "tv").await;
    assert!(matches!(conflict, Err(ServiceError::TitleTypeConflict)));

    // Replace memberships atomically; invalid category changes nothing.
    let before = favorites::put_favorite(&db.pool, user_id, "simkl:100", "movie")
        .await
        .unwrap();
    let foreign = favorites::set_favorite_categories(
        &db.pool,
        user_id,
        "simkl:100",
        &[custom.id, other_category.id],
    )
    .await;
    assert!(matches!(foreign, Err(ServiceError::CategoryNotFound)));
    let unchanged = favorites::put_favorite(&db.pool, user_id, "simkl:100", "movie")
        .await
        .unwrap();
    assert_eq!(unchanged.category_ids, before.category_ids);
    assert_eq!(unchanged.updated_at, before.updated_at);

    let duplicates =
        favorites::set_favorite_categories(&db.pool, user_id, "simkl:100", &[custom.id, custom.id])
            .await;
    assert!(matches!(duplicates, Err(ServiceError::Validation { .. })));
    let too_many =
        favorites::set_favorite_categories(&db.pool, user_id, "simkl:100", &vec![custom.id; 101])
            .await;
    assert!(matches!(too_many, Err(ServiceError::Validation { .. })));

    // Empty array = uncategorized.
    let empty = favorites::set_favorite_categories(&db.pool, user_id, "simkl:100", &[])
        .await
        .unwrap();
    assert!(empty.category_ids.is_empty());
    let (uncat, has_more) = favorites::list_favorites_website(
        &db.pool,
        user_id,
        &favorites::FavoriteListFilter {
            uncategorized: true,
            ..Default::default()
        },
        24,
        0,
    )
    .await
    .unwrap();
    assert!(!has_more);
    assert_eq!(uncat.len(), 1);
    assert_eq!(uncat[0].id, created.id);

    // Website list filters.
    let (movies, _) = favorites::list_favorites_website(
        &db.pool,
        user_id,
        &favorites::FavoriteListFilter {
            media_type: Some("movie".to_string()),
            ..Default::default()
        },
        24,
        0,
    )
    .await
    .unwrap();
    assert_eq!(movies.len(), 1);
    let (tvs, _) = favorites::list_favorites_website(
        &db.pool,
        user_id,
        &favorites::FavoriteListFilter {
            media_type: Some("tv".to_string()),
            ..Default::default()
        },
        24,
        0,
    )
    .await
    .unwrap();
    assert!(tvs.is_empty());
    let other_cat = favorites::list_favorites_website(
        &db.pool,
        user_id,
        &favorites::FavoriteListFilter {
            category_id: Some(Uuid::new_v4()),
            ..Default::default()
        },
        24,
        0,
    )
    .await;
    assert!(matches!(other_cat, Err(ServiceError::CategoryNotFound)));

    // Deleting a category removes memberships, bumps favorite updated_at and
    // never deletes favorites.
    favorites::set_favorite_categories(&db.pool, user_id, "simkl:100", &[custom.id])
        .await
        .unwrap();
    let (before_delete, _) = favorites::list_favorites_website(
        &db.pool,
        user_id,
        &favorites::FavoriteListFilter {
            category_id: Some(custom.id),
            ..Default::default()
        },
        24,
        0,
    )
    .await
    .unwrap();
    assert_eq!(before_delete.len(), 1);
    let updated_before = before_delete[0].updated_at;
    tokio::time::sleep(Duration::from_millis(2)).await;
    categories::delete_category(&db.pool, user_id, custom.id)
        .await
        .unwrap();
    let after = favorites::put_favorite(&db.pool, user_id, "simkl:100", "movie")
        .await
        .unwrap();
    assert!(after.category_ids.is_empty());
    assert!(
        after.updated_at > updated_before,
        "deleting a category must bump affected favorites"
    );
    let (all, _) = favorites::list_favorites_website(
        &db.pool,
        user_id,
        &favorites::FavoriteListFilter::default(),
        24,
        0,
    )
    .await
    .unwrap();
    assert_eq!(all.len(), 1);

    // Delete favorite records a tombstone; re-add clears it.
    favorites::delete_favorite(&db.pool, user_id, "simkl:100")
        .await
        .unwrap();
    let delete_missing = favorites::delete_favorite(&db.pool, user_id, "simkl:100").await;
    assert!(matches!(
        delete_missing,
        Err(ServiceError::FavoriteNotFound)
    ));
    let tombstone_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sync_tombstones WHERE user_id = $1 AND entity_type = 'favorite'",
    )
    .bind(user_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(tombstone_count, 1);
    let readded = favorites::put_favorite(&db.pool, user_id, "simkl:100", "movie")
        .await
        .unwrap();
    assert_eq!(readded.category_ids, vec![default_id]);
    let tombstone_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sync_tombstones WHERE user_id = $1 AND entity_type = 'favorite'",
    )
    .bind(user_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(tombstone_after, 0);

    db.cleanup().await;
}

#[tokio::test]
async fn continue_view_returns_only_latest_progress_per_title() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    favorites::put_favorite(&db.pool, user_id, "simkl:620", "tv")
        .await
        .unwrap();
    let now = Utc::now();

    progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            620,
            "tv",
            Some(1),
            Some(1),
            Some(10.0),
            Some(100.0),
            Some(now - ChronoDuration::seconds(20)),
        ),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            620,
            "tv",
            Some(1),
            Some(2),
            Some(20.0),
            Some(100.0),
            Some(now - ChronoDuration::seconds(10)),
        ),
    )
    .await
    .unwrap();

    let continue_filter = progress::ProgressWebsiteFilter {
        view: progress::ProgressView::Continue,
        media_type: None,
        title_ref: None,
    };
    let (continue_list, _) =
        progress::list_progress_website(&db.pool, user_id, &continue_filter, 24, 0)
            .await
            .unwrap();
    assert_eq!(continue_list.len(), 1);
    assert_eq!(continue_list[0].simkl_id, 620);
    assert_eq!(continue_list[0].episode, Some(2));

    // Once the latest episode is watched, the service hands the watched series
    // row to the route, which resolves it to the next unwatched episode.
    tokio::time::sleep(Duration::from_millis(5)).await;
    progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            620,
            "tv",
            Some(1),
            Some(2),
            Some(95.0),
            Some(100.0),
            Some(now - ChronoDuration::seconds(5)),
        ),
    )
    .await
    .unwrap();
    let (continue_list, _) =
        progress::list_progress_website(&db.pool, user_id, &continue_filter, 24, 0)
            .await
            .unwrap();
    assert_eq!(continue_list.len(), 1);
    assert_eq!(continue_list[0].simkl_id, 620);
    assert_eq!(continue_list[0].episode, Some(2));
    assert!(continue_list[0].watched);

    // History still lists every episode.
    let (history, _) = progress::list_progress_website(
        &db.pool,
        user_id,
        &progress::ProgressWebsiteFilter {
            view: progress::ProgressView::History,
            media_type: Some("tv".to_string()),
            title_ref: Some("simkl:620".to_string()),
        },
        24,
        0,
    )
    .await
    .unwrap();
    assert_eq!(history.len(), 2);

    db.cleanup().await;
}

#[tokio::test]
async fn favorite_put_via_service_keeps_existing_title_metadata_ids() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    favorites::put_favorite(&db.pool, user_id, "simkl:150", "movie")
        .await
        .unwrap();
    sqlx::query(
        "UPDATE titles SET imdb_id = 'tt150', tmdb_id = '150', anilist_id = '9' WHERE type = 'movie' AND simkl_id = 150",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let record = favorites::put_favorite(&db.pool, user_id, "simkl:150", "movie")
        .await
        .unwrap();
    assert_eq!(record.ids["imdb"], "tt150");
    assert_eq!(record.ids["tmdb"], "150");
    assert_eq!(record.ids["anilist"], "9");
    // No extra metadata is stored by the service.
    let (title, overview): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT title, overview FROM titles WHERE type = 'movie' AND simkl_id = 150",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(title.is_none() && overview.is_none());
    db.cleanup().await;
}

fn progress_input(
    simkl_id: i64,
    media_type: &str,
    season: Option<i32>,
    episode: Option<i32>,
    position: Option<f64>,
    duration: Option<f64>,
    client_ts: Option<DateTime<Utc>>,
) -> progress::ProgressInput {
    progress::ProgressInput {
        title_ref: format!("simkl:{simkl_id}"),
        media_type: media_type.to_string(),
        season,
        episode,
        position_seconds: position,
        duration_seconds: duration,
        watched: None,
        client_updated_at: client_ts,
        provider_id: None,
        base_updated_at: None,
    }
}

#[tokio::test]
async fn progress_stale_future_equal_ninety_percent_and_manual_watch() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    let now = Utc::now();
    let base_ts = services::truncate_micros(now, "ts").unwrap() - ChronoDuration::seconds(10);

    let first = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            600,
            "tv",
            Some(1),
            Some(1),
            Some(0.0),
            Some(100.0),
            Some(base_ts),
        ),
    )
    .await
    .unwrap();
    assert!(first.applied);
    assert!(!first.progress.watched);
    assert!(first.progress.watched_at.is_none());
    let progress_id = first.progress.id;

    // Stale timestamp ignored with current record.
    let stale = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            600,
            "tv",
            Some(1),
            Some(1),
            Some(50.0),
            Some(100.0),
            Some(base_ts - ChronoDuration::seconds(5)),
        ),
    )
    .await
    .unwrap();
    assert!(!stale.applied);
    assert_eq!(stale.progress.id, progress_id);
    assert_eq!(stale.progress.position_seconds, Some(0.0));
    assert_eq!(stale.progress.updated_at, first.progress.updated_at);

    // Equal timestamp with identical payload is accepted as a no-op.
    let equal_same = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            600,
            "tv",
            Some(1),
            Some(1),
            Some(0.0),
            Some(100.0),
            Some(base_ts),
        ),
    )
    .await
    .unwrap();
    assert!(equal_same.applied);
    assert_eq!(equal_same.progress.updated_at, first.progress.updated_at);

    // Equal timestamp with a changed payload is ignored as stale.
    let equal_changed = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            600,
            "tv",
            Some(1),
            Some(1),
            Some(10.0),
            Some(100.0),
            Some(base_ts),
        ),
    )
    .await
    .unwrap();
    assert!(!equal_changed.applied);
    assert_eq!(equal_changed.progress.position_seconds, Some(0.0));

    // Newer timestamp updates; 90% marks watched when watched is omitted.
    let at_899 = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            600,
            "tv",
            Some(1),
            Some(1),
            Some(899.0),
            Some(1000.0),
            Some(base_ts + ChronoDuration::seconds(1)),
        ),
    )
    .await
    .unwrap();
    assert!(at_899.applied);
    assert!(!at_899.progress.watched);

    let at_90 = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            600,
            "tv",
            Some(1),
            Some(1),
            Some(900.0),
            Some(1000.0),
            Some(base_ts + ChronoDuration::seconds(2)),
        ),
    )
    .await
    .unwrap();
    assert!(at_90.applied);
    assert!(at_90.progress.watched);
    assert!(at_90.progress.watched_at.is_some());

    // Explicit false overrides the 90% rule (manual unwatch).
    let mut unwatch = progress_input(
        600,
        "tv",
        Some(1),
        Some(1),
        Some(900.0),
        Some(1000.0),
        Some(base_ts + ChronoDuration::seconds(3)),
    );
    unwatch.watched = Some(false);
    let unwatched = progress::put_progress(&db.pool, user_id, unwatch)
        .await
        .unwrap();
    assert!(unwatched.applied);
    assert!(!unwatched.progress.watched);
    assert!(unwatched.progress.watched_at.is_none());

    // Explicit true marks watched at position 0.
    let mut explicit = progress_input(
        600,
        "tv",
        Some(1),
        Some(1),
        Some(0.0),
        None,
        Some(base_ts + ChronoDuration::seconds(4)),
    );
    explicit.watched = Some(true);
    let marked = progress::put_progress(&db.pool, user_id, explicit)
        .await
        .unwrap();
    assert!(marked.progress.watched);

    // Website manual "Mark as watched": null position/duration, server stamp.
    let mut manual = progress::ProgressInput {
        title_ref: "simkl:601".to_string(),
        media_type: "movie".to_string(),
        season: None,
        episode: None,
        position_seconds: None,
        duration_seconds: None,
        watched: Some(true),
        client_updated_at: None,
        provider_id: Some("framextv".to_string()),
        base_updated_at: None,
    };
    let manual_result = progress::put_progress(&db.pool, user_id, manual.clone())
        .await
        .unwrap();
    assert!(manual_result.applied);
    assert!(manual_result.progress.watched);
    assert!(manual_result.progress.position_seconds.is_none());
    assert!(manual_result.progress.duration_seconds.is_none());
    assert_eq!(
        manual_result.progress.last_provider_id.as_deref(),
        Some("framextv")
    );

    // Provider-less update keeps the stored provider and rejects blank ids.
    manual.client_updated_at = Some(Utc::now());
    manual.provider_id = None;
    manual.watched = Some(false);
    // Put a fresh timestamp explicitly newer.
    let newer_manual = progress::ProgressInput {
        client_updated_at: Some(Utc::now() + ChronoDuration::milliseconds(1)),
        ..manual.clone()
    };
    let updated = progress::put_progress(&db.pool, user_id, newer_manual)
        .await
        .unwrap();
    assert!(!updated.progress.watched);
    assert_eq!(
        updated.progress.last_provider_id.as_deref(),
        Some("framextv")
    );
    let blank_provider = progress::put_progress(
        &db.pool,
        user_id,
        progress::ProgressInput {
            provider_id: Some("   ".to_string()),
            ..manual.clone()
        },
    )
    .await;
    assert!(matches!(
        blank_provider,
        Err(ServiceError::Validation { .. })
    ));

    // Future timestamp > 5 minutes rejected; within 5 minutes accepted.
    let future = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            602,
            "movie",
            None,
            None,
            Some(1.0),
            Some(100.0),
            Some(Utc::now() + ChronoDuration::minutes(6)),
        ),
    )
    .await;
    assert!(matches!(future, Err(ServiceError::ClientTimestampFuture)));
    let slightly_future = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            602,
            "movie",
            None,
            None,
            Some(1.0),
            Some(100.0),
            Some(Utc::now() + ChronoDuration::minutes(4)),
        ),
    )
    .await
    .unwrap();
    assert!(slightly_future.applied);

    // Validation errors.
    for (input, field) in [
        (
            progress_input(610, "movie", Some(1), None, Some(1.0), None, Some(now)),
            "season",
        ),
        (
            progress_input(610, "tv", Some(1), None, Some(1.0), None, Some(now)),
            "episode",
        ),
        (
            progress_input(610, "tv", Some(10000), Some(1), Some(1.0), None, Some(now)),
            "season",
        ),
        (
            progress_input(610, "tv", Some(0), Some(0), Some(1.0), None, Some(now)),
            "episode",
        ),
        (
            progress_input(610, "movie", None, None, Some(-1.0), None, Some(now)),
            "position_seconds",
        ),
        (
            progress_input(610, "movie", None, None, Some(1.0), Some(0.0), Some(now)),
            "duration_seconds",
        ),
        (
            progress_input(
                610,
                "movie",
                None,
                None,
                Some(101.6),
                Some(100.0),
                Some(now),
            ),
            "position_seconds",
        ),
        (
            progress_input(610, "movie", None, None, None, Some(100.0), Some(now)),
            "position_seconds",
        ),
        (
            progress_input(610, "horror", None, None, Some(1.0), None, Some(now)),
            "type",
        ),
    ] {
        let error = progress::put_progress(&db.pool, user_id, input)
            .await
            .unwrap_err();
        match error {
            ServiceError::Validation {
                field: Some(actual),
                ..
            } => assert_eq!(actual, field),
            other => panic!("expected validation error for {field}, got {other:?}"),
        }
    }
    let bad_ref = progress::put_progress(
        &db.pool,
        user_id,
        progress::ProgressInput {
            title_ref: "bad".to_string(),
            ..progress_input(610, "movie", None, None, Some(1.0), None, Some(now))
        },
    )
    .await;
    assert!(matches!(bad_ref, Err(ServiceError::TitleRefInvalid(_))));

    // Type conflict across progress rows for the same simkl id.
    let conflict = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(600, "movie", None, None, Some(1.0), None, Some(now)),
    )
    .await;
    assert!(matches!(conflict, Err(ServiceError::TitleTypeConflict)));

    // Specials season 0 is valid.
    let special = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(
            611,
            "tv",
            Some(0),
            Some(1),
            Some(1.0),
            Some(100.0),
            Some(now),
        ),
    )
    .await
    .unwrap();
    assert_eq!(special.progress.season, Some(0));

    // Website list views.
    let (continue_list, _) = progress::list_progress_website(
        &db.pool,
        user_id,
        &progress::ProgressWebsiteFilter {
            view: progress::ProgressView::Continue,
            media_type: None,
            title_ref: None,
        },
        24,
        0,
    )
    .await
    .unwrap();
    // In-progress rows stay in continue; watched series rows are candidates so
    // the route can advance them to the next episode; watched movies drop out.
    assert!(continue_list.iter().any(|item| item.simkl_id == 602
        && !item.watched
        && item.position_seconds.unwrap_or(0.0) > 0.0));
    assert!(continue_list.iter().any(|item| item.simkl_id == 611
        && !item.watched
        && item.position_seconds.unwrap_or(0.0) > 0.0));
    assert!(continue_list
        .iter()
        .any(|item| item.simkl_id == 600 && item.watched));
    assert!(!continue_list.iter().any(|item| item.simkl_id == 601));

    let (history, _) = progress::list_progress_website(
        &db.pool,
        user_id,
        &progress::ProgressWebsiteFilter {
            view: progress::ProgressView::History,
            media_type: Some("movie".to_string()),
            title_ref: Some("simkl:602".to_string()),
        },
        24,
        0,
    )
    .await
    .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].simkl_id, 602);
    let bad_title_ref = progress::list_progress_website(
        &db.pool,
        user_id,
        &progress::ProgressWebsiteFilter {
            view: progress::ProgressView::History,
            media_type: None,
            title_ref: Some("nope".to_string()),
        },
        24,
        0,
    )
    .await;
    assert!(matches!(
        bad_title_ref,
        Err(ServiceError::InvalidQuery("title_ref"))
    ));

    // Delete writes tombstone; repeat is not found.
    progress::delete_progress(&db.pool, user_id, progress_id)
        .await
        .unwrap();
    let tombstone: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sync_tombstones WHERE user_id = $1 AND entity_type = 'watch_progress' AND entity_id = $2",
    )
    .bind(user_id)
    .bind(progress_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(tombstone, 1);
    let again = progress::delete_progress(&db.pool, user_id, progress_id).await;
    assert!(matches!(again, Err(ServiceError::ProgressNotFound)));
    let other_user = make_user(&db.pool).await;
    let foreign = progress::delete_progress(&db.pool, other_user, manual_result.progress.id).await;
    assert!(matches!(foreign, Err(ServiceError::ProgressNotFound)));

    db.cleanup().await;
}

#[tokio::test]
async fn progress_base_revision_rejects_stale_device_and_allows_manual_episode_switch() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;
    let now = Utc::now();

    let ep1 = progress::put_progress(
        &db.pool,
        user_id,
        progress_input(620, "tv", Some(1), Some(1), Some(10.0), Some(100.0), Some(now)),
    )
    .await
    .unwrap();
    assert!(ep1.applied);
    let ep1_rev = DateTime::parse_from_rfc3339(&format_timestamp(ep1.progress.updated_at))
        .unwrap()
        .with_timezone(&Utc);

    // Explicitly switching to another episode uses the title revision the client
    // saw, so the write is accepted instead of bouncing back.
    let ep2 = progress::ProgressInput {
        base_updated_at: Some(ep1_rev),
        ..progress_input(
            620,
            "tv",
            Some(1),
            Some(2),
            Some(5.0),
            Some(100.0),
            Some(now + ChronoDuration::seconds(5)),
        )
    };
    let ep2 = progress::put_progress(&db.pool, user_id, ep2)
        .await
        .unwrap();
    assert!(ep2.applied);
    assert_eq!(ep2.progress.episode, Some(2));

    // A device still holding the older ep1 revision is rejected and receives the
    // newer ep2 record instead of overwriting it.
    let stale = progress::ProgressInput {
        base_updated_at: Some(ep1_rev),
        ..progress_input(
            620,
            "tv",
            Some(1),
            Some(1),
            Some(20.0),
            Some(100.0),
            Some(now + ChronoDuration::seconds(10)),
        )
    };
    let stale = progress::put_progress(&db.pool, user_id, stale)
        .await
        .unwrap();
    assert!(!stale.applied);
    assert_eq!(stale.progress.season, Some(1));
    assert_eq!(stale.progress.episode, Some(2));
    assert_eq!(stale.progress.position_seconds, Some(5.0));

    // Once the client follows the returned revision, its next write applies.
    let ep2_rev = DateTime::parse_from_rfc3339(&format_timestamp(stale.progress.updated_at))
        .unwrap()
        .with_timezone(&Utc);
    let followed = progress::ProgressInput {
        base_updated_at: Some(ep2_rev),
        ..progress_input(
            620,
            "tv",
            Some(1),
            Some(1),
            Some(20.0),
            Some(100.0),
            Some(now + ChronoDuration::seconds(15)),
        )
    };
    let followed = progress::put_progress(&db.pool, user_id, followed)
        .await
        .unwrap();
    assert!(followed.applied);
    assert_eq!(followed.progress.episode, Some(1));

    db.cleanup().await;
}

#[tokio::test]
async fn token_service_lifecycle_authentication_limits_and_audit() {
    let db = TestDb::new().await;
    let username = unique("toksvc");
    let user = accounts::create_user(&db.pool, "test", &username, None)
        .await
        .unwrap();
    let a = actor(&username);

    // Public API disabled / access disabled checks.
    let public_off = tokens::create_token(
        &db.pool,
        user.id,
        "t",
        None,
        30,
        false,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(public_off, Err(ServiceError::PublicApiDisabled)));
    let access_off = tokens::create_token(
        &db.pool,
        user.id,
        "t",
        None,
        30,
        true,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(access_off, Err(ServiceError::ApiAccessDisabled)));
    assert!(!tokens::get_api_access_enabled(&db.pool, user.id)
        .await
        .unwrap());

    accounts::set_api_access(&db.pool, "test", &username, true)
        .await
        .unwrap();
    assert!(tokens::get_api_access_enabled(&db.pool, user.id)
        .await
        .unwrap());

    // Validation.
    let bad_expiry = tokens::create_token(
        &db.pool,
        user.id,
        "t",
        None,
        31,
        true,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(bad_expiry, Err(ServiceError::Validation { .. })));
    let bad_scope = tokens::create_token(
        &db.pool,
        user.id,
        "t",
        Some(vec!["admin:write".to_string()]),
        30,
        true,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(bad_scope, Err(ServiceError::Validation { .. })));
    let empty_scopes = tokens::create_token(
        &db.pool,
        user.id,
        "t",
        Some(vec![]),
        30,
        true,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(empty_scopes, Err(ServiceError::Validation { .. })));
    let bad_name = tokens::create_token(
        &db.pool,
        user.id,
        &"n".repeat(51),
        None,
        30,
        true,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(bad_name, Err(ServiceError::Validation { .. })));

    // Default scopes are the read-only set.
    let first = tokens::create_token(
        &db.pool,
        user.id,
        "  first  ",
        None,
        30,
        true,
        &a,
        "user.token.create",
    )
    .await
    .unwrap();
    assert!(first.token.starts_with("tml_"));
    assert_eq!(first.token.len(), 47);
    assert!(tokens::is_valid_token_format(&first.token));
    assert_eq!(first.meta.name, "first");
    assert_eq!(first.meta.prefix, first.token[..12]);
    assert_eq!(
        first.meta.scopes,
        vec![
            "profile:read",
            "favorites:read",
            "categories:read",
            "progress:read"
        ]
    );
    assert_eq!(first.meta.status, "active");
    let stored_hash: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM api_tokens WHERE id = $1")
            .bind(first.meta.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        stored_hash,
        tosmerl_server::crypto::hash_token(&first.token)
    );

    // Canonical scope ordering and dedupe.
    let custom = tokens::create_token(
        &db.pool,
        user.id,
        "custom",
        Some(vec![
            "progress:write".to_string(),
            "profile:read".to_string(),
            "profile:read".to_string(),
        ]),
        90,
        true,
        &a,
        "user.token.create",
    )
    .await
    .unwrap();
    assert_eq!(custom.meta.scopes, vec!["profile:read", "progress:write"]);

    // Create until the five-active-token limit.
    let mut token_ids = vec![first.meta.id, custom.meta.id];
    for index in 0..3 {
        let created = tokens::create_token(
            &db.pool,
            user.id,
            &format!("extra-{index}"),
            Some(vec!["profile:read".to_string()]),
            365,
            true,
            &a,
            "user.token.create",
        )
        .await
        .unwrap();
        token_ids.push(created.meta.id);
    }
    let over = tokens::create_token(
        &db.pool,
        user.id,
        "sixth",
        None,
        30,
        true,
        &a,
        "user.token.create",
    )
    .await;
    assert!(matches!(over, Err(ServiceError::TokenLimitReached)));

    // Authenticate valid token.
    let principal = tokens::authenticate_token(&db.pool, &first.token)
        .await
        .unwrap();
    assert_eq!(principal.user_id, user.id);
    assert_eq!(principal.username, username);
    assert_eq!(principal.credential_id, first.meta.id);
    assert_eq!(principal.token_name, "first");
    assert_eq!(principal.auth_kind, "personal_token");
    assert_eq!(
        principal.scopes,
        vec![
            "profile:read",
            "favorites:read",
            "categories:read",
            "progress:read"
        ]
    );
    assert!(principal.has_scope("profile:read"));
    assert!(!principal.has_scope("favorites:write"));

    // Normalize/Rename/Revoke own token with audit.
    let renamed = tokens::rename_token(
        &db.pool,
        user.id,
        first.meta.id,
        " renamed ",
        &a,
        "user.token.rename",
    )
    .await
    .unwrap();
    assert_eq!(renamed.name, "renamed");
    let other_user = make_user(&db.pool).await;
    let foreign_rename = tokens::rename_token(
        &db.pool,
        other_user,
        first.meta.id,
        "x",
        &a,
        "user.token.rename",
    )
    .await;
    assert!(matches!(foreign_rename, Err(ServiceError::TokenNotFound)));
    let foreign_revoke =
        tokens::revoke_own_token(&db.pool, other_user, first.meta.id, &a, "user.token.revoke")
            .await;
    assert!(matches!(foreign_revoke, Err(ServiceError::TokenNotFound)));

    tokens::revoke_own_token(&db.pool, user.id, first.meta.id, &a, "user.token.revoke")
        .await
        .unwrap();
    // Idempotent repeat still audits.
    tokens::revoke_own_token(&db.pool, user.id, first.meta.id, &a, "user.token.revoke")
        .await
        .unwrap();
    let revoked = tokens::authenticate_token(&db.pool, &first.token).await;
    assert!(matches!(revoked, Err(ServiceError::TokenRevoked)));
    let rename_revoked = tokens::rename_token(
        &db.pool,
        user.id,
        first.meta.id,
        "x",
        &a,
        "user.token.rename",
    )
    .await;
    assert!(matches!(rename_revoked, Err(ServiceError::TokenNotFound)));

    // Revoking frees a slot for another active token.
    let expired = tokens::create_token(
        &db.pool,
        user.id,
        "expired",
        None,
        30,
        true,
        &a,
        "user.token.create",
    )
    .await
    .unwrap();
    sqlx::query(
        "UPDATE api_tokens SET created_at = now() - interval '2 days', expires_at = now() - interval '1 hour' WHERE id = $1",
    )
    .bind(expired.meta.id)
    .execute(&db.pool)
    .await
    .unwrap();
    let expired_auth = tokens::authenticate_token(&db.pool, &expired.token).await;
    assert!(matches!(expired_auth, Err(ServiceError::TokenExpired)));
    let listed = tokens::list_tokens(&db.pool, user.id).await.unwrap();
    let expired_meta = listed.iter().find(|t| t.id == expired.meta.id).unwrap();
    assert_eq!(expired_meta.status, "expired");

    // Expired tokens do not count as active; replaced slot is available.
    let replacement = tokens::create_token(
        &db.pool,
        user.id,
        "replacement",
        None,
        30,
        true,
        &a,
        "user.token.create",
    );
    assert!(replacement.await.is_ok());
    let _ = token_ids;

    // Malformed token format.
    let malformed = tokens::authenticate_token(&db.pool, "not-a-token").await;
    assert!(matches!(malformed, Err(ServiceError::TokenInvalid)));
    let unknown = format!("tml_{}", "A".repeat(43));
    let unknown_auth = tokens::authenticate_token(&db.pool, &unknown).await;
    assert!(matches!(unknown_auth, Err(ServiceError::TokenInvalid)));

    // API access toggle blocks existing tokens; disabled user returns USER_DISABLED.
    accounts::set_api_access(&db.pool, "test", &username, false)
        .await
        .unwrap();
    let blocked = tokens::authenticate_token(&db.pool, &custom.token).await;
    assert!(matches!(blocked, Err(ServiceError::ApiAccessDisabled)));
    accounts::set_api_access(&db.pool, "test", &username, true)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(user.id)
        .execute(&db.pool)
        .await
        .unwrap();
    let disabled_auth = tokens::authenticate_token(&db.pool, &custom.token).await;
    assert!(matches!(disabled_auth, Err(ServiceError::UserDisabled)));

    // Token use counters + throttled last_used_at.
    tokens::record_token_use(&db.pool, custom.meta.id)
        .await
        .unwrap();
    let (count, last_used): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT request_count, last_used_at FROM api_tokens WHERE id = $1")
            .bind(custom.meta.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    let first_used = last_used.expect("last_used_at set");
    tokens::record_token_use(&db.pool, custom.meta.id)
        .await
        .unwrap();
    let (count, last_used): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT request_count, last_used_at FROM api_tokens WHERE id = $1")
            .bind(custom.meta.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(count, 2);
    assert_eq!(
        last_used,
        Some(first_used),
        "last_used_at throttled within 60s"
    );

    // Admin revoke helper.
    let admin_actor = actor("admin");
    tokens::revoke_token_admin(&db.pool, custom.meta.id, &admin_actor, "admin.token.revoke")
        .await
        .unwrap();
    let admin_again =
        tokens::revoke_token_admin(&db.pool, custom.meta.id, &admin_actor, "admin.token.revoke")
            .await;
    assert!(admin_again.is_ok());
    let missing_admin =
        tokens::revoke_token_admin(&db.pool, Uuid::new_v4(), &admin_actor, "admin.token.revoke")
            .await;
    assert!(matches!(missing_admin, Err(ServiceError::TokenNotFound)));

    // Audit records exist and contain no raw token or token material.
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE actor_user_id = $1 OR target_user_id = $1 ORDER BY id",
    )
    .bind(user.id)
    .fetch_all(&db.pool)
    .await
    .unwrap();
    for expected in [
        "user.token.create",
        "user.token.rename",
        "user.token.revoke",
        "admin.token.revoke",
    ] {
        assert!(
            actions.iter().any(|a| a == expected),
            "missing audit {expected}"
        );
    }
    let metadata_text: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(metadata::text, ''), '') FROM audit_logs WHERE target_user_id = $1",
    )
    .bind(user.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    for created in [&first, &custom, &expired] {
        assert!(!metadata_text.contains(&created.token));
    }
    assert!(!metadata_text.contains("tml_"));
    let audit_hashes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE metadata::text ILIKE '%token_hash%' OR metadata::text ILIKE '%display_prefix%' OR metadata::text LIKE '%tml\\_%' ESCAPE '\\'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(audit_hashes, 0);

    db.cleanup().await;
}

#[tokio::test]
async fn activities_and_sync_service_updated_since_tombstones_and_cursor() {
    let db = TestDb::new().await;
    let user_id = make_user(&db.pool).await;

    favorites::put_favorite(&db.pool, user_id, "simkl:900", "movie")
        .await
        .unwrap();
    let activities = sync::get_activities(&db.pool, user_id).await.unwrap();
    assert!(activities.favorites.is_some());
    assert!(activities.categories.is_some());
    assert!(activities.progress.is_none());
    let baseline = activities.favorites.unwrap();

    favorites::delete_favorite(&db.pool, user_id, "simkl:900")
        .await
        .unwrap();
    let activities_after = sync::get_activities(&db.pool, user_id).await.unwrap();
    let after_delete = activities_after.favorites.unwrap();
    assert!(after_delete >= baseline);

    // updated_since is inclusive: tombstone shows when bound equals deleted_at.
    let page = sync::list_favorites_sync(
        &db.pool,
        user_id,
        &sync::FavoriteSyncFilter {
            updated_since: Some(after_delete),
            ..Default::default()
        },
        None,
        50,
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    match &page.items[0] {
        sync::FavoriteSyncItem::Tombstone(tombstone) => {
            assert_eq!(tombstone.simkl_id, 900);
            assert_eq!(tombstone.deleted_at, after_delete);
        }
        other => panic!("expected tombstone, got {other:?}"),
    }
    let json = page.items[0].to_external_json();
    assert_eq!(json["deleted"], true);
    assert_eq!(json["title_ref"], "simkl:900");
    assert_eq!(json["type"], "movie");
    assert!(json.get("deleted_at").is_some());
    assert!(json.get("updated_at").is_some());

    // Without updated_since, tombstones are excluded.
    let active_only = sync::list_favorites_sync(
        &db.pool,
        user_id,
        &sync::FavoriteSyncFilter::default(),
        None,
        50,
    )
    .await
    .unwrap();
    assert!(active_only.items.is_empty());

    // Add multiple active favorites and page through with limit 2.
    for id in 901..=904 {
        favorites::put_favorite(&db.pool, user_id, &format!("simkl:{id}"), "movie")
            .await
            .unwrap();
    }
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let page = sync::list_favorites_sync(
            &db.pool,
            user_id,
            &sync::FavoriteSyncFilter::default(),
            cursor.as_deref(),
            2,
        )
        .await
        .unwrap();
        pages += 1;
        for item in &page.items {
            if let sync::FavoriteSyncItem::Active(record) = item {
                seen.push(record.simkl_id);
            }
        }
        assert_eq!(page.has_more, page.next_cursor.is_some());
        if !page.has_more {
            assert!(page.next_cursor.is_none());
            break;
        }
        cursor = page.next_cursor;
        assert!(pages < 10);
    }
    seen.sort();
    assert_eq!(seen, vec![901, 902, 903, 904]);

    // Mixed active + tombstone paging with updated_since.
    favorites::delete_favorite(&db.pool, user_id, "simkl:902")
        .await
        .unwrap();
    let mut seen_keys = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = sync::list_favorites_sync(
            &db.pool,
            user_id,
            &sync::FavoriteSyncFilter {
                updated_since: Some(baseline),
                ..Default::default()
            },
            cursor.as_deref(),
            1,
        )
        .await
        .unwrap();
        for item in &page.items {
            seen_keys.push(
                item.to_external_json()["title_ref"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            );
        }
        if !page.has_more {
            break;
        }
        cursor = page.next_cursor;
    }
    // 901,903,904 active + 900,902 tombstones (902 deleted before? only 902
    // and 900 are tombstones; 900 deleted before baseline? 900's tombstone
    // deleted_at >= baseline since baseline was captured before deletion).
    assert!(seen_keys.contains(&"simkl:901".to_string()));
    assert!(seen_keys.contains(&"simkl:902".to_string()));
    assert!(seen_keys.contains(&"simkl:900".to_string()));
    assert_eq!(seen_keys.len(), 5);

    db.cleanup().await;
}
