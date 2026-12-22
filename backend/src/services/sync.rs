//! Cursor pagination, incremental sync listings with tombstones, and
//! `/activities` timestamps for the external API.

use std::collections::HashMap;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    crypto::sha256_bytes,
    services::{
        categories::{is_owned_active_category, CategoryRecord},
        favorites::FavoriteRecord,
        format_title_ref, parse_title_ref,
        progress::ProgressRecord,
        titles::{build_ids, IdsMap, TitleIdsRow},
        truncate_micros, ServiceError,
    },
    time::format_timestamp,
};

const CURSOR_VERSION: u8 = 1;
const CURSOR_TTL_SECONDS: i64 = 24 * 60 * 60;
const CURSOR_MAX_LEN: usize = 512;
const MAX_LIMIT: i64 = 100;

pub const ENDPOINT_FAVORITES: &str = "favorites";
pub const ENDPOINT_CATEGORIES: &str = "categories";
pub const ENDPOINT_PROGRESS: &str = "progress";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorPosition {
    pub change_at: DateTime<Utc>,
    pub entity_id: Uuid,
    pub is_deleted: bool,
}

#[derive(Serialize, Deserialize)]
struct CursorPayload {
    v: u8,
    e: String,
    f: String,
    t: i64,
    i: String,
    d: bool,
    exp: i64,
}

/// Encode an opaque, checksummed cursor bound to endpoint and filter
/// fingerprint. `issued_at` sets the 24-hour expiry window.
pub fn encode_cursor(
    endpoint: &str,
    fingerprint: &str,
    position: &CursorPosition,
    issued_at: DateTime<Utc>,
) -> Result<String, ServiceError> {
    let payload = CursorPayload {
        v: CURSOR_VERSION,
        e: endpoint.to_string(),
        f: fingerprint.to_string(),
        t: position.change_at.timestamp_micros(),
        i: position.entity_id.to_string(),
        d: position.is_deleted,
        exp: issued_at.timestamp() + CURSOR_TTL_SECONDS,
    };
    let json_bytes = serde_json::to_vec(&payload)
        .map_err(|error| ServiceError::Internal(format!("cursor encode failed: {error}")))?;
    let tag = sha256_bytes(&json_bytes);
    let mut bytes = Vec::with_capacity(16 + json_bytes.len());
    bytes.extend_from_slice(&tag[..16]);
    bytes.extend_from_slice(&json_bytes);
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Decode and verify a cursor: format, checksum, version, endpoint, normalized
/// filter fingerprint and expiry all must match.
pub fn decode_cursor(
    raw: &str,
    endpoint: &str,
    fingerprint: &str,
    now: DateTime<Utc>,
) -> Result<CursorPosition, ServiceError> {
    let invalid = || ServiceError::InvalidCursor;
    if raw.is_empty() || raw.len() > CURSOR_MAX_LEN {
        return Err(invalid());
    }
    let bytes = URL_SAFE_NO_PAD.decode(raw).map_err(|_| invalid())?;
    if bytes.len() <= 16 || bytes.len() > CURSOR_MAX_LEN {
        return Err(invalid());
    }
    let (tag, payload_bytes) = bytes.split_at(16);
    let expected = sha256_bytes(payload_bytes);
    if tag != &expected[..16] {
        return Err(invalid());
    }
    let payload: CursorPayload = serde_json::from_slice(payload_bytes).map_err(|_| invalid())?;
    if payload.v != CURSOR_VERSION || payload.e != endpoint || payload.f != fingerprint {
        return Err(invalid());
    }
    if payload.exp <= now.timestamp() {
        return Err(invalid());
    }
    let change_at = DateTime::from_timestamp_micros(payload.t).ok_or_else(invalid)?;
    let entity_id = Uuid::parse_str(&payload.i).map_err(|_| invalid())?;
    Ok(CursorPosition {
        change_at,
        entity_id,
        is_deleted: payload.d,
    })
}

fn since_key(value: Option<DateTime<Utc>>) -> String {
    value
        .map(|timestamp| timestamp.timestamp_micros().to_string())
        .unwrap_or_else(|| "-".to_string())
}

#[derive(Debug)]
pub struct SyncPage<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

// ---------------------------------------------------------------------------
// Favorites
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct FavoriteSyncFilter {
    pub media_type: Option<String>,
    pub category_id: Option<Uuid>,
    pub uncategorized: bool,
    pub updated_since: Option<DateTime<Utc>>,
}

pub fn favorites_fingerprint(user_id: Uuid, filter: &FavoriteSyncFilter) -> String {
    format!(
        "favorites;user={user_id};type={};category={};uncategorized={};since={}",
        filter.media_type.as_deref().unwrap_or("-"),
        filter
            .category_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "-".to_string()),
        filter.uncategorized,
        since_key(filter.updated_since),
    )
}

