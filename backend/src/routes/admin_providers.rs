use axum::{
    extract::{rejection::JsonRejection, Path, Query, State},
    http::StatusCode,
    routing::{get, patch, post},
    Extension, Json, Router,
};
use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    admin::AdminContext,
    client_ip::ClientIp,
    error::{ApiError, ApiResult},
    provider_catalog::{self, ProviderCatalogStatus, SyncCatalogError},
    providers::{
        self, effective_allowed_origins_for, load_effective_providers, normalize_provider_base_url,
        validate_mapping_url_with_origins, validate_video_id, AdminProvider, EffectiveProvider,
        MappingRow, MappingView,
    },
    routes::{audit_admin, page_limit, parse_json, parse_query, parse_uuid_path, validation_error},
    services::{self, parse_title_ref},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(list_providers))
        .route("/providers/sync", post(sync_providers))
        .route("/providers/catalog", patch(update_catalog_settings))
        .route(
            "/providers/{id}",
            patch(update_provider).delete(delete_provider),
        )
        .route("/provider-defaults", patch(update_provider_defaults))
        .route(
            "/provider-mappings",
            get(list_mappings).post(create_mapping),
        )
        .route(
            "/provider-mappings/{id}",
            patch(update_mapping).delete(delete_mapping),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvidersQuery {
    refresh: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogSettingsPatchBody {
    auto_sync: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderDefaultsPatchBody {
    movie: Option<String>,
    tv: Option<String>,
    anime: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderPatchBody {
    name: Option<String>,
    enabled: Option<bool>,
    priority: Option<i32>,
    base_url: Option<String>,
    rights_source: Option<String>,
    rights_url: Option<String>,
    id_types: Option<std::collections::HashMap<String, Option<String>>>,
}

#[derive(FromRow)]
struct ProviderDbRow {
    name: String,
    enabled: bool,
    priority: i32,
    base_url: Option<String>,
    rights_source: Option<String>,
    rights_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MappingsQuery {
    provider_id: Option<String>,
    title_ref: Option<String>,
    page: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateMappingBody {
    provider_id: String,
    title_ref: String,
    #[serde(rename = "type")]
    media_type: String,
    video_id: String,
    url: Option<String>,
    season: Option<i32>,
    episode: Option<i32>,
    rights_source: String,
    rights_url: Option<String>,
    label: Option<String>,
    is_trailer: Option<bool>,
    source_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateMappingBody {
    video_id: Option<String>,
    url: Option<String>,
    season: Option<i32>,
    episode: Option<i32>,
    rights_source: Option<String>,
    rights_url: Option<String>,
    label: Option<String>,
    is_trailer: Option<bool>,
    active: Option<bool>,
}

fn mapping_not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "MAPPING_NOT_FOUND",
        "Mapping not found",
    )
}

fn provider_not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "PROVIDER_NOT_FOUND",
        "Provider not found",
    )
}

fn provider_mapping_unsupported() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "PROVIDER_MAPPING_UNSUPPORTED",
        "This provider does not accept admin mappings",
    )
}

fn source_type_disabled() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "PROVIDER_SOURCE_TYPE_DISABLED",
        "This source type is not supported yet",
    )
}

