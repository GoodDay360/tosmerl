//! Watch progress keyed by `(user_id, title_id, season, episode)`, independent
//! of provider. Client timestamps protect against late updates; watched is
//! computed at 90% of a known duration unless the client explicitly sets it.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    services::{
        format_title_ref, is_media_type, parse_title_ref,
        titles::{build_ids, ensure_title, IdsMap, TitleIdsRow},
        truncate_micros, ServiceError, CLIENT_TIMESTAMP_FUTURE_SECONDS,
    },
    time::format_timestamp,
};

pub const WATCHED_RATIO: f64 = 0.9;
pub const MIN_PROGRESS_SAVE_INTERVAL_SECONDS: i64 = 10;

#[derive(Debug, Clone)]
pub struct ProgressInput {
    pub title_ref: String,
    pub media_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub position_seconds: Option<f64>,
    pub duration_seconds: Option<f64>,
    pub watched: Option<bool>,
    pub client_updated_at: Option<DateTime<Utc>>,
    pub provider_id: Option<String>,
    /// Last `updated_at` this client observed for the title. When set and the
    /// server has a newer progress row (for any episode), the write is rejected
    /// and that newer row is returned instead.
    pub base_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct ProgressPutResult {
    pub applied: bool,
    pub progress: ProgressRecord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressView {
    Continue,
    History,
}

#[derive(Debug, Clone)]
pub struct ProgressWebsiteFilter {
    pub view: ProgressView,
    pub media_type: Option<String>,
    pub title_ref: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProgressRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub title_id: Uuid,
    pub simkl_id: i64,
    pub media_type: String,
    pub ids: IdsMap,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub position_seconds: Option<f64>,
    pub duration_seconds: Option<f64>,
    pub watched: bool,
    pub watched_at: Option<DateTime<Utc>>,
    pub last_provider_id: Option<String>,
    pub client_updated_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl ProgressRecord {
    pub fn title_ref(&self) -> String {
        format_title_ref(self.simkl_id)
    }

    /// External API `Progress` shape.
    pub fn to_external_json(&self) -> Value {
        json!({
            "id": self.id.to_string(),
            "title_ref": self.title_ref(),
            "type": self.media_type,
            "ids": Value::Object(self.ids.clone()),
            "season": self.season,
            "episode": self.episode,
            "position_seconds": self.position_seconds,
            "duration_seconds": self.duration_seconds,
            "watched": self.watched,
            "client_updated_at": format_timestamp(self.client_updated_at),
            "created_at": format_timestamp(self.created_at),
            "updated_at": format_timestamp(self.updated_at),
        })
    }
}

#[derive(Debug, Clone, FromRow)]
struct ProgressDbRow {
    id: Uuid,
    user_id: Uuid,
    title_id: Uuid,
    season: Option<i32>,
    episode: Option<i32>,
    position_seconds: Option<f64>,
    duration_seconds: Option<f64>,
    watched: bool,
    watched_at: Option<DateTime<Utc>>,
    last_provider_id: Option<String>,
    client_updated_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct ProgressJoinRow {
    id: Uuid,
    user_id: Uuid,
    title_id: Uuid,
    season: Option<i32>,
    episode: Option<i32>,
    position_seconds: Option<f64>,
    duration_seconds: Option<f64>,
    watched: bool,
    watched_at: Option<DateTime<Utc>>,
    last_provider_id: Option<String>,
    client_updated_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    simkl_id: i64,
    media_type: String,
    imdb_id: Option<String>,
    tmdb_id: Option<String>,
    tvdb_id: Option<String>,
    mal_id: Option<String>,
    anilist_id: Option<String>,
    anidb_id: Option<String>,
}

const PROGRESS_COLUMNS: &str = r#"
    id, user_id, title_id, season, episode, position_seconds, duration_seconds,
    watched, watched_at, last_provider_id, client_updated_at, created_at, updated_at
"#;

const PROGRESS_JOIN_COLUMNS: &str = r#"
    p.id, p.user_id, p.title_id, p.season, p.episode, p.position_seconds,
    p.duration_seconds, p.watched, p.watched_at, p.last_provider_id,
    p.client_updated_at, p.created_at, p.updated_at,
    t.simkl_id, t.type AS media_type,
    t.imdb_id, t.tmdb_id, t.tvdb_id, t.mal_id, t.anilist_id, t.anidb_id
"#;

async fn lock_user(conn: &mut PgConnection, user_id: Uuid) -> Result<(), ServiceError> {
    let found: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
    if found.is_none() {
        return Err(ServiceError::UserNotFound);
    }
    Ok(())
}

/// Watched is true when explicitly true, false when explicitly false (manual
/// unwatch), and otherwise true at 90% of a known positive duration.
pub fn compute_watched(
    position_seconds: Option<f64>,
    duration_seconds: Option<f64>,
    explicit: Option<bool>,
) -> bool {
    if let Some(watched) = explicit {
        return watched;
    }
    match (position_seconds, duration_seconds) {
        (Some(position), Some(duration)) if duration > 0.0 => position / duration >= WATCHED_RATIO,
        _ => false,
    }
}

struct ValidatedProgress {
    simkl_id: i64,
    media_type: String,
    season: Option<i32>,
    episode: Option<i32>,
    position_seconds: Option<f64>,
    duration_seconds: Option<f64>,
    watched: bool,
    client_updated_at: DateTime<Utc>,
    provider_id: Option<String>,
    base_updated_at: Option<DateTime<Utc>>,
}

fn validate_input(input: ProgressInput) -> Result<ValidatedProgress, ServiceError> {
    let simkl_id = parse_title_ref(&input.title_ref)?;
    if !is_media_type(&input.media_type) {
        return Err(ServiceError::validation(
            "type",
            "type must be movie, tv or anime",
        ));
    }

    match input.media_type.as_str() {
        "movie" => {
            if input.season.is_some() {
                return Err(ServiceError::validation(
                    "season",
                    "season must be null for movie",
                ));
            }
            if input.episode.is_some() {
                return Err(ServiceError::validation(
                    "episode",
                    "episode must be null for movie",
                ));
            }
        }
        "tv" | "anime" => {
            match input.season {
                Some(season) if (0..=9999).contains(&season) => {}
                Some(_) => {
                    return Err(ServiceError::validation(
                        "season",
                        "season must be an integer between 0 and 9999",
                    ))
                }
                None => {
                    return Err(ServiceError::validation(
                        "season",
                        "season is required for tv and anime",
                    ))
                }
            }
            match input.episode {
                Some(episode) if (1..=99_999).contains(&episode) => {}
                Some(_) => {
                    return Err(ServiceError::validation(
                        "episode",
                        "episode must be an integer between 1 and 99999",
                    ))
                }
                None => {
                    return Err(ServiceError::validation(
                        "episode",
                        "episode is required for tv and anime",
                    ))
                }
            }
        }
        _ => unreachable!("media type validated above"),
    }

    if let Some(position) = input.position_seconds {
        if !position.is_finite() || position < 0.0 {
            return Err(ServiceError::validation(
                "position_seconds",
                "position_seconds must be a finite number >= 0",
            ));
        }
    }
    if let Some(duration) = input.duration_seconds {
        if !duration.is_finite() || duration <= 0.0 {
            return Err(ServiceError::validation(
                "duration_seconds",
                "duration_seconds must be a finite number > 0 or null",
            ));
        }
    }
    if input.position_seconds.is_none() && input.duration_seconds.is_some() {
        return Err(ServiceError::validation(
            "position_seconds",
            "position_seconds is required when duration_seconds is set",
        ));
    }
    if let (Some(position), Some(duration)) = (input.position_seconds, input.duration_seconds) {
        if position > duration + 1.0 {
            return Err(ServiceError::validation(
                "position_seconds",
                "position_seconds must not exceed duration_seconds by more than 1 second",
            ));
        }
    }

    let provider_id = match input.provider_id {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 64 {
                return Err(ServiceError::validation(
                    "provider_id",
                    "provider_id must be 1..64 characters",
                ));
            }
            Some(trimmed.to_string())
        }
        None => None,
    };

    let now = Utc::now();
    let client_updated_at = match input.client_updated_at {
        Some(value) => truncate_micros(value, "client_updated_at")?,
        None => truncate_micros(now, "client_updated_at")?,
    };
    if client_updated_at > now + Duration::seconds(CLIENT_TIMESTAMP_FUTURE_SECONDS) {
        return Err(ServiceError::ClientTimestampFuture);
    }

    let watched = compute_watched(
        input.position_seconds,
        input.duration_seconds,
        input.watched,
    );

    Ok(ValidatedProgress {
        simkl_id,
        media_type: input.media_type,
        season: input.season,
        episode: input.episode,
        position_seconds: input.position_seconds,
        duration_seconds: input.duration_seconds,
        watched,
        client_updated_at,
        provider_id,
        base_updated_at: input
            .base_updated_at
            .map(|value| truncate_micros(value, "base_updated_at"))
            .transpose()?,
    })
}

fn record_from_db(row: ProgressDbRow, title: &TitleIdsRow) -> ProgressRecord {
    ProgressRecord {
        id: row.id,
        user_id: row.user_id,
        title_id: row.title_id,
        simkl_id: title.simkl_id,
        media_type: title.media_type.clone(),
        ids: build_ids(title),
        season: row.season,
        episode: row.episode,
        position_seconds: row.position_seconds,
        duration_seconds: row.duration_seconds,
        watched: row.watched,
        watched_at: row.watched_at,
        last_provider_id: row.last_provider_id,
        client_updated_at: row.client_updated_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn record_from_join(row: ProgressJoinRow) -> ProgressRecord {
    let title = TitleIdsRow {
        title_id: row.title_id,
        simkl_id: row.simkl_id,
        media_type: row.media_type.clone(),
        imdb_id: row.imdb_id,
        tmdb_id: row.tmdb_id,
        tvdb_id: row.tvdb_id,
        mal_id: row.mal_id,
        anilist_id: row.anilist_id,
        anidb_id: row.anidb_id,
    };
    ProgressRecord {
        id: row.id,
        user_id: row.user_id,
        title_id: row.title_id,
        simkl_id: row.simkl_id,
        media_type: row.media_type,
        ids: build_ids(&title),
        season: row.season,
        episode: row.episode,
        position_seconds: row.position_seconds,
        duration_seconds: row.duration_seconds,
        watched: row.watched,
        watched_at: row.watched_at,
        last_provider_id: row.last_provider_id,
        client_updated_at: row.client_updated_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn option_f64_eq(left: Option<f64>, right: Option<f64>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    }
}

async fn title_is_favorite(
    pool: &PgPool,
    user_id: Uuid,
    simkl_id: i64,
    media_type: &str,
) -> Result<bool, ServiceError> {
    let exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM favorites f
            JOIN titles t ON t.id = f.title_id
            WHERE f.user_id = $1 AND t.simkl_id = $2 AND t.type = $3
        )
        "#,
    )
    .bind(user_id)
    .bind(simkl_id)
    .bind(media_type)
    .fetch_one(pool)
    .await?;
    Ok(exists)
}

/// Website progress writes only persist titles that are in the user's favorites.
/// Returns `None` when the title is not favorited (nothing is inserted or updated).
pub async fn put_progress_favorite_only(
    pool: &PgPool,
    user_id: Uuid,
    input: ProgressInput,
) -> Result<Option<ProgressPutResult>, ServiceError> {
    let validated = validate_input(input)?;
    if !title_is_favorite(pool, user_id, validated.simkl_id, &validated.media_type).await? {
        return Ok(None);
    }
    put_validated_progress(
        pool,
        user_id,
        validated,
        Some(MIN_PROGRESS_SAVE_INTERVAL_SECONDS),
    )
    .await
    .map(Some)
}

/// Create or update one progress item. Older client timestamps are ignored
/// (`applied: false` with the current record); equal timestamps apply only as
/// an idempotent no-op when the payload matches.
pub async fn put_progress(
    pool: &PgPool,
    user_id: Uuid,
    input: ProgressInput,
) -> Result<ProgressPutResult, ServiceError> {
    let validated = validate_input(input)?;
    put_validated_progress(pool, user_id, validated, None).await
}

async fn put_validated_progress(
    pool: &PgPool,
    user_id: Uuid,
    validated: ValidatedProgress,
    min_interval_seconds: Option<i64>,
) -> Result<ProgressPutResult, ServiceError> {
    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let conflict: Option<String> = sqlx::query_scalar(
        r#"
        SELECT t.type
        FROM watch_progress p
        JOIN titles t ON t.id = p.title_id
        WHERE p.user_id = $1 AND t.simkl_id = $2 AND t.type <> $3
        LIMIT 1
        "#,
    )
    .bind(user_id)
    .bind(validated.simkl_id)
    .bind(&validated.media_type)
    .fetch_optional(&mut *tx)
    .await?;
    if conflict.is_some() {
        return Err(ServiceError::TitleTypeConflict);
    }

    let title = ensure_title(&mut tx, &validated.media_type, validated.simkl_id).await?;

    if let Some(base_updated_at) = validated.base_updated_at {
        // The client tells us which server revision it last saw. If the title
        // moved on since then (another device saved any episode), skip this
        // write and hand the newer record back so the client can follow it.
        let latest = sqlx::query_as::<_, ProgressDbRow>(sqlx::AssertSqlSafe(format!(
            r#"
            SELECT {PROGRESS_COLUMNS}
            FROM watch_progress
            WHERE user_id = $1 AND title_id = $2
            ORDER BY updated_at DESC, id DESC
            LIMIT 1
            "#
        )))
        .bind(user_id)
        .bind(title.title_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(latest) = latest {
            // Timestamps are exchanged with millisecond precision.
            if latest.updated_at.timestamp_millis() > base_updated_at.timestamp_millis() {
                tx.commit().await?;
                return Ok(ProgressPutResult {
                    applied: false,
                    progress: record_from_db(latest, &title),
                });
            }
        }
    }

    let existing = sqlx::query_as::<_, ProgressDbRow>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {PROGRESS_COLUMNS}
        FROM watch_progress
        WHERE user_id = $1
          AND title_id = $2
          AND season IS NOT DISTINCT FROM $3
          AND episode IS NOT DISTINCT FROM $4
        FOR UPDATE
        "#
    )))
    .bind(user_id)
    .bind(title.title_id)
    .bind(validated.season)
    .bind(validated.episode)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(existing) = existing {
        if existing.client_updated_at > validated.client_updated_at {
            tx.commit().await?;
            return Ok(ProgressPutResult {
                applied: false,
                progress: record_from_db(existing, &title),
            });
        }
        if existing.client_updated_at == validated.client_updated_at {
            let provider_matches = match &validated.provider_id {
                Some(provider) => existing.last_provider_id.as_deref() == Some(provider.as_str()),
                None => true,
            };
            let payload_matches =
                option_f64_eq(existing.position_seconds, validated.position_seconds)
                    && option_f64_eq(existing.duration_seconds, validated.duration_seconds)
                    && existing.watched == validated.watched
                    && provider_matches;
            tx.commit().await?;
            return Ok(ProgressPutResult {
                applied: payload_matches,
                progress: record_from_db(existing, &title),
            });
        }
        if let Some(min_interval) = min_interval_seconds {
            let elapsed = validated
                .client_updated_at
                .signed_duration_since(existing.client_updated_at);
            if elapsed < Duration::seconds(min_interval)
                && validated.watched == existing.watched
            {
                tx.commit().await?;
                return Ok(ProgressPutResult {
                    applied: false,
                    progress: record_from_db(existing, &title),
                });
            }
        }

        let updated = sqlx::query_as::<_, ProgressDbRow>(sqlx::AssertSqlSafe(format!(
            r#"
            UPDATE watch_progress
            SET position_seconds = $2,
                duration_seconds = $3,
                watched = $4,
                watched_at = CASE
                    WHEN $4 THEN COALESCE(watched_at, clock_timestamp())
                    ELSE NULL
                END,
                last_provider_id = COALESCE($5::text, last_provider_id),
                client_updated_at = $6
            WHERE id = $1
            RETURNING {PROGRESS_COLUMNS}
            "#
        )))
        .bind(existing.id)
        .bind(validated.position_seconds)
        .bind(validated.duration_seconds)
        .bind(validated.watched)
        .bind(validated.provider_id.as_deref())
        .bind(validated.client_updated_at)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(ProgressPutResult {
            applied: true,
            progress: record_from_db(updated, &title),
        });
    }

    let inserted = sqlx::query_as::<_, ProgressDbRow>(sqlx::AssertSqlSafe(format!(
        r#"
        INSERT INTO watch_progress
            (user_id, title_id, season, episode, position_seconds,
             duration_seconds, watched, watched_at, last_provider_id,
             client_updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7,
                CASE WHEN $7 THEN clock_timestamp() ELSE NULL END,
                $8, $9)
        RETURNING {PROGRESS_COLUMNS}
        "#
    )))
    .bind(user_id)
    .bind(title.title_id)
    .bind(validated.season)
    .bind(validated.episode)
    .bind(validated.position_seconds)
    .bind(validated.duration_seconds)
    .bind(validated.watched)
    .bind(validated.provider_id.as_deref())
    .bind(validated.client_updated_at)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(ProgressPutResult {
        applied: true,
        progress: record_from_db(inserted, &title),
    })
}

/// Watched episode slots for one title, used to skip already-watched episodes
/// when advancing a series to its next episode.
pub async fn watched_episode_slots(
    pool: &PgPool,
    user_id: Uuid,
    title_id: Uuid,
) -> Result<HashSet<(i32, i32)>, ServiceError> {
    let rows: Vec<(i32, i32)> = sqlx::query_as(
        r#"
        SELECT season, episode
        FROM watch_progress
        WHERE user_id = $1
          AND title_id = $2
          AND watched
          AND season IS NOT NULL
          AND episode IS NOT NULL
        "#,
    )
    .bind(user_id)
    .bind(title_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Delete one progress item owned by `user_id`. The schema trigger writes a
/// tombstone.
pub async fn delete_progress(
    pool: &PgPool,
    user_id: Uuid,
    progress_id: Uuid,
) -> Result<(), ServiceError> {
    let result = sqlx::query("DELETE FROM watch_progress WHERE id = $1 AND user_id = $2")
        .bind(progress_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(ServiceError::ProgressNotFound);
    }
    Ok(())
}

/// Website progress list: `continue` is each title's latest progress row when
/// it is still in progress, or a watched episode of a series (the route turns
/// that into the next unwatched episode). `history` is all items, newest
/// updates first with offset pagination.
pub async fn list_progress_website(
    pool: &PgPool,
    user_id: Uuid,
    filter: &ProgressWebsiteFilter,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ProgressRecord>, bool), ServiceError> {
    if let Some(media_type) = filter.media_type.as_deref() {
        if !is_media_type(media_type) {
            return Err(ServiceError::InvalidQuery("type"));
        }
    }
    let simkl_id = match filter.title_ref.as_deref() {
        Some(raw) => {
            Some(parse_title_ref(raw).map_err(|_| ServiceError::InvalidQuery("title_ref"))?)
        }
        None => None,
    };
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);
    let rows = if filter.view == ProgressView::Continue {
        // Continue watching is one card per show: take each title's most recent
        // progress row. Unwatched rows must still be in progress; watched rows
        // are allowed for series so the route can point at the next episode.
        sqlx::query_as::<_, ProgressJoinRow>(sqlx::AssertSqlSafe(format!(
            r#"
            SELECT {PROGRESS_JOIN_COLUMNS}
            FROM (
                SELECT DISTINCT ON (p.title_id) p.id
                FROM watch_progress p
                JOIN titles t ON t.id = p.title_id
                WHERE p.user_id = $1
                  AND ($2::text IS NULL OR t.type = $2)
                  AND ($3::bigint IS NULL OR t.simkl_id = $3)
                ORDER BY p.title_id, p.updated_at DESC, p.id DESC
            ) latest
            JOIN watch_progress p ON p.id = latest.id
            JOIN titles t ON t.id = p.title_id
            WHERE (
                  (NOT p.watched
                   AND p.position_seconds IS NOT NULL
                   AND p.position_seconds > 0)
                  OR (p.watched AND t.type IN ('tv', 'anime'))
              )
              AND EXISTS (
                  SELECT 1
                  FROM favorites f
                  WHERE f.user_id = p.user_id AND f.title_id = p.title_id
              )
            ORDER BY p.updated_at DESC, p.id DESC
            LIMIT $4 OFFSET $5
            "#
        )))
        .bind(user_id)
        .bind(filter.media_type.as_deref())
        .bind(simkl_id)
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as::<_, ProgressJoinRow>(sqlx::AssertSqlSafe(format!(
            r#"
            SELECT {PROGRESS_JOIN_COLUMNS}
            FROM watch_progress p
            JOIN titles t ON t.id = p.title_id
            WHERE p.user_id = $1
              AND ($2::text IS NULL OR t.type = $2)
              AND ($3::bigint IS NULL OR t.simkl_id = $3)
            ORDER BY p.updated_at DESC, p.id DESC
            LIMIT $4 OFFSET $5
            "#
        )))
        .bind(user_id)
        .bind(filter.media_type.as_deref())
        .bind(simkl_id)
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(pool)
        .await?
    };

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    Ok((rows.into_iter().map(record_from_join).collect(), has_more))
}