#[derive(Debug, Clone)]
pub struct FavoriteTombstone {
    pub simkl_id: i64,
    pub media_type: String,
    pub deleted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub enum FavoriteSyncItem {
    Active(FavoriteRecord),
    Tombstone(FavoriteTombstone),
}

impl FavoriteSyncItem {
    pub fn to_external_json(&self) -> Value {
        match self {
            Self::Active(favorite) => favorite.to_external_json(),
            Self::Tombstone(tombstone) => json!({
                "title_ref": format_title_ref(tombstone.simkl_id),
                "type": tombstone.media_type,
                "deleted": true,
                "deleted_at": format_timestamp(tombstone.deleted_at),
                "updated_at": format_timestamp(tombstone.updated_at),
            }),
        }
    }
}

#[derive(FromRow)]
struct FavoriteSyncRow {
    entity_id: Uuid,
    change_at: DateTime<Utc>,
    is_deleted: bool,
    title_id: Uuid,
    simkl_id: i64,
    media_type: String,
    imdb_id: Option<String>,
    tmdb_id: Option<String>,
    tvdb_id: Option<String>,
    mal_id: Option<String>,
    anilist_id: Option<String>,
    anidb_id: Option<String>,
    created_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    deleted_at: Option<DateTime<Utc>>,
}

pub async fn list_favorites_sync(
    pool: &PgPool,
    user_id: Uuid,
    filter: &FavoriteSyncFilter,
    cursor: Option<&str>,
    limit: i64,
) -> Result<SyncPage<FavoriteSyncItem>, ServiceError> {
    let updated_since = match filter.updated_since {
        Some(value) => Some(truncate_micros(value, "updated_since")?),
        None => None,
    };
    let normalized = FavoriteSyncFilter {
        updated_since,
        ..filter.clone()
    };
    let limit = limit.clamp(1, MAX_LIMIT);

    let mut conn = pool.acquire().await?;
    if let Some(category_id) = normalized.category_id {
        if !is_owned_active_category(&mut conn, user_id, category_id).await? {
            return Err(ServiceError::CategoryNotFound);
        }
    }

    let fingerprint = favorites_fingerprint(user_id, &normalized);
    let cursor_position = match cursor {
        Some(raw) => Some(decode_cursor(
            raw,
            ENDPOINT_FAVORITES,
            &fingerprint,
            Utc::now(),
        )?),
        None => None,
    };
    // When updated_since is supplied, deletions are always part of the stream
    // (type filters still apply through the titles join; category membership
    // is gone after deletion, so tombstones are not hidden by category filters).
    let include_tombstones = updated_since.is_some();

    let rows = sqlx::query_as::<_, FavoriteSyncRow>(
        r#"
        WITH merged AS (
            SELECT f.id AS entity_id,
                   f.updated_at AS change_at,
                   false AS is_deleted,
                   t.id AS title_id,
                   t.simkl_id,
                   t.type AS media_type,
                   t.imdb_id, t.tmdb_id, t.tvdb_id, t.mal_id, t.anilist_id, t.anidb_id,
                   f.created_at AS created_at,
                   f.updated_at AS updated_at,
                   NULL::timestamptz AS deleted_at
            FROM favorites f
            JOIN titles t ON t.id = f.title_id
            WHERE f.user_id = $1
              AND ($2::text IS NULL OR t.type = $2::text)
              AND ($3::uuid IS NULL OR EXISTS (
                    SELECT 1 FROM favorite_category_items fci
                    WHERE fci.user_id = $1 AND fci.favorite_id = f.id
                      AND fci.category_id = $3::uuid))
              AND (NOT $4::boolean OR NOT EXISTS (
                    SELECT 1 FROM favorite_category_items fci
                    WHERE fci.user_id = $1 AND fci.favorite_id = f.id))
              AND ($5::timestamptz IS NULL OR f.updated_at >= $5::timestamptz)
            UNION ALL
            SELECT st.entity_id,
                   st.deleted_at,
                   true,
                   t.id,
                   t.simkl_id,
                   t.type,
                   t.imdb_id, t.tmdb_id, t.tvdb_id, t.mal_id, t.anilist_id, t.anidb_id,
                   NULL::timestamptz,
                   st.deleted_at,
                   st.deleted_at
            FROM sync_tombstones st
            JOIN titles t ON t.id = NULLIF(st.payload->>'title_id', '')::uuid
            WHERE st.user_id = $1
              AND st.entity_type = 'favorite'
              AND $6::boolean
              AND ($2::text IS NULL OR t.type = $2::text)
              AND ($5::timestamptz IS NULL OR st.deleted_at >= $5::timestamptz)
        )
        SELECT * FROM merged
        WHERE ($7::timestamptz IS NULL
               OR (change_at, entity_id, is_deleted)
                  > ($7::timestamptz, $8::uuid, COALESCE($9::boolean, false)))
        ORDER BY change_at ASC, entity_id ASC, is_deleted ASC
        LIMIT $10
        "#,
    )
    .bind(user_id)
    .bind(normalized.media_type.as_deref())
    .bind(normalized.category_id)
    .bind(normalized.uncategorized)
    .bind(updated_since)
    .bind(include_tombstones)
    .bind(cursor_position.as_ref().map(|value| value.change_at))
    .bind(cursor_position.as_ref().map(|value| value.entity_id))
    .bind(cursor_position.as_ref().map(|value| value.is_deleted))
    .bind(limit + 1)
    .fetch_all(&mut *conn)
    .await?;

    let active_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| !row.is_deleted)
        .map(|row| row.entity_id)
        .collect();
    let mut categories: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    if !active_ids.is_empty() {
        let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(
            r#"
            SELECT fci.favorite_id, fci.category_id
            FROM favorite_category_items fci
            JOIN favorite_categories fc ON fc.id = fci.category_id
            WHERE fci.user_id = $1 AND fci.favorite_id = ANY($2)
            ORDER BY fci.favorite_id, fc.is_default DESC, fc.sort_order ASC,
                     lower(fc.name) ASC, fc.id ASC
            "#,
        )
        .bind(user_id)
        .bind(&active_ids)
        .fetch_all(&mut *conn)
        .await?;
        for (favorite_id, category_id) in pairs {
            categories.entry(favorite_id).or_default().push(category_id);
        }
    }

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        rows.last()
            .map(|row| {
                encode_cursor(
                    ENDPOINT_FAVORITES,
                    &fingerprint,
                    &CursorPosition {
                        change_at: row.change_at,
                        entity_id: row.entity_id,
                        is_deleted: row.is_deleted,
                    },
                    Utc::now(),
                )
            })
            .transpose()?
    } else {
        None
    };

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        if row.is_deleted {
            let deleted_at = row.deleted_at.ok_or(sqlx::Error::RowNotFound)?;
            items.push(FavoriteSyncItem::Tombstone(FavoriteTombstone {
                simkl_id: row.simkl_id,
                media_type: row.media_type,
                deleted_at,
                updated_at: deleted_at,
            }));
        } else {
            let created_at = row.created_at.ok_or(sqlx::Error::RowNotFound)?;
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
            items.push(FavoriteSyncItem::Active(FavoriteRecord {
                id: row.entity_id,
                user_id,
                title_id: row.title_id,
                simkl_id: row.simkl_id,
                media_type: row.media_type,
                ids: build_ids(&title),
                category_ids: categories.remove(&row.entity_id).unwrap_or_default(),
                created_at,
                updated_at: row.updated_at,
            }));
        }
    }

    Ok(SyncPage {
        items,
        next_cursor,
        has_more,
    })
}

