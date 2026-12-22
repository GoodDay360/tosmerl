//! Title identity helpers: a `titles` row exists per `(type, simkl_id)` and is
//! created minimally (identity only) when user data references it. No Simkl
//! metadata is ever fetched or written here.

use serde_json::{Map, Value};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

pub type IdsMap = Map<String, Value>;

#[derive(Debug, Clone, FromRow)]
pub struct TitleIdsRow {
    pub title_id: Uuid,
    pub simkl_id: i64,
    pub media_type: String,
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<String>,
    pub tvdb_id: Option<String>,
    pub mal_id: Option<String>,
    pub anilist_id: Option<String>,
    pub anidb_id: Option<String>,
}

/// Build the external-facing `ids` object: `simkl` always present, plus any
/// other IDs already stored on the title row (full mode enrichment).
pub fn build_ids(row: &TitleIdsRow) -> IdsMap {
    let mut ids = IdsMap::new();
    ids.insert("simkl".to_string(), Value::String(row.simkl_id.to_string()));
    let mut add = |key: &str, value: &Option<String>| {
        if let Some(text) = value.as_deref() {
            if !text.is_empty() {
                ids.insert(key.to_string(), Value::String(text.to_string()));
            }
        }
    };
    add("imdb", &row.imdb_id);
    add("tmdb", &row.tmdb_id);
    add("tvdb", &row.tvdb_id);
    add("mal", &row.mal_id);
    add("anilist", &row.anilist_id);
    add("anidb", &row.anidb_id);
    ids
}

/// Ensure a title identity row exists and return its stored IDs. Existing
/// metadata columns are never overwritten.
pub async fn ensure_title(
    conn: &mut PgConnection,
    media_type: &str,
    simkl_id: i64,
) -> Result<TitleIdsRow, sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO titles (type, simkl_id)
        VALUES ($1, $2)
        ON CONFLICT (type, simkl_id) DO NOTHING
        "#,
    )
    .bind(media_type)
    .bind(simkl_id)
    .execute(&mut *conn)
    .await?;

    sqlx::query_as::<_, TitleIdsRow>(
        r#"
        SELECT id AS title_id, simkl_id, type AS media_type,
               imdb_id, tmdb_id, tvdb_id, mal_id, anilist_id, anidb_id
        FROM titles
        WHERE type = $1 AND simkl_id = $2
        "#,
    )
    .bind(media_type)
    .bind(simkl_id)
    .fetch_one(&mut *conn)
    .await
}

/// Look up the title identity row for `(type, simkl_id)` without creating it.
pub async fn find_title(
    conn: &mut PgConnection,
    media_type: &str,
    simkl_id: i64,
) -> Result<Option<TitleIdsRow>, sqlx::Error> {
    sqlx::query_as::<_, TitleIdsRow>(
        r#"
        SELECT id AS title_id, simkl_id, type AS media_type,
               imdb_id, tmdb_id, tvdb_id, mal_id, anilist_id, anidb_id
        FROM titles
        WHERE type = $1 AND simkl_id = $2
        "#,
    )
    .bind(media_type)
    .bind(simkl_id)
    .fetch_optional(&mut *conn)
    .await
}
