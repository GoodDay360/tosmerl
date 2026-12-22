//! Favorite categories: CRUD, reorder and shared category rules.
//! The Default category is auto-created by a database trigger for every user
//! and is immutable (rename, reorder and delete are rejected).

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    services::{map_db_error, normalize_category_name, ServiceError, MAX_CATEGORIES_PER_USER},
    time::format_timestamp,
};

#[derive(Debug, Clone, FromRow)]
pub struct CategoryRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub is_default: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CategoryRecord {
    /// External API `Category` shape.
    pub fn to_external_json(&self) -> Value {
        json!({
            "id": self.id.to_string(),
            "name": self.name,
            "is_default": self.is_default,
            "sort_order": self.sort_order,
            "created_at": format_timestamp(self.created_at),
            "updated_at": format_timestamp(self.updated_at),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct CategoryPatch {
    pub name: Option<String>,
    pub sort_order: Option<i32>,
}

const CATEGORY_COLUMNS: &str = "id, user_id, name, is_default, sort_order, created_at, updated_at";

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

async fn fetch_ordered(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<CategoryRecord>, ServiceError> {
    let rows = sqlx::query_as::<_, CategoryRecord>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {CATEGORY_COLUMNS}
        FROM favorite_categories
        WHERE user_id = $1
        ORDER BY is_default DESC, sort_order ASC, lower(name) ASC, id ASC
        "#
    )))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows)
}

/// List a user's categories: Default first, then sort_order and name.
pub async fn list_categories(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<CategoryRecord>, ServiceError> {
    let mut conn = pool.acquire().await?;
    fetch_ordered(&mut conn, user_id).await
}

pub async fn get_category(
    pool: &PgPool,
    user_id: Uuid,
    category_id: Uuid,
) -> Result<Option<CategoryRecord>, ServiceError> {
    let row = sqlx::query_as::<_, CategoryRecord>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {CATEGORY_COLUMNS}
        FROM favorite_categories
        WHERE id = $1 AND user_id = $2
        "#
    )))
    .bind(category_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// True when `category_id` is an active category owned by `user_id`.
pub async fn is_owned_active_category(
    conn: &mut PgConnection,
    user_id: Uuid,
    category_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let found: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM favorite_categories WHERE id = $1 AND user_id = $2")
            .bind(category_id)
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(found.is_some())
}

pub async fn create_category(
    pool: &PgPool,
    user_id: Uuid,
    raw_name: &str,
) -> Result<CategoryRecord, ServiceError> {
    let name = normalize_category_name(raw_name)?;

    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM favorite_categories WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= MAX_CATEGORIES_PER_USER {
        return Err(ServiceError::CategoryLimitReached);
    }

    let duplicate: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM favorite_categories WHERE user_id = $1 AND lower(name) = lower($2) LIMIT 1",
    )
    .bind(user_id)
    .bind(&name)
    .fetch_optional(&mut *tx)
    .await?;
    if duplicate.is_some() {
        return Err(ServiceError::CategoryNameConflict);
    }

    let sort_order: i32 = sqlx::query_scalar(
        r#"
        SELECT LEAST(COALESCE(MAX(sort_order), 0) + 1, 100000)::integer
        FROM favorite_categories
        WHERE user_id = $1
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;

    let record = sqlx::query_as::<_, CategoryRecord>(sqlx::AssertSqlSafe(format!(
        r#"
        INSERT INTO favorite_categories (user_id, name, is_default, sort_order)
        VALUES ($1, $2, false, $3)
        RETURNING {CATEGORY_COLUMNS}
        "#
    )))
    .bind(user_id)
    .bind(&name)
    .bind(sort_order)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_db_error)?;

    tx.commit().await?;
    Ok(record)
}