// ---------------------------------------------------------------------------
// Categories
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct CategorySyncFilter {
    pub updated_since: Option<DateTime<Utc>>,
}

pub fn categories_fingerprint(user_id: Uuid, filter: &CategorySyncFilter) -> String {
    format!(
        "categories;user={user_id};since={}",
        since_key(filter.updated_since)
    )
}

#[derive(Debug, Clone)]
pub struct CategoryTombstone {
    pub id: Uuid,
    pub deleted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub enum CategorySyncItem {
    Active(CategoryRecord),
    Tombstone(CategoryTombstone),
}

impl CategorySyncItem {
    pub fn to_external_json(&self) -> Value {
        match self {
            Self::Active(category) => category.to_external_json(),
            Self::Tombstone(tombstone) => json!({
                "id": tombstone.id.to_string(),
                "deleted": true,
                "deleted_at": format_timestamp(tombstone.deleted_at),
                "updated_at": format_timestamp(tombstone.updated_at),
            }),
        }
    }
}

#[derive(FromRow)]
struct CategorySyncRow {
    entity_id: Uuid,
    change_at: DateTime<Utc>,
    is_deleted: bool,
    id: Uuid,
    name: Option<String>,
    is_default: Option<bool>,
    sort_order: Option<i32>,
    created_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    deleted_at: Option<DateTime<Utc>>,
}

pub async fn list_categories_sync(
    pool: &PgPool,
    user_id: Uuid,
    filter: &CategorySyncFilter,
    cursor: Option<&str>,
    limit: i64,
) -> Result<SyncPage<CategorySyncItem>, ServiceError> {
    let updated_since = match filter.updated_since {
        Some(value) => Some(truncate_micros(value, "updated_since")?),
        None => None,
    };
    let limit = limit.clamp(1, MAX_LIMIT);
    let fingerprint = categories_fingerprint(user_id, &CategorySyncFilter { updated_since });
    let cursor_position = match cursor {
        Some(raw) => Some(decode_cursor(
            raw,
            ENDPOINT_CATEGORIES,
            &fingerprint,
            Utc::now(),
        )?),
        None => None,
    };
    let include_tombstones = updated_since.is_some();

    let rows = sqlx::query_as::<_, CategorySyncRow>(
        r#"
        WITH merged AS (
            SELECT fc.id AS entity_id,
                   fc.updated_at AS change_at,
                   false AS is_deleted,
                   fc.id,
                   fc.name,
                   fc.is_default,
                   fc.sort_order,
                   fc.created_at AS created_at,
                   fc.updated_at AS updated_at,
                   NULL::timestamptz AS deleted_at
            FROM favorite_categories fc
            WHERE fc.user_id = $1
              AND ($2::timestamptz IS NULL OR fc.updated_at >= $2::timestamptz)
            UNION ALL
            SELECT st.entity_id,
                   st.deleted_at,
                   true,
                   st.entity_id,
                   NULL::text,
                   NULL::boolean,
                   NULL::integer,
                   NULL::timestamptz,
                   st.deleted_at,
                   st.deleted_at
            FROM sync_tombstones st
            WHERE st.user_id = $1
              AND st.entity_type = 'favorite_category'
              AND $3::boolean
              AND ($2::timestamptz IS NULL OR st.deleted_at >= $2::timestamptz)
        )
        SELECT * FROM merged
        WHERE ($4::timestamptz IS NULL
               OR (change_at, entity_id, is_deleted)
                  > ($4::timestamptz, $5::uuid, COALESCE($6::boolean, false)))
        ORDER BY change_at ASC, entity_id ASC, is_deleted ASC
        LIMIT $7
        "#,
    )
    .bind(user_id)
    .bind(updated_since)
    .bind(include_tombstones)
    .bind(cursor_position.as_ref().map(|value| value.change_at))
    .bind(cursor_position.as_ref().map(|value| value.entity_id))
    .bind(cursor_position.as_ref().map(|value| value.is_deleted))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        rows.last()
            .map(|row| {
                encode_cursor(
                    ENDPOINT_CATEGORIES,
                    &fingerprint,
                    &CursorPosition {
                        change_at: row.change_at,
                        entity_id: row.entity_id,
                        is_deleted: row.is_deleted,
                    },
                    Utc::now(),
                )
            })
            .transpose()?
    } else {
        None
    };

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        if row.is_deleted {
            let deleted_at = row.deleted_at.ok_or(sqlx::Error::RowNotFound)?;
            items.push(CategorySyncItem::Tombstone(CategoryTombstone {
                id: row.entity_id,
                deleted_at,
                updated_at: deleted_at,
            }));
        } else {
            items.push(CategorySyncItem::Active(CategoryRecord {
                id: row.id,
                user_id,
                name: row.name.ok_or(sqlx::Error::RowNotFound)?,
                is_default: row.is_default.ok_or(sqlx::Error::RowNotFound)?,
                sort_order: row.sort_order.ok_or(sqlx::Error::RowNotFound)?,
                created_at: row.created_at.ok_or(sqlx::Error::RowNotFound)?,
                updated_at: row.updated_at,
            }));
        }
    }

    Ok(SyncPage {
        items,
        next_cursor,
        has_more,
    })
}

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct ProgressSyncFilter {
    pub media_type: Option<String>,
    pub title_ref: Option<String>,
    pub watched: Option<bool>,
    pub updated_since: Option<DateTime<Utc>>,
}