fn normalize_provider_name(raw: &str) -> ApiResult<String> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if !(1..=100).contains(&len) || trimmed.chars().any(char::is_control) {
        return Err(validation_error(
            "name",
            "name must be 1..100 printable characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_rights_source(raw: &str) -> ApiResult<String> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if !(3..=1024).contains(&len) {
        return Err(validation_error(
            "rights_source",
            "rights_source must be 3..1024 characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_rights_url(raw: Option<&str>, field: &str) -> ApiResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > 2048 {
        return Err(validation_error(
            field,
            "rights_url must be at most 2048 characters",
        ));
    }
    let url = url::Url::parse(trimmed)
        .map_err(|_| validation_error(field, "rights_url must be a valid URL"))?;
    if url.scheme() != "https" {
        return Err(validation_error(field, "rights_url must use https"));
    }
    Ok(Some(trimmed.to_string()))
}

fn validate_label(raw: Option<&str>) -> ApiResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let len = trimmed.chars().count();
    if !(1..=100).contains(&len) {
        return Err(validation_error("label", "label must be 1..100 characters"));
    }
    Ok(Some(trimmed.to_string()))
}

fn validate_media_type(raw: &str) -> ApiResult<String> {
    let media = raw.trim().to_ascii_lowercase();
    if !matches!(media.as_str(), "movie" | "tv" | "anime") {
        return Err(validation_error("type", "type must be movie, tv, or anime"));
    }
    Ok(media)
}

fn validate_slot(
    media_type: &str,
    is_trailer: bool,
    season: Option<i32>,
    episode: Option<i32>,
) -> ApiResult<(Option<i32>, Option<i32>)> {
    if media_type == "movie" {
        if season.is_some() || episode.is_some() {
            return Err(validation_error(
                "season",
                "season and episode must be empty for a movie",
            ));
        }
        return Ok((None, None));
    }
    if is_trailer && season.is_none() && episode.is_none() {
        return Ok((None, None));
    }
    match (season, episode) {
        (Some(season), Some(episode)) => {
            if !(1..=9999).contains(&season) {
                return Err(validation_error("season", "season must be 1..9999"));
            }
            if !(1..=99_999).contains(&episode) {
                return Err(validation_error("episode", "episode must be 1..99999"));
            }
            Ok((Some(season), Some(episode)))
        }
        _ => Err(validation_error(
            "season",
            "season and episode are required together for tv and anime",
        )),
    }
}

fn validate_video_id_field(provider_id: &str, video_id: &str) -> ApiResult<String> {
    let trimmed = video_id.trim();
    validate_video_id(provider_id, trimmed)
        .map_err(|reason| validation_error("video_id", reason))?;
    Ok(trimmed.to_string())
}

fn validate_mapping_url_field(
    provider_id: &str,
    raw: &str,
    base_url: Option<&str>,
    allowed_origins: &[String],
) -> ApiResult<String> {
    let trimmed = raw.trim();
    validate_mapping_url_with_origins(provider_id, trimmed, base_url, allowed_origins)
        .map_err(|reason| validation_error("url", reason))?;
    Ok(trimmed.to_string())
}

fn map_mapping_write_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(db_error) = &error {
        if db_error.is_unique_violation() {
            return validation_error(
                "video_id",
                "a mapping for this provider, title, slot, and video already exists",
            );
        }
        if db_error.message().contains("provider_mappings_")
            || db_error.message().contains("check constraint")
        {
            return validation_error("mapping", "mapping violates a storage constraint");
        }
    }
    ApiError::internal(error)
}

async fn load_mapping_row(
    conn: &mut sqlx::PgConnection,
    mapping_id: Uuid,
) -> Result<Option<MappingRow>, sqlx::Error> {
    sqlx::query_as::<_, MappingRow>(
        r#"
        SELECT m.id, m.provider_id, t.simkl_id, t.type AS media_type,
               m.season_number, m.episode_number, m.video_id, m.url,
               m.rights_source, m.rights_url, m.label, m.is_trailer, m.enabled,
               m.created_at, m.updated_at
        FROM provider_mappings m
        JOIN titles t ON t.id = m.title_id
        WHERE m.id = $1
    "#,
    )
    .bind(mapping_id)
    .fetch_optional(&mut *conn)
    .await
}

async fn providers_payload(state: &AppState, refresh: bool) -> ApiResult<Value> {
    let items = providers::list_admin_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let defaults = providers::load_provider_defaults(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let catalog = provider_catalog::catalog_status(
        &state.pool,
        state.config.provider_data_url.as_deref(),
        refresh,
    )
    .await;
    Ok(json!({ "items": items, "defaults": defaults, "catalog": catalog }))
}

async fn list_providers(
    State(state): State<AppState>,
    _admin: AdminContext,
    payload: Result<Query<ProvidersQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<Value>> {
    let query = parse_query(payload)?;
    let refresh = matches!(
        query.refresh.as_deref().map(str::trim),
        Some("1") | Some("true")
    );
    Ok(Json(providers_payload(&state, refresh).await?))
}

async fn sync_providers(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
) -> ApiResult<Json<Value>> {
    let context = admin.0;
    let before = provider_catalog::catalog_status(
        &state.pool,
        state.config.provider_data_url.as_deref(),
        false,
    )
    .await;
    let (document, catalog): (_, ProviderCatalogStatus) =
        provider_catalog::sync_catalog(&state.pool, state.config.provider_data_url.as_deref())
            .await
            .map_err(|error| match error {
                SyncCatalogError::NotConfigured => ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "PROVIDER_CATALOG_NOT_CONFIGURED",
                    "Provider catalog URL is not configured",
                ),
                SyncCatalogError::Fetch(reason) => ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "PROVIDER_CATALOG_UNAVAILABLE",
                    "Could not fetch provider catalog",
                )
                .with_details(json!({ "reason": reason })),
                SyncCatalogError::Database(error) => ApiError::internal(error),
            })?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    audit_admin(
        &mut tx,
        &context,
        "admin.provider_catalog.sync",
        Some("provider_catalog"),
        None,
        Some("providers.json"),
        Some(document.version.as_str()),
        json!({
            "previous_version": before.installed_version,
            "remote_before": before.remote_version,
            "installed_version": catalog.installed_version,
            "provider_count": document.providers.len(),
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    let mut response = providers_payload(&state, false).await?;
    if let Some(object) = response.as_object_mut() {
        object.insert("catalog".to_string(), json!(catalog));
    }
    Ok(Json(response))
}

async fn update_catalog_settings(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<CatalogSettingsPatchBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let context = admin.0;
    let body = parse_json(payload)?;
    let previous = provider_catalog::load_auto_sync_enabled(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    provider_catalog::save_auto_sync_enabled(&mut tx, body.auto_sync)
        .await
        .map_err(ApiError::internal)?;
    audit_admin(
        &mut tx,
        &context,
        "admin.provider_catalog.update_settings",
        Some("provider_catalog"),
        None,
        Some("providers.json"),
        Some("auto_sync"),
        json!({
            "previous_auto_sync": previous,
            "auto_sync": body.auto_sync,
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(providers_payload(&state, false).await?))
}

fn validate_default_provider(
    definitions: &[EffectiveProvider],
    media_type: &str,
    provider_id: &str,
) -> ApiResult<String> {
    let trimmed = provider_id.trim();
    let Some(meta) = definitions.iter().find(|provider| provider.id == trimmed) else {
        return Err(validation_error(
            media_type,
            "default provider must be a known provider",
        ));
    };
    if !meta.supports_type(media_type) {
        return Err(validation_error(
            media_type,
            "default provider does not support this media type",
        ));
    }
    Ok(trimmed.to_string())
}

async fn update_provider_defaults(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<ProviderDefaultsPatchBody>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let context = admin.0;
    let body = parse_json(payload)?;
    if body.movie.is_none() && body.tv.is_none() && body.anime.is_none() {
        return Err(validation_error(
            "request",
            "At least one default provider field is required",
        ));
    }
    let before = providers::load_provider_defaults(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let definitions = load_effective_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let movie = match body.movie.as_deref() {
        Some(value) => validate_default_provider(&definitions, "movie", value)?,
        None => before.movie.clone(),
    };
    let tv = match body.tv.as_deref() {
        Some(value) => validate_default_provider(&definitions, "tv", value)?,
        None => before.tv.clone(),
    };
    let anime = match body.anime.as_deref() {
        Some(value) => validate_default_provider(&definitions, "anime", value)?,
        None => before.anime.clone(),
    };

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    for (media_type, provider_id) in [("movie", &movie), ("tv", &tv), ("anime", &anime)] {
        sqlx::query(
            r#"
            INSERT INTO provider_type_defaults (media_type, provider_id, updated_at)
            VALUES ($1, $2, now())
            ON CONFLICT (media_type) DO UPDATE
            SET provider_id = EXCLUDED.provider_id, updated_at = now()
            "#,
        )
        .bind(media_type)
        .bind(provider_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    }
    audit_admin(
        &mut tx,
        &context,
        "admin.provider_defaults.update",
        Some("provider_defaults"),
        None,
        Some("defaults"),
        Some("provider-defaults"),
        json!({
            "before": before,
            "after": { "movie": movie, "tv": tv, "anime": anime },
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(json!({
        "defaults": { "movie": movie, "tv": tv, "anime": anime }
    })))
}

async fn delete_provider(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    Path(provider_id): Path<String>,
) -> ApiResult<StatusCode> {
    let context = admin.0;
    let definitions = load_effective_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if !definitions
        .iter()
        .any(|provider| provider.id == provider_id)
    {
        return Err(provider_not_found());
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let existing = sqlx::query_as::<_, ProviderDbRow>(
        r#"
        SELECT name, enabled, priority, base_url, rights_source, rights_url
        FROM providers
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(&provider_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?
    .ok_or_else(provider_not_found)?;

    let default_types: Vec<String> = sqlx::query_scalar(
        "SELECT media_type FROM provider_type_defaults WHERE provider_id = $1 ORDER BY media_type",
    )
    .bind(&provider_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    if !default_types.is_empty() {
        return Err(validation_error(
            "provider",
            &format!(
                "provider is the default for {}; change defaults first",
                default_types.join(", ")
            ),
        ));
    }
    let mapping_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM provider_mappings WHERE provider_id = $1")
            .bind(&provider_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    if mapping_count > 0 {
        return Err(validation_error(
            "provider",
            "provider still has mappings; delete mappings first",
        ));
    }

    sqlx::query("DELETE FROM providers WHERE id = $1")
        .bind(&provider_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    sqlx::query(
        r#"
        INSERT INTO provider_catalog_tombstones (provider_id)
        VALUES ($1)
        ON CONFLICT (provider_id) DO NOTHING
        "#,
    )
    .bind(&provider_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    audit_admin(
        &mut tx,
        &context,
        "admin.provider.delete",
        Some("provider"),
        None,
        Some(&existing.name),
        Some(&provider_id),
        json!({
            "before": {
                "name": existing.name,
                "enabled": existing.enabled,
                "priority": existing.priority,
                "base_url": existing.base_url,
                "rights_source": existing.rights_source,
                "rights_url": existing.rights_url,
            },
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_provider(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    Path(provider_id): Path<String>,
    payload: Result<Json<ProviderPatchBody>, JsonRejection>,
) -> ApiResult<Json<AdminProvider>> {
    let context = admin.0;
    let body = parse_json(payload)?;
    if body.name.is_none()
        && body.enabled.is_none()
        && body.priority.is_none()
        && body.base_url.is_none()
        && body.rights_source.is_none()
        && body.rights_url.is_none()
        && body.id_types.is_none()
    {
        return Err(validation_error(
            "request",
            "At least one provider field is required",
        ));
    }
    let definitions = load_effective_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let Some(meta) = definitions
        .iter()
        .find(|provider| provider.id == provider_id)
    else {
        return Err(provider_not_found());
    };
    if let Some(priority) = body.priority {
        if !(0..=1_000_000).contains(&priority) {
            return Err(validation_error("priority", "priority must be >= 0"));
        }
    }
    let name_patch = match body.name.as_deref() {
        Some(raw) => Some(normalize_provider_name(raw)?),
        None => None,
    };
    let rights_source_patch: Option<Option<String>> = match body.rights_source.as_deref() {
        Some(raw) if raw.trim().is_empty() => Some(None),
        Some(raw) => Some(Some(normalize_rights_source(raw)?)),
        None => None,
    };
    let rights_url_patch = normalize_rights_url(body.rights_url.as_deref(), "rights_url")?;
    let base_url_patch: Option<Option<String>> = match body.base_url.as_deref() {
        Some(raw) if raw.trim().is_empty() => Some(None),
        Some(raw) => Some(Some(
            normalize_provider_base_url(raw)
                .map_err(|reason| validation_error("base_url", reason))?,
        )),
        None => None,
    };
    if matches!(base_url_patch, Some(Some(_))) && meta.default_base_url.is_none() {
        return Err(validation_error(
            "base_url",
            "this provider does not use a hostname / base URL",
        ));
    }
    let mut id_type_patch: Option<HashMap<String, Option<String>>> = None;
    if let Some(raw_patch) = body.id_types.as_ref() {
        let mut validated = HashMap::new();
        for (media_type, raw_value) in raw_patch {
            if !matches!(media_type.as_str(), "movie" | "tv" | "anime") {
                return Err(validation_error(
                    "id_types",
                    "id_types keys must be movie, tv, or anime",
                ));
            }
            if !meta.supports_type(media_type) {
                return Err(validation_error(
                    "id_types",
                    "provider does not support this media type",
                ));
            }
            let value = match raw_value {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if !crate::providers::is_supported_id_type(trimmed) {
                        return Err(validation_error("id_types", "unsupported external ID type"));
                    }
                    Some(trimmed.to_string())
                }
                None => None,
            };
            validated.insert(media_type.clone(), value);
        }
        id_type_patch = Some(validated);
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let existing = sqlx::query_as::<_, ProviderDbRow>(
        r#"
        SELECT name, enabled, priority, base_url, rights_source, rights_url
        FROM providers
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(&provider_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?
    .ok_or_else(provider_not_found)?;

    let new_name = name_patch.unwrap_or_else(|| existing.name.clone());
    let new_enabled = body.enabled.unwrap_or(existing.enabled);
    let new_priority = body.priority.unwrap_or(existing.priority);
    let new_base_url = base_url_patch.unwrap_or_else(|| existing.base_url.clone());
    let new_rights_source = rights_source_patch.unwrap_or_else(|| existing.rights_source.clone());
    let new_rights_url = rights_url_patch.or_else(|| existing.rights_url.clone());

    if new_enabled
        && new_rights_source
            .as_deref()
            .map(|value| value.trim().chars().count() < 3)
            .unwrap_or(true)
    {
        return Err(validation_error(
            "rights_source",
            "rights_source is required before a provider can be enabled",
        ));
    }

    let updated = sqlx::query_as::<_, ProviderDbRow>(
        r#"
        UPDATE providers
        SET name = $2,
            enabled = $3,
            priority = $4,
            rights_source = $5,
            rights_url = $6,
            base_url = $7,
            admin_disabled = CASE WHEN $8 THEN $3 = false ELSE admin_disabled END
        WHERE id = $1
        RETURNING name, enabled, priority, base_url, rights_source, rights_url
        "#,
    )
    .bind(&provider_id)
    .bind(&new_name)
    .bind(new_enabled)
    .bind(new_priority)
    .bind(&new_rights_source)
    .bind(&new_rights_url)
    .bind(&new_base_url)
    .bind(body.enabled.is_some())
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| {
        if let sqlx::Error::Database(db_error) = &error {
            if db_error
                .message()
                .contains("PROVIDER_RIGHTS_SOURCE_REQUIRED")
            {
                return validation_error(
                    "rights_source",
                    "rights_source is required before a provider can be enabled",
                );
            }
            if db_error.message().contains("providers_") {
                return validation_error(
                    "provider",
                    "provider update violates a storage constraint",
                );
            }
        }
        ApiError::internal(error)
    })?;

    let before_overrides: Value = sqlx::query_scalar(
        "SELECT overrides FROM provider_id_type_overrides WHERE provider_id = $1",
    )
    .bind(&provider_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?
    .unwrap_or_else(|| json!({}));
    if let Some(patch) = id_type_patch.as_ref() {
        let mut current: HashMap<String, String> =
            serde_json::from_value(before_overrides.clone()).unwrap_or_default();
        for (media_type, value) in patch {
            match value {
                Some(id_type) => {
                    current.insert(media_type.clone(), id_type.clone());
                }
                None => {
                    current.remove(media_type);
                }
            }
        }
        if current.is_empty() {
            sqlx::query("DELETE FROM provider_id_type_overrides WHERE provider_id = $1")
                .bind(&provider_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::internal)?;
        } else {
            sqlx::query(
                r#"
                INSERT INTO provider_id_type_overrides (provider_id, overrides)
                VALUES ($1, $2)
                ON CONFLICT (provider_id) DO UPDATE
                SET overrides = EXCLUDED.overrides, updated_at = now()
                "#,
            )
            .bind(&provider_id)
            .bind(json!(current))
            .execute(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
        }
    }
    audit_admin(
        &mut tx,
        &context,
        "admin.provider.update",
        Some("provider"),
        None,
        Some(updated.name.as_str()),
        Some(&provider_id),
        json!({
            "before": {
                "name": existing.name,
                "enabled": existing.enabled,
                "priority": existing.priority,
                "base_url": existing.base_url,
                "rights_source": existing.rights_source,
                "rights_url": existing.rights_url,
                "id_types": before_overrides,
            },
            "after": {
                "name": updated.name,
                "enabled": updated.enabled,
                "priority": updated.priority,
                "base_url": updated.base_url,
                "rights_source": updated.rights_source,
                "rights_url": updated.rights_url,
                "id_types": id_type_patch,
            },
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;

    let definitions_after = load_effective_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let meta = definitions_after
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or_else(provider_not_found)?;
    Ok(Json(AdminProvider {
        id: meta.id.clone(),
        name: updated.name.clone(),
        enabled: updated.enabled,
        priority: updated.priority,
        supported_types: meta.supported_types.clone(),
        source_type: "direct".to_string(),
        capabilities: meta.capabilities,
        allowed_origins: effective_allowed_origins_for(meta, updated.base_url.as_deref()),
        base_url: updated.base_url,
        rights_source: updated.rights_source,
        rights_url: updated.rights_url,
        supports_admin_mappings: meta.supports_admin_mappings,
        external_audio_switch: meta.external_audio_switch,
        adapter: meta.adapter.clone(),
        id_types: meta
            .id_types
            .iter()
            .filter_map(|(media_type, values)| {
                values
                    .first()
                    .map(|value| (media_type.clone(), value.clone()))
            })
            .collect(),
        default_id_types: meta.default_id_types.clone(),
        id_type_overrides: meta.id_type_overrides.clone(),
        postmessage: meta.postmessage.clone(),
    }))
}

async fn list_mappings(
    State(state): State<AppState>,
    _admin: AdminContext,
    payload: Result<Query<MappingsQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Json<Value>> {
    let query = parse_query(payload)?;
    let provider_filter = query
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    if let Some(provider_id) = provider_filter.as_deref() {
        let definitions = load_effective_providers(&state.pool)
            .await
            .map_err(ApiError::internal)?;
        if !definitions
            .iter()
            .any(|provider| provider.id == provider_id)
        {
            return Err(provider_not_found());
        }
    }
    let simkl_filter = match query
        .title_ref
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some(raw) => Some(parse_title_ref(raw).map_err(ApiError::from)?),
        None => None,
    };
    let (page, limit, offset) = page_limit(query.page, query.limit, 24, 100)?;

    let rows = sqlx::query_as::<_, MappingRow>(
        r#"
        SELECT m.id, m.provider_id, t.simkl_id, t.type AS media_type,
               m.season_number, m.episode_number, m.video_id, m.url,
               m.rights_source, m.rights_url, m.label, m.is_trailer, m.enabled,
               m.created_at, m.updated_at
        FROM provider_mappings m
        JOIN titles t ON t.id = m.title_id
        WHERE ($1::text IS NULL OR m.provider_id = $1)
          AND ($2::bigint IS NULL OR t.simkl_id = $2)
        ORDER BY m.created_at DESC, m.id DESC
        LIMIT $3 OFFSET $4
    "#,
    )
    .bind(provider_filter.as_deref())
    .bind(simkl_filter)
    .bind(limit + 1)
    .bind(offset)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    let items: Vec<MappingView> = rows.iter().map(MappingRow::to_view).collect();
    Ok(Json(json!({
        "items": items,
        "page": page,
        "limit": limit,
        "has_more": has_more,
    })))
}

async fn create_mapping(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    payload: Result<Json<CreateMappingBody>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<MappingView>)> {
    let context = admin.0;
    let body = parse_json(payload)?;
    if let Some(source_type) = body.source_type.as_deref() {
        if source_type.trim() != "direct" {
            return Err(source_type_disabled());
        }
    }
    let provider_id = body.provider_id.trim().to_string();
    let definitions = load_effective_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let Some(meta) = definitions
        .iter()
        .find(|provider| provider.id == provider_id)
    else {
        return Err(provider_not_found());
    };
    if !meta.supports_admin_mappings {
        return Err(provider_mapping_unsupported());
    }
    let simkl_id = parse_title_ref(&body.title_ref).map_err(ApiError::from)?;
    let media_type = validate_media_type(&body.media_type)?;
    let video_id = validate_video_id_field(&provider_id, &body.video_id)?;
    let rights_source = normalize_rights_source(&body.rights_source)?;
    let rights_url = normalize_rights_url(body.rights_url.as_deref(), "rights_url")?;
    let label = validate_label(body.label.as_deref())?;
    let is_trailer = body.is_trailer.unwrap_or(false);
    let (season, episode) = validate_slot(&media_type, is_trailer, body.season, body.episode)?;
    let provider_row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT base_url FROM providers WHERE id = $1")
            .bind(&provider_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    let Some((provider_base_url,)) = provider_row else {
        return Err(provider_not_found());
    };
    let allowed_origins = effective_allowed_origins_for(meta, provider_base_url.as_deref());
    let url = match body
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => Some(validate_mapping_url_field(
            &provider_id,
            raw,
            provider_base_url.as_deref(),
            &allowed_origins,
        )?),
        None => None,
    };

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let title = services::titles::ensure_title(&mut tx, &media_type, simkl_id)
        .await
        .map_err(ApiError::internal)?;

    let mapping_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO provider_mappings
            (provider_id, title_id, season_number, episode_number, video_id,
             url, source_type, rights_source, rights_url, label, is_trailer, enabled)
        VALUES ($1, $2, $3, $4, $5, $6, 'direct', $7, $8, $9, $10, true)
        RETURNING id
        "#,
    )
    .bind(&provider_id)
    .bind(title.title_id)
    .bind(season)
    .bind(episode)
    .bind(&video_id)
    .bind(&url)
    .bind(&rights_source)
    .bind(&rights_url)
    .bind(&label)
    .bind(is_trailer)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_mapping_write_error)?;

    let mapping_id_text = mapping_id.to_string();
    audit_admin(
        &mut tx,
        &context,
        "admin.provider_mapping.create",
        Some("provider_mapping"),
        None,
        Some(&provider_id),
        Some(&mapping_id_text),
        json!({
            "provider_id": provider_id,
            "title_ref": services::format_title_ref(simkl_id),
            "type": media_type,
            "season": season,
            "episode": episode,
            "video_id": video_id,
            "is_trailer": is_trailer,
        }),
        client_ip.0,
    )
    .await?;

    let row = load_mapping_row(&mut tx, mapping_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(mapping_not_found)?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(row.to_view())))
}

async fn update_mapping(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    Path(mapping_id_raw): Path<String>,
    payload: Result<Json<UpdateMappingBody>, JsonRejection>,
) -> ApiResult<Json<MappingView>> {
    let context = admin.0;
    let mapping_id = parse_uuid_path(&mapping_id_raw, mapping_not_found())?;
    let body = parse_json(payload)?;
    if body.video_id.is_none()
        && body.url.is_none()
        && body.season.is_none()
        && body.episode.is_none()
        && body.rights_source.is_none()
        && body.rights_url.is_none()
        && body.label.is_none()
        && body.is_trailer.is_none()
        && body.active.is_none()
    {
        return Err(validation_error(
            "request",
            "At least one mapping field is required",
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let existing = sqlx::query_as::<_, MappingRow>(
        r#"
        SELECT m.id, m.provider_id, t.simkl_id, t.type AS media_type,
               m.season_number, m.episode_number, m.video_id, m.url,
               m.rights_source, m.rights_url, m.label, m.is_trailer, m.enabled,
               m.created_at, m.updated_at
        FROM provider_mappings m
        JOIN titles t ON t.id = m.title_id
        WHERE m.id = $1
        FOR UPDATE OF m
    "#,
    )
    .bind(mapping_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?
    .ok_or_else(mapping_not_found)?;

    let new_video_id = match body.video_id.as_deref() {
        Some(raw) => validate_video_id_field(&existing.provider_id, raw)?,
        None => existing.video_id.clone(),
    };
    let provider_base_url: Option<String> =
        sqlx::query_scalar("SELECT base_url FROM providers WHERE id = $1")
            .bind(&existing.provider_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::internal)?
            .flatten();
    let definitions = load_effective_providers(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let allowed_origins = definitions
        .iter()
        .find(|provider| provider.id == existing.provider_id)
        .map(|provider| effective_allowed_origins_for(provider, provider_base_url.as_deref()))
        .unwrap_or_default();
    let new_url = match body.url.as_deref() {
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(validate_mapping_url_field(
            &existing.provider_id,
            raw,
            provider_base_url.as_deref(),
            &allowed_origins,
        )?),
        None => existing.url.clone(),
    };
    let new_rights_source = match body.rights_source.as_deref() {
        Some(raw) => normalize_rights_source(raw)?,
        None => existing.rights_source.clone(),
    };
    let new_rights_url = match body.rights_url.as_deref() {
        Some(raw) => normalize_rights_url(Some(raw), "rights_url")?,
        None => existing.rights_url.clone(),
    };
    let new_label = match body.label.as_deref() {
        Some(raw) => validate_label(Some(raw))?,
        None => existing.label.clone(),
    };
    let new_is_trailer = body.is_trailer.unwrap_or(existing.is_trailer);
    let new_season = body.season.or(existing.season_number);
    let new_episode = body.episode.or(existing.episode_number);
    let (new_season, new_episode) = validate_slot(
        &existing.media_type,
        new_is_trailer,
        new_season,
        new_episode,
    )?;
    let new_enabled = body.active.unwrap_or(existing.enabled);

    sqlx::query(
        r#"
        UPDATE provider_mappings
        SET season_number = $2,
            episode_number = $3,
            video_id = $4,
            url = $5,
            rights_source = $6,
            rights_url = $7,
            label = $8,
            is_trailer = $9,
            enabled = $10
        WHERE id = $1
        "#,
    )
    .bind(mapping_id)
    .bind(new_season)
    .bind(new_episode)
    .bind(&new_video_id)
    .bind(&new_url)
    .bind(&new_rights_source)
    .bind(&new_rights_url)
    .bind(&new_label)
    .bind(new_is_trailer)
    .bind(new_enabled)
    .execute(&mut *tx)
    .await
    .map_err(map_mapping_write_error)?;

    let mapping_id_text = mapping_id.to_string();
    audit_admin(
        &mut tx,
        &context,
        "admin.provider_mapping.update",
        Some("provider_mapping"),
        None,
        Some(&existing.provider_id),
        Some(&mapping_id_text),
        json!({
            "provider_id": existing.provider_id,
            "title_ref": services::format_title_ref(existing.simkl_id),
            "type": existing.media_type,
            "active": new_enabled,
            "is_trailer": new_is_trailer,
            "season": new_season,
            "episode": new_episode,
        }),
        client_ip.0,
    )
    .await?;

    let row = load_mapping_row(&mut tx, mapping_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(mapping_not_found)?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(row.to_view()))
}

async fn delete_mapping(
    State(state): State<AppState>,
    admin: AdminContext,
    Extension(client_ip): Extension<ClientIp>,
    Path(mapping_id_raw): Path<String>,
) -> ApiResult<StatusCode> {
    let context = admin.0;
    let mapping_id = parse_uuid_path(&mapping_id_raw, mapping_not_found())?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    let existing = load_mapping_row(&mut tx, mapping_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(mapping_not_found)?;
    let deleted = sqlx::query("DELETE FROM provider_mappings WHERE id = $1")
        .bind(mapping_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    if deleted.rows_affected() == 0 {
        return Err(mapping_not_found());
    }
    let mapping_id_text = mapping_id.to_string();
    audit_admin(
        &mut tx,
        &context,
        "admin.provider_mapping.delete",
        Some("provider_mapping"),
        None,
        Some(&existing.provider_id),
        Some(&mapping_id_text),
        json!({
            "provider_id": existing.provider_id,
            "title_ref": services::format_title_ref(existing.simkl_id),
            "type": existing.media_type,
        }),
        client_ip.0,
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}