pub async fn update_category(
    pool: &PgPool,
    user_id: Uuid,
    category_id: Uuid,
    patch: CategoryPatch,
) -> Result<CategoryRecord, ServiceError> {
    if patch.name.is_none() && patch.sort_order.is_none() {
        return Err(ServiceError::validation_untagged(
            "At least one of name or sort_order is required",
        ));
    }
    let name = match patch.name.as_deref() {
        Some(raw) => Some(normalize_category_name(raw)?),
        None => None,
    };
    if let Some(sort_order) = patch.sort_order {
        if !(0..=100_000).contains(&sort_order) {
            return Err(ServiceError::validation(
                "sort_order",
                "sort_order must be an integer between 0 and 100000",
            ));
        }
    }

    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let existing = sqlx::query_as::<_, CategoryRecord>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {CATEGORY_COLUMNS}
        FROM favorite_categories
        WHERE id = $1 AND user_id = $2
        FOR UPDATE
        "#
    )))
    .bind(category_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = existing else {
        return Err(ServiceError::CategoryNotFound);
    };
    if existing.is_default {
        return Err(ServiceError::CategoryDefaultImmutable);
    }

    if let Some(new_name) = &name {
        let duplicate: Option<Uuid> = sqlx::query_scalar(
            r#"
            SELECT id FROM favorite_categories
            WHERE user_id = $1 AND lower(name) = lower($2) AND id <> $3
            LIMIT 1
            "#,
        )
        .bind(user_id)
        .bind(new_name)
        .bind(category_id)
        .fetch_optional(&mut *tx)
        .await?;
        if duplicate.is_some() {
            return Err(ServiceError::CategoryNameConflict);
        }
    }

    let record = sqlx::query_as::<_, CategoryRecord>(sqlx::AssertSqlSafe(format!(
        r#"
        UPDATE favorite_categories
        SET name = COALESCE($3::text, name),
            sort_order = COALESCE($4::integer, sort_order)
        WHERE id = $1 AND user_id = $2
        RETURNING {CATEGORY_COLUMNS}
        "#
    )))
    .bind(category_id)
    .bind(user_id)
    .bind(name)
    .bind(patch.sort_order)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_db_error)?;

    tx.commit().await?;
    Ok(record)
}

/// Delete a custom category. Memberships are removed and affected favorites'
/// `updated_at` is bumped by triggers; favorites themselves are never deleted.
pub async fn delete_category(
    pool: &PgPool,
    user_id: Uuid,
    category_id: Uuid,
) -> Result<(), ServiceError> {
    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let row: Option<(bool,)> = sqlx::query_as(
        "SELECT is_default FROM favorite_categories WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(category_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((is_default,)) = row else {
        return Err(ServiceError::CategoryNotFound);
    };
    if is_default {
        return Err(ServiceError::CategoryDefaultImmutable);
    }

    sqlx::query("DELETE FROM favorite_categories WHERE id = $1 AND user_id = $2")
        .bind(category_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;

    tx.commit().await?;
    Ok(())
}

/// Reorder categories: `category_ids` must be exactly the user's active
/// categories with Default first. Returns the new ordered list.
pub async fn reorder_categories(
    pool: &PgPool,
    user_id: Uuid,
    category_ids: &[Uuid],
) -> Result<Vec<CategoryRecord>, ServiceError> {
    let unique: HashSet<Uuid> = category_ids.iter().copied().collect();
    if unique.len() != category_ids.len() {
        return Err(ServiceError::CategoryOrderInvalid(
            "category_ids must not contain duplicates".to_string(),
        ));
    }

    let mut tx = pool.begin().await?;
    lock_user(&mut tx, user_id).await?;

    let existing = sqlx::query_as::<_, CategoryRecord>(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT {CATEGORY_COLUMNS}
        FROM favorite_categories
        WHERE user_id = $1
        FOR UPDATE
        "#
    )))
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;

    if existing.len() != category_ids.len() {
        return Err(ServiceError::CategoryOrderInvalid(
            "category_ids must contain every active category".to_string(),
        ));
    }
    for id in category_ids {
        if !existing.iter().any(|category| category.id == *id) {
            return Err(ServiceError::CategoryOrderInvalid(
                "category_ids contains an unknown category".to_string(),
            ));
        }
    }
    let default_id = existing
        .iter()
        .find(|category| category.is_default)
        .map(|category| category.id);
    if let Some(default_id) = default_id {
        if category_ids.first() != Some(&default_id) {
            return Err(ServiceError::CategoryOrderInvalid(
                "The Default category must be first".to_string(),
            ));
        }
    }

    for (index, id) in category_ids.iter().enumerate() {
        if Some(*id) == default_id {
            continue;
        }
        sqlx::query(
            "UPDATE favorite_categories SET sort_order = $3::integer WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .bind(index as i32)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;
    }

    let ordered = fetch_ordered(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(ordered)
}