pub fn progress_fingerprint(
    user_id: Uuid,
    simkl_id: Option<i64>,
    filter: &ProgressSyncFilter,
) -> String {
    format!(
        "progress;user={user_id};type={};title={};watched={};since={}",
        filter.media_type.as_deref().unwrap_or("-"),
        simkl_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "-".to_string()),
        filter
            .watched
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string()),
        since_key(filter.updated_since),
    )
}

#[derive(Debug, Clone)]
pub struct ProgressTombstone {
    pub id: Uuid,
    pub simkl_id: i64,
    pub media_type: String,
    pub ids: IdsMap,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub deleted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub enum ProgressSyncItem {
    Active(ProgressRecord),
    Tombstone(ProgressTombstone),
}

impl ProgressSyncItem {
    pub fn to_external_json(&self) -> Value {
        match self {
            Self::Active(progress) => progress.to_external_json(),
            Self::Tombstone(tombstone) => json!({
                "id": tombstone.id.to_string(),
                "title_ref": format_title_ref(tombstone.simkl_id),
                "type": tombstone.media_type,
                "ids": Value::Object(tombstone.ids.clone()),
                "season": tombstone.season,
                "episode": tombstone.episode,
                "deleted": true,
                "deleted_at": format_timestamp(tombstone.deleted_at),
                "updated_at": format_timestamp(tombstone.updated_at),
            }),
        }
    }
}

#[derive(FromRow)]
struct ProgressSyncRow {
    entity_id: Uuid,
    change_at: DateTime<Utc>,
    is_deleted: bool,
    id: Uuid,
    title_id: Uuid,
    simkl_id: i64,
    media_type: String,
    imdb_id: Option<String>,
    tmdb_id: Option<String>,
    tvdb_id: Option<String>,
    mal_id: Option<String>,
    anilist_id: Option<String>,
    anidb_id: Option<String>,
    season: Option<i32>,
    episode: Option<i32>,
    position_seconds: Option<f64>,
    duration_seconds: Option<f64>,
    watched: Option<bool>,
    watched_at: Option<DateTime<Utc>>,
    last_provider_id: Option<String>,
    client_updated_at: Option<DateTime<Utc>>,
    created_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    deleted_at: Option<DateTime<Utc>>,
}

pub async fn list_progress_sync(
    pool: &PgPool,
    user_id: Uuid,
    filter: &ProgressSyncFilter,
    cursor: Option<&str>,
    limit: i64,
) -> Result<SyncPage<ProgressSyncItem>, ServiceError> {
    let simkl_id = match filter.title_ref.as_deref() {
        Some(raw) => Some(parse_title_ref(raw)?),
        None => None,
    };
    let updated_since = match filter.updated_since {
        Some(value) => Some(truncate_micros(value, "updated_since")?),
        None => None,
    };
    let limit = limit.clamp(1, MAX_LIMIT);
    let fingerprint = progress_fingerprint(
        user_id,
        simkl_id,
        &ProgressSyncFilter {
            updated_since,
            ..filter.clone()
        },
    );
    let cursor_position = match cursor {
        Some(raw) => Some(decode_cursor(
            raw,
            ENDPOINT_PROGRESS,
            &fingerprint,
            Utc::now(),
        )?),
        None => None,
    };
    // State filters like watched cannot match a tombstone (the payload has no
    // watched column); deletions are still included so clients converge.
    let include_tombstones = updated_since.is_some();

    let rows = sqlx::query_as::<_, ProgressSyncRow>(
        r#"
        WITH merged AS (
            SELECT p.id AS entity_id,
                   p.updated_at AS change_at,
                   false AS is_deleted,
                   p.id,
                   t.id AS title_id,
                   t.simkl_id,
                   t.type AS media_type,
                   t.imdb_id, t.tmdb_id, t.tvdb_id, t.mal_id, t.anilist_id, t.anidb_id,
                   p.season,
                   p.episode,
                   p.position_seconds,
                   p.duration_seconds,
                   p.watched,
                   p.watched_at,
                   p.last_provider_id,
                   p.client_updated_at,
                   p.created_at AS created_at,
                   p.updated_at AS updated_at,
                   NULL::timestamptz AS deleted_at
            FROM watch_progress p
            JOIN titles t ON t.id = p.title_id
            WHERE p.user_id = $1
              AND ($2::text IS NULL OR t.type = $2::text)
              AND ($3::bigint IS NULL OR t.simkl_id = $3::bigint)
              AND ($4::boolean IS NULL OR p.watched = $4::boolean)
              AND ($5::timestamptz IS NULL OR p.updated_at >= $5::timestamptz)
            UNION ALL
            SELECT st.entity_id,
                   st.deleted_at,
                   true,
                   st.entity_id,
                   t.id,
                   t.simkl_id,
                   t.type,
                   t.imdb_id, t.tmdb_id, t.tvdb_id, t.mal_id, t.anilist_id, t.anidb_id,
                   NULLIF(st.payload->>'season', '')::integer,
                   NULLIF(st.payload->>'episode', '')::integer,
                   NULL::double precision,
                   NULL::double precision,
                   NULL::boolean,
                   NULL::timestamptz,
                   NULL::text,
                   NULL::timestamptz,
                   NULL::timestamptz,
                   st.deleted_at,
                   st.deleted_at
            FROM sync_tombstones st
            JOIN titles t ON t.id = NULLIF(st.payload->>'title_id', '')::uuid
            WHERE st.user_id = $1
              AND st.entity_type = 'watch_progress'
              AND $6::boolean
              AND ($2::text IS NULL OR t.type = $2::text)
              AND ($3::bigint IS NULL OR t.simkl_id = $3::bigint)
              AND ($5::timestamptz IS NULL OR st.deleted_at >= $5::timestamptz)
        )
        SELECT * FROM merged
        WHERE ($7::timestamptz IS NULL
               OR (change_at, entity_id, is_deleted)
                  > ($7::timestamptz, $8::uuid, COALESCE($9::boolean, false)))
        ORDER BY change_at ASC, entity_id ASC, is_deleted ASC
        LIMIT $10
        "#,
    )
    .bind(user_id)
    .bind(filter.media_type.as_deref())
    .bind(simkl_id)
    .bind(filter.watched)
    .bind(updated_since)
    .bind(include_tombstones)
    .bind(cursor_position.as_ref().map(|value| value.change_at))
    .bind(cursor_position.as_ref().map(|value| value.entity_id))
    .bind(cursor_position.as_ref().map(|value| value.is_deleted))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        rows.last()
            .map(|row| {
                encode_cursor(
                    ENDPOINT_PROGRESS,
                    &fingerprint,
                    &CursorPosition {
                        change_at: row.change_at,
                        entity_id: row.entity_id,
                        is_deleted: row.is_deleted,
                    },
                    Utc::now(),
                )
            })
            .transpose()?
    } else {
        None
    };

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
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
        let ids = build_ids(&title);
        if row.is_deleted {
            let deleted_at = row.deleted_at.ok_or(sqlx::Error::RowNotFound)?;
            items.push(ProgressSyncItem::Tombstone(ProgressTombstone {
                id: row.entity_id,
                simkl_id: row.simkl_id,
                media_type: row.media_type,
                ids,
                season: row.season,
                episode: row.episode,
                deleted_at,
                updated_at: deleted_at,
            }));
        } else {
            items.push(ProgressSyncItem::Active(ProgressRecord {
                id: row.id,
                user_id,
                title_id: row.title_id,
                simkl_id: row.simkl_id,
                media_type: row.media_type,
                ids,
                season: row.season,
                episode: row.episode,
                position_seconds: row.position_seconds,
                duration_seconds: row.duration_seconds,
                watched: row.watched.ok_or(sqlx::Error::RowNotFound)?,
                watched_at: row.watched_at,
                last_provider_id: row.last_provider_id,
                client_updated_at: row.client_updated_at.ok_or(sqlx::Error::RowNotFound)?,
                created_at: row.created_at.ok_or(sqlx::Error::RowNotFound)?,
                updated_at: row.updated_at,
            }));
        }
    }

    Ok(SyncPage {
        items,
        next_cursor,
        has_more,
    })
}

