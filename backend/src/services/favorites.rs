//! Favorites and their category memberships. A favorite is keyed by
//! `(user_id, title_id)`; externally it is addressed by `title_ref`
//! (`simkl:<id>`) and carries the stored media type.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    services::{
        categories::is_owned_active_category,
        format_title_ref, parse_title_ref,
        titles::{build_ids, ensure_title, IdsMap, TitleIdsRow},
        ServiceError, MAX_CATEGORY_IDS_PER_FAVORITE,
    },
    time::format_timestamp,
};

#[derive(Debug, Clone, FromRow)]
struct FavoriteJoinRow {
    id: Uuid,
    user_id: Uuid,
    title_id: Uuid,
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

impl FavoriteJoinRow {
    fn title_ids(&self) -> TitleIdsRow {
        TitleIdsRow {
            title_id: self.title_id,
            simkl_id: self.simkl_id,
            media_type: self.media_type.clone(),
            imdb_id: self.imdb_id.clone(),
            tmdb_id: self.tmdb_id.clone(),
            tvdb_id: self.tvdb_id.clone(),
            mal_id: self.mal_id.clone(),
            anilist_id: self.anilist_id.clone(),
            anidb_id: self.anidb_id.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FavoriteRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub title_id: Uuid,
    pub simkl_id: i64,
    pub media_type: String,
    pub ids: IdsMap,
    pub category_ids: Vec<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl FavoriteRecord {
    pub fn title_ref(&self) -> String {
        format_title_ref(self.simkl_id)
    }

    /// External API `Favorite` shape (IDs, type and user data only).
    pub fn to_external_json(&self) -> Value {
        let category_ids: Vec<Value> = self
            .category_ids
            .iter()
            .map(|id| Value::String(id.to_string()))
            .collect();
        json!({
            "title_ref": self.title_ref(),
            "type": self.media_type,
            "ids": Value::Object(self.ids.clone()),
            "category_ids": category_ids,
            "created_at": format_timestamp(self.created_at),
            "updated_at": format_timestamp(self.updated_at),
        })
    }
}

const FAVORITE_JOIN_COLUMNS: &str = r#"
    f.id, f.user_id, f.title_id, f.created_at, f.updated_at,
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

async fn category_map(
    conn: &mut PgConnection,
    user_id: Uuid,
    favorite_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Uuid>>, sqlx::Error> {
    let mut map: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    if favorite_ids.is_empty() {
        return Ok(map);
    }
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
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
    .bind(favorite_ids)
    .fetch_all(&mut *conn)
    .await?;
    for (favorite_id, category_id) in rows {
        map.entry(favorite_id).or_default().push(category_id);
    }
    Ok(map)
}

fn record_from_join(row: FavoriteJoinRow, category_ids: Vec<Uuid>) -> FavoriteRecord {
    let ids = build_ids(&row.title_ids());
    FavoriteRecord {
        id: row.id,
        user_id: row.user_id,
        title_id: row.title_id,
        simkl_id: row.simkl_id,
        media_type: row.media_type,
        ids,
        category_ids,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

async fn load_favorite(
    conn: &mut PgConnection,
    user_id: Uuid,
    favorite_id: Uuid,
) -> Result<Option<FavoriteRecord>, sqlx::Error> {
    let row = sqlx::query_as::<_, FavoriteJoinRow>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {FAVORITE_JOIN_COLUMNS}
        FROM favorites f
        JOIN titles t ON t.id = f.title_id
        WHERE f.id = $1 AND f.user_id = $2
        "#
    )))
    .bind(favorite_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut map = category_map(conn, user_id, &[row.id]).await?;
    let category_ids = map.remove(&row.id).unwrap_or_default();
    Ok(Some(record_from_join(row, category_ids)))
}

/// Create a favorite (adding the Default category) or return the existing one
/// for the same `title_ref` without resetting its categories.
pub async fn put_favorite(
    pool: &PgPool,
    user_id: Uuid,
    title_ref: &str,
    media_type: &str,
) -> Result<FavoriteRecord, ServiceError> {
    let simkl_id = parse_title_ref(title_ref)?;
    if !crate::services::is_media_type(media_type) {
        return Err(ServiceError::validation(
            "type",
            "type must be movie, tv or anime",
        ));
    }

    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let existing: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT f.id, t.type
        FROM favorites f
        JOIN titles t ON t.id = f.title_id
        WHERE f.user_id = $1 AND t.simkl_id = $2
        ORDER BY f.created_at, f.id
        "#,
    )
    .bind(user_id)
    .bind(simkl_id)
    .fetch_all(&mut *tx)
    .await?;

    if !existing.is_empty() {
        if existing.iter().any(|(_, kind)| kind != media_type) {
            return Err(ServiceError::TitleTypeConflict);
        }
        let favorite_id = existing[0].0;
        let record = load_favorite(&mut tx, user_id, favorite_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        tx.commit().await?;
        return Ok(record);
    }

    let title = ensure_title(&mut tx, media_type, simkl_id).await?;
    let inserted_id: Option<Uuid> = sqlx::query_scalar(
        r#"
        INSERT INTO favorites (user_id, title_id)
        VALUES ($1, $2)
        ON CONFLICT (user_id, title_id) DO NOTHING
        RETURNING id
        "#,
    )
    .bind(user_id)
    .bind(title.title_id)
    .fetch_optional(&mut *tx)
    .await?;

    let favorite_id = match inserted_id {
        Some(id) => {
            sqlx::query(
                r#"
                INSERT INTO favorite_category_items (user_id, favorite_id, category_id)
                SELECT $1, $2, id
                FROM favorite_categories
                WHERE user_id = $1 AND is_default
                "#,
            )
            .bind(user_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            id
        }
        None => {
            let existing_id: Option<Uuid> =
                sqlx::query_scalar("SELECT id FROM favorites WHERE user_id = $1 AND title_id = $2")
                    .bind(user_id)
                    .bind(title.title_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            existing_id.ok_or(sqlx::Error::RowNotFound)?
        }
    };

    let record = load_favorite(&mut tx, user_id, favorite_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;
    Ok(record)
}

/// Remove a favorite and its category memberships. Categories remain; the
/// schema trigger records a durable tombstone.
pub async fn delete_favorite(
    pool: &PgPool,
    user_id: Uuid,
    title_ref: &str,
) -> Result<(), ServiceError> {
    let simkl_id = parse_title_ref(title_ref)?;

    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT f.id
        FROM favorites f
        JOIN titles t ON t.id = f.title_id
        WHERE f.user_id = $1 AND t.simkl_id = $2
        "#,
    )
    .bind(user_id)
    .bind(simkl_id)
    .fetch_all(&mut *tx)
    .await?;
    if ids.is_empty() {
        return Err(ServiceError::FavoriteNotFound);
    }

    sqlx::query("DELETE FROM favorites WHERE user_id = $1 AND id = ANY($2)")
        .bind(user_id)
        .bind(&ids)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

/// Replace all category memberships of an existing favorite atomically.
/// `category_ids` must be 0..=100 unique IDs of the user's active categories.
pub async fn set_favorite_categories(
    pool: &PgPool,
    user_id: Uuid,
    title_ref: &str,
    category_ids: &[Uuid],
) -> Result<FavoriteRecord, ServiceError> {
    let simkl_id = parse_title_ref(title_ref)?;
    if category_ids.len() > MAX_CATEGORY_IDS_PER_FAVORITE {
        return Err(ServiceError::validation(
            "category_ids",
            "category_ids must contain at most 100 entries",
        ));
    }
    let unique: HashSet<Uuid> = category_ids.iter().copied().collect();
    if unique.len() != category_ids.len() {
        return Err(ServiceError::validation(
            "category_ids",
            "category_ids must not contain duplicates",
        ));
    }

    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let favorite_id: Option<Uuid> = sqlx::query_scalar(
        r#"
        SELECT f.id
        FROM favorites f
        JOIN titles t ON t.id = f.title_id
        WHERE f.user_id = $1 AND t.simkl_id = $2
        ORDER BY f.created_at, f.id
        LIMIT 1
        "#,
    )
    .bind(user_id)
    .bind(simkl_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(favorite_id) = favorite_id else {
        return Err(ServiceError::FavoriteNotFound);
    };

    if !category_ids.is_empty() {
        let owned: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM favorite_categories WHERE user_id = $1 AND id = ANY($2)",
        )
        .bind(user_id)
        .bind(category_ids)
        .fetch_one(&mut *tx)
        .await?;
        if owned != category_ids.len() as i64 {
            return Err(ServiceError::CategoryNotFound);
        }
    }

    sqlx::query("DELETE FROM favorite_category_items WHERE user_id = $1 AND favorite_id = $2")
        .bind(user_id)
        .bind(favorite_id)
        .execute(&mut *tx)
        .await?;

    for category_id in category_ids {
        sqlx::query(
            r#"
            INSERT INTO favorite_category_items (user_id, favorite_id, category_id)
            VALUES ($1, $2, $3)
            "#,
        )
        .bind(user_id)
        .bind(favorite_id)
        .bind(category_id)
        .execute(&mut *tx)
        .await?;
    }

    let record = load_favorite(&mut tx, user_id, favorite_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;
    Ok(record)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FavoriteSort {
    #[default]
    Recent,
    LastWatch,
    Alphabetical,
    ReleaseDate,
}

#[derive(Debug, Clone, Default)]
pub struct FavoriteListFilter {
    pub media_type: Option<String>,
    pub category_id: Option<Uuid>,
    pub uncategorized: bool,
    pub sort: FavoriteSort,
}

/// Website favorites list: newest updates first with offset pagination.
/// Returns `(items, has_more)`.
pub async fn list_favorites_website(
    pool: &PgPool,
    user_id: Uuid,
    filter: &FavoriteListFilter,
    limit: i64,
    offset: i64,
) -> Result<(Vec<FavoriteRecord>, bool), ServiceError> {
    if let Some(media_type) = filter.media_type.as_deref() {
        if !crate::services::is_media_type(media_type) {
            return Err(ServiceError::InvalidQuery("type"));
        }
    }
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);

    let mut tx = pool.begin().await?;
    if let Some(category_id) = filter.category_id {
        if !is_owned_active_category(&mut tx, user_id, category_id).await? {
            return Err(ServiceError::CategoryNotFound);
        }
    }

    let order_by = match filter.sort {
        FavoriteSort::Recent => "f.created_at DESC, f.id DESC",
        FavoriteSort::LastWatch => "lp.last_watched_at DESC NULLS LAST, f.created_at DESC, f.id DESC",
        FavoriteSort::Alphabetical => "lower(t.title) ASC NULLS LAST, f.created_at DESC, f.id DESC",
        FavoriteSort::ReleaseDate => {
            "t.release_date DESC NULLS LAST, t.release_year DESC NULLS LAST, lower(t.title) ASC NULLS LAST, f.id DESC"
        }
    };

    let rows = sqlx::query_as::<_, FavoriteJoinRow>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {FAVORITE_JOIN_COLUMNS}
        FROM favorites f
        JOIN titles t ON t.id = f.title_id
        LEFT JOIN LATERAL (
            SELECT max(p.updated_at) AS last_watched_at
            FROM watch_progress p
            WHERE p.user_id = f.user_id AND p.title_id = f.title_id
        ) lp ON true
        WHERE f.user_id = $1
          AND ($2::text IS NULL OR t.type = $2)
          AND ($3::uuid IS NULL OR EXISTS (
                SELECT 1 FROM favorite_category_items fci
                WHERE fci.user_id = $1 AND fci.favorite_id = f.id
                  AND fci.category_id = $3))
          AND (NOT $4::boolean OR NOT EXISTS (
                SELECT 1 FROM favorite_category_items fci
                WHERE fci.user_id = $1 AND fci.favorite_id = f.id))
        ORDER BY {order_by}
        LIMIT $5 OFFSET $6
        "#
    )))
    .bind(user_id)
    .bind(filter.media_type.as_deref())
    .bind(filter.category_id)
    .bind(filter.uncategorized)
    .bind(limit + 1)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut categories = category_map(&mut tx, user_id, &ids).await?;
    let items = rows
        .into_iter()
        .map(|row| {
            let category_ids = categories.remove(&row.id).unwrap_or_default();
            record_from_join(row, category_ids)
        })
        .collect();
    tx.commit().await?;
    Ok((items, has_more))
}