// ---------------------------------------------------------------------------
// Activities
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Activities {
    pub server_time: DateTime<Utc>,
    pub favorites: Option<DateTime<Utc>>,
    pub categories: Option<DateTime<Utc>>,
    pub progress: Option<DateTime<Utc>>,
}

#[derive(FromRow)]
struct ActivityRow {
    server_time: DateTime<Utc>,
    favorites: Option<DateTime<Utc>>,
    categories: Option<DateTime<Utc>>,
    progress: Option<DateTime<Utc>>,
}

/// Last-changed timestamps per data type, including tombstones.
pub async fn get_activities(pool: &PgPool, user_id: Uuid) -> Result<Activities, ServiceError> {
    let row = sqlx::query_as::<_, ActivityRow>(
        r#"
        SELECT clock_timestamp() AS server_time,
               GREATEST(
                   (SELECT max(updated_at) FROM favorites WHERE user_id = $1),
                   (SELECT max(deleted_at) FROM sync_tombstones
                    WHERE user_id = $1 AND entity_type = 'favorite')
               ) AS favorites,
               GREATEST(
                   (SELECT max(updated_at) FROM favorite_categories WHERE user_id = $1),
                   (SELECT max(deleted_at) FROM sync_tombstones
                    WHERE user_id = $1 AND entity_type = 'favorite_category')
               ) AS categories,
               GREATEST(
                   (SELECT max(updated_at) FROM watch_progress WHERE user_id = $1),
                   (SELECT max(deleted_at) FROM sync_tombstones
                    WHERE user_id = $1 AND entity_type = 'watch_progress')
               ) AS progress
        "#,
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(Activities {
        server_time: row.server_time,
        favorites: row.favorites,
        categories: row.categories,
        progress: row.progress,
    })
}
