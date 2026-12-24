//! Versioned provider catalog stored in PostgreSQL and optionally refreshed
//! from a remote JSON document. The catalog supplies data-driven provider
//! definitions (URL templates, ID types, capabilities, origins) while the
//! `providers` table keeps admin-owned settings that a sync never overwrites.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Map, Value};
use sqlx::{FromRow, PgConnection, PgPool, Postgres, Transaction};
use tokio::task::JoinHandle;

use crate::{
    audit::{self, AuditEntry},
    providers::ProviderCapabilities,
    time::format_timestamp,
};

pub const DEFAULT_PROVIDER_DATA_URL: &str =
    "https://raw.githubusercontent.com/GoodDay360/tosmerl/main/providers.json";

const REMOTE_SUCCESS_TTL: Duration = Duration::from_secs(300);
const REMOTE_ERROR_TTL: Duration = Duration::from_secs(60);
const REMOTE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CATALOG_BYTES: usize = 512 * 1024;
const MAX_PROVIDERS: usize = 100;
const ID_PATTERN_LEN: usize = 64;
const MEDIA_TYPES: &[&str] = &["movie", "tv", "anime"];

pub const AUTO_SYNC_SETTING_KEY: &str = "provider_catalog.auto_sync";
/// Default interval between automatic catalog update checks (15 minutes).
pub const AUTO_SYNC_INTERVAL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone)]
pub struct CatalogProvider {
    pub id: String,
    pub title: String,
    pub supported_types: Vec<String>,
    /// media type -> ordered external ID types (for example `["tmdb", "imdb"]`).
    pub id_types: HashMap<String, Vec<String>>,
    pub url_schemas: HashMap<String, String>,
    pub allowed_origins: Vec<String>,
    pub capabilities: ProviderCapabilities,
    pub priority: i32,
    pub external_audio_switch: Option<bool>,
    pub supports_admin_mappings: Option<bool>,
    pub adapter: Option<String>,
    pub postmessage: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct CatalogDocument {
    pub version: String,
    pub providers: BTreeMap<String, CatalogProvider>,
    pub raw_providers: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderCatalogStatus {
    pub installed_version: Option<String>,
    pub installed_at: Option<String>,
    pub remote_version: Option<String>,
    pub update_available: bool,
    pub source_url: Option<String>,
    pub error: Option<String>,
    pub auto_sync: bool,
    pub auto_sync_interval_seconds: u64,
}

#[derive(Debug, Clone)]
pub struct InstalledCatalog {
    pub document: CatalogDocument,
    pub source_url: Option<String>,
    pub synced_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct RemoteCacheEntry {
    fetched_at: Instant,
    result: Result<CatalogDocument, String>,
}

static REMOTE_CACHE: OnceLock<Mutex<HashMap<String, RemoteCacheEntry>>> = OnceLock::new();

fn remote_cache() -> &'static Mutex<HashMap<String, RemoteCacheEntry>> {
    REMOTE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn valid_media_type(value: &str) -> bool {
    MEDIA_TYPES.contains(&value)
}

fn valid_id_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= ID_PATTERN_LEN
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

fn strict_provider_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= ID_PATTERN_LEN
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

fn normalize_https_origin(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let candidate = if text.contains("://") {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let url = url::Url::parse(&candidate).ok()?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    if origin == "null" {
        None
    } else {
        Some(origin)
    }
}

fn template_origin(template: &str) -> Option<String> {
    let trimmed = template.trim();
    let rest = trimmed.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty()
        || host.contains('@')
        || host.contains('{')
        || host.contains('}')
        || host.chars().any(char::is_whitespace)
    {
        return None;
    }
    normalize_https_origin(&format!("https://{host}"))
}

fn allowed_placeholders(template: &str) -> Result<(), String> {
    let bytes = template.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => {
                let Some(end_rel) = template[index + 1..].find('}') else {
                    return Err("url_schema has an unclosed placeholder".to_string());
                };
                let name = &template[index + 1..index + 1 + end_rel];
                if !matches!(
                    name,
                    "id" | "season" | "episode" | "audio" | "start_at" | "tmdb"
                ) {
                    return Err(format!(
                        "url_schema has an unsupported placeholder {{{name}}}"
                    ));
                }
                index += end_rel + 2;
            }
            b'}' => return Err("url_schema has an unmatched '}'".to_string()),
            _ => index += 1,
        }
    }
    Ok(())
}

fn parse_media_map_strings(
    raw: Option<&Value>,
    label: &str,
) -> Result<HashMap<String, String>, String> {
    let Some(raw) = raw else {
        return Ok(HashMap::new());
    };
    let Some(object) = raw.as_object() else {
        return Err(format!("{label} must be an object"));
    };
    let mut out = HashMap::new();
    for (key, value) in object {
        if !valid_media_type(key) {
            return Err(format!("{label} has unsupported media type {key}"));
        }
        let Some(text) = value.as_str() else {
            return Err(format!("{label}.{key} must be a string"));
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(format!("{label}.{key} must not be empty"));
        }
        out.insert(key.clone(), trimmed.to_string());
    }
    Ok(out)
}

fn parse_id_types(raw: Option<&Value>) -> Result<HashMap<String, Vec<String>>, String> {
    let Some(raw) = raw else {
        return Ok(HashMap::new());
    };
    let Some(object) = raw.as_object() else {
        return Err("id_type must be an object".to_string());
    };
    let mut out = HashMap::new();
    for (key, value) in object {
        if !valid_media_type(key) {
            return Err(format!("id_type has unsupported media type {key}"));
        }
        let mut values = Vec::new();
        match value {
            Value::String(text) => values.push(text.trim().to_string()),
            Value::Array(items) => {
                for item in items {
                    let Some(text) = item.as_str() else {
                        return Err(format!("id_type.{key} entries must be strings"));
                    };
                    values.push(text.trim().to_string());
                }
            }
            _ => {
                return Err(format!(
                    "id_type.{key} must be a string or array of strings"
                ))
            }
        }
        if values.is_empty() || values.iter().any(|value| !valid_id_token(value)) {
            return Err(format!("id_type.{key} must contain valid ID type names"));
        }
        out.insert(key.clone(), values);
    }
    Ok(out)
}

fn parse_supported_types(raw: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let Some(items) = raw.as_array() else {
        return Err("supported_types must be an array".to_string());
    };
    let mut out = Vec::new();
    for item in items {
        let Some(text) = item.as_str() else {
            return Err("supported_types entries must be strings".to_string());
        };
        if !valid_media_type(text) {
            return Err(format!("supported_types has unsupported media type {text}"));
        }
        if !out.iter().any(|existing| existing == text) {
            out.push(text.to_string());
        }
    }
    Ok(out)
}

fn parse_capabilities(raw: Option<&Value>) -> Result<ProviderCapabilities, String> {
    let Some(raw) = raw else {
        return Ok(ProviderCapabilities {
            progress: false,
            seek: false,
            resume: false,
            subtitles: false,
        });
    };
    let Some(object) = raw.as_object() else {
        return Err("capabilities must be an object".to_string());
    };
    let read = |key: &str| -> Result<bool, String> {
        match object.get(key) {
            None => Ok(false),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => Err(format!("capabilities.{key} must be a boolean")),
        }
    };
    Ok(ProviderCapabilities {
        progress: read("progress")?,
        seek: read("seek")?,
        resume: read("resume")?,
        subtitles: read("subtitles")?,
    })
}

fn parse_origins(raw: Option<&Value>, legacy_alias: Option<&Value>) -> Result<Vec<String>, String> {
    let list = raw
        .or(legacy_alias)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in &list {
        let Some(text) = item.as_str() else {
            return Err("allowed_origins entries must be strings".to_string());
        };
        let Some(origin) = normalize_https_origin(text) else {
            return Err(format!(
                "allowed_origins entry is not an https origin: {text}"
            ));
        };
        if !out.contains(&origin) {
            out.push(origin);
        }
    }
    Ok(out)
}

fn parse_provider_entry(id: &str, raw: &Value) -> Result<CatalogProvider, String> {
    if !strict_provider_id(id) {
        return Err(format!("invalid provider id: {id}"));
    }
    let Some(object) = raw.as_object() else {
        return Err(format!("provider {id} must be an object"));
    };
    let title = object
        .get("title")
        .or_else(|| object.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(id)
        .to_string();
    if title.chars().count() > 100 || title.chars().any(char::is_control) {
        return Err(format!(
            "provider {id} title must be 1..100 printable characters"
        ));
    }
    let id_types = parse_id_types(object.get("id_type").or_else(|| object.get("idType")))?;
    let mut url_schemas = parse_media_map_strings(
        object.get("url_schema").or_else(|| object.get("urlSchema")),
        "url_schema",
    )?;
    for (media_type, template) in &url_schemas {
        if template_origin(template).is_none() {
            return Err(format!(
                "provider {id} url_schema.{media_type} must start with an https origin"
            ));
        }
        allowed_placeholders(template)
            .map_err(|reason| format!("provider {id} url_schema.{media_type}: {reason}"))?;
    }
    let mut supported_types = parse_supported_types(
        object
            .get("supported_types")
            .or_else(|| object.get("supportedTypes")),
    )?;
    if supported_types.is_empty() {
        let mut derived = HashSet::new();
        for key in id_types.keys().chain(url_schemas.keys()) {
            if valid_media_type(key) {
                derived.insert(key.clone());
            }
        }
        supported_types = MEDIA_TYPES
            .iter()
            .filter(|media_type| derived.contains(**media_type))
            .map(|value| (*value).to_string())
            .collect();
    }
    if supported_types.is_empty() {
        return Err(format!(
            "provider {id} must support at least one media type"
        ));
    }
    url_schemas.retain(|media_type, _| supported_types.contains(media_type));
    let mut allowed_origins = parse_origins(
        object
            .get("allowed_origins")
            .or_else(|| object.get("allowedOrigins")),
        object.get("allowed_navigation_origin"),
    )?;
    if allowed_origins.is_empty() {
        for template in url_schemas.values() {
            if let Some(origin) = template_origin(template) {
                if !allowed_origins.contains(&origin) {
                    allowed_origins.push(origin);
                }
            }
        }
    }
    let capabilities = parse_capabilities(object.get("capabilities"))?;
    let priority = match object.get("priority") {
        None => 100,
        Some(value) => value
            .as_i64()
            .filter(|value| (0..=1_000_000).contains(value))
            .ok_or_else(|| format!("provider {id} priority must be an integer >= 0"))?
            as i32,
    };
    let optional_bool = |key: &str| -> Result<Option<bool>, String> {
        match object.get(key) {
            None => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(format!("provider {id} {key} must be a boolean")),
        }
    };
    let external_audio_switch =
        optional_bool("external_audio_switch")?.or(optional_bool("externalAudioSwitch")?);
    let supports_admin_mappings = optional_bool("supports_admin_mappings")?;
    let adapter = match object.get("adapter") {
        None => None,
        Some(Value::String(value)) if strict_provider_id(value.trim()) => {
            Some(value.trim().to_string())
        }
        Some(_) => return Err(format!("provider {id} adapter must be a provider id")),
    };
    let postmessage = match object.get("postmessage").or_else(|| object.get("postMessage")) {
        None => None,
        Some(value) if value.is_object() => Some(value.clone()),
        Some(_) => return Err(format!("provider {id} postmessage must be an object")),
    };
    Ok(CatalogProvider {
        id: id.to_string(),
        title,
        supported_types,
        id_types,
        url_schemas,
        allowed_origins,
        capabilities,
        priority,
        external_audio_switch,
        supports_admin_mappings,
        adapter,
        postmessage,
    })
}

fn normalize_version(raw: &Value) -> Option<String> {
    match raw {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(char::is_control) {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => None,
    }
}

pub fn parse_catalog_parts(version: &Value, providers: &Value) -> Result<CatalogDocument, String> {
    let version = normalize_version(version).ok_or_else(|| {
        "catalog version is required and must be a number or non-empty string".to_string()
    })?;
    let Some(entries) = providers.as_object() else {
        return Err("catalog providers must be an object".to_string());
    };
    if entries.len() > MAX_PROVIDERS {
        return Err(format!(
            "catalog has too many providers (max {MAX_PROVIDERS})"
        ));
    }
    let mut parsed = BTreeMap::new();
    for (id, value) in entries {
        let provider = parse_provider_entry(id, value)?;
        parsed.insert(id.clone(), provider);
    }
    Ok(CatalogDocument {
        version,
        providers: parsed,
        raw_providers: Value::Object(entries.clone()),
    })
}

pub fn parse_catalog_document(raw: &Value) -> Result<CatalogDocument, String> {
    let Some(object) = raw.as_object() else {
        return Err("catalog root must be an object".to_string());
    };
    let Some(version) = object.get("version") else {
        return Err("catalog must include a version field".to_string());
    };
    let Some(providers) = object.get("providers") else {
        return Err("catalog must include a providers object".to_string());
    };
    parse_catalog_parts(version, providers)
}

async fn fetch_remote(data_url: &str) -> Result<CatalogDocument, String> {
    let client = reqwest::Client::builder()
        .timeout(REMOTE_TIMEOUT)
        .build()
        .map_err(|error| format!("could not create HTTP client: {error}"))?;
    let response = client
        .get(data_url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| format!("provider catalog request failed: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "provider catalog request returned {}",
            response.status()
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| format!("could not read provider catalog: {error}"))?;
    if bytes.len() > MAX_CATALOG_BYTES {
        return Err("provider catalog is too large".to_string());
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("provider catalog is not valid JSON: {error}"))?;
    parse_catalog_document(&value)
}

pub async fn fetch_remote_catalog(
    data_url: &str,
    refresh: bool,
) -> Result<CatalogDocument, String> {
    let url = data_url.trim();
    if url.is_empty() {
        return Err("provider catalog URL is not configured".to_string());
    }
    if !refresh {
        if let Ok(cache) = remote_cache().lock() {
            if let Some(entry) = cache.get(url) {
                let ttl = if entry.result.is_ok() {
                    REMOTE_SUCCESS_TTL
                } else {
                    REMOTE_ERROR_TTL
                };
                if entry.fetched_at.elapsed() < ttl {
                    return entry.result.clone();
                }
            }
        }
    }
    let result = fetch_remote(url).await;
    if let Ok(mut cache) = remote_cache().lock() {
        cache.insert(
            url.to_string(),
            RemoteCacheEntry {
                fetched_at: Instant::now(),
                result: result.clone(),
            },
        );
    }
    result
}

#[derive(FromRow)]
struct InstalledCatalogRow {
    version: String,
    providers: Value,
    source_url: Option<String>,
    synced_at: DateTime<Utc>,
}

pub async fn load_installed_catalog(
    pool: &PgPool,
) -> Result<Option<InstalledCatalog>, sqlx::Error> {
    let row = sqlx::query_as::<_, InstalledCatalogRow>(
        "SELECT version, providers, source_url, synced_at FROM provider_catalog WHERE id = true",
    )
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    match parse_catalog_parts(&Value::String(row.version.clone()), &row.providers) {
        Ok(document) => Ok(Some(InstalledCatalog {
            document,
            source_url: row.source_url,
            synced_at: row.synced_at,
        })),
        Err(error) => {
            tracing::warn!(error = %error, "stored provider catalog is invalid; ignoring it");
            Ok(None)
        }
    }
}

#[derive(Debug)]
pub enum SyncCatalogError {
    NotConfigured,
    Fetch(String),
    Database(sqlx::Error),
}

impl std::fmt::Display for SyncCatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => f.write_str("provider catalog URL is not configured"),
            Self::Fetch(message) => f.write_str(message),
            Self::Database(error) => write!(f, "database error: {error}"),
        }
    }
}

async fn record_tombstone_skip(
    tx: &mut Transaction<'_, Postgres>,
    provider_id: &str,
) -> Result<bool, sqlx::Error> {
    let tombstone: Option<String> = sqlx::query_scalar(
        "SELECT provider_id FROM provider_catalog_tombstones WHERE provider_id = $1",
    )
    .bind(provider_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(tombstone.is_some())
}

fn catalog_provider_rights_source(provider: &CatalogProvider) -> String {
    match provider.allowed_origins.first() {
        Some(origin) => format!("Operator-designated third-party embed API ({origin})"),
        None => "Operator-designated provider catalog entry".to_string(),
    }
}

/// Whether the backend checks for and installs catalog updates on its own.
/// Defaults to enabled until an admin turns the setting off.
pub async fn load_auto_sync_enabled(pool: &PgPool) -> Result<bool, sqlx::Error> {
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(AUTO_SYNC_SETTING_KEY)
        .fetch_optional(pool)
        .await?;
    Ok(match value {
        Some(Value::Bool(enabled)) => enabled,
        _ => true,
    })
}

pub async fn save_auto_sync_enabled(
    conn: &mut PgConnection,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO app_settings (key, value, updated_at)
        VALUES ($1, $2, now())
        ON CONFLICT (key) DO UPDATE
        SET value = EXCLUDED.value,
            updated_at = now()
        "#,
    )
    .bind(AUTO_SYNC_SETTING_KEY)
    .bind(Value::Bool(enabled))
    .execute(conn)
    .await?;
    Ok(())
}

/// Fetch the remote catalog and merge it into the installed catalog.
pub async fn sync_catalog(
    pool: &PgPool,
    data_url: Option<&str>,
) -> Result<(CatalogDocument, ProviderCatalogStatus), SyncCatalogError> {
    let data_url = data_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(SyncCatalogError::NotConfigured)?;
    let document = fetch_remote_catalog(data_url, true)
        .await
        .map_err(SyncCatalogError::Fetch)?;
    let status = apply_catalog(pool, data_url, &document)
        .await
        .map_err(SyncCatalogError::Database)?;
    Ok((document, status))
}

/// Install an already fetched catalog document.
///
/// Merge rules:
/// - Existing `providers` rows are never modified, so admin edits to name,
///   enabled state, priority, base URL and rights fields survive every sync.
/// - Missing catalog providers are inserted enabled with the catalog title,
///   priority and a derived rights source; older catalog rows that are still
///   disabled without a rights source are enabled automatically too.
/// - Providers explicitly deleted from the dashboard are skipped using their
///   tombstone instead of being silently re-created.
/// - Admin ID type overrides are cleared so the synced catalog's ID type
///   configuration takes effect again.
pub async fn apply_catalog(
    pool: &PgPool,
    data_url: &str,
    document: &CatalogDocument,
) -> Result<ProviderCatalogStatus, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Serialize concurrent syncs (manual click and auto sync worker).
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('provider_catalog_sync'))")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        r#"
        INSERT INTO provider_catalog (id, version, providers, source_url, synced_at)
        VALUES (true, $1, $2, $3, now())
        ON CONFLICT (id) DO UPDATE
        SET version = EXCLUDED.version,
            providers = EXCLUDED.providers,
            source_url = EXCLUDED.source_url,
            synced_at = now()
        "#,
    )
    .bind(&document.version)
    .bind(&document.raw_providers)
    .bind(data_url)
    .execute(&mut *tx)
    .await?;

    for (provider_id, provider) in &document.providers {
        if record_tombstone_skip(&mut tx, provider_id).await? {
            continue;
        }
        let rights_source = catalog_provider_rights_source(provider);
        sqlx::query(
            r#"
            INSERT INTO providers (id, name, enabled, priority, rights_source)
            VALUES ($1, $2, true, $3, $4)
            ON CONFLICT (id) DO UPDATE
            SET enabled = true,
                rights_source = EXCLUDED.rights_source
            WHERE providers.enabled = false
              AND providers.rights_source IS NULL
              AND providers.admin_disabled = false
            "#,
        )
        .bind(provider_id)
        .bind(&provider.title)
        .bind(provider.priority)
        .bind(&rights_source)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM provider_id_type_overrides")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(catalog_status(pool, Some(data_url), false).await)
}

/// Fetch the remote catalog and install it when its version differs from the
/// installed catalog. Returns the installed version when a sync happened.
pub async fn auto_sync_once(
    pool: &PgPool,
    data_url: Option<&str>,
) -> Result<Option<String>, SyncCatalogError> {
    let Some(data_url) = data_url.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if !load_auto_sync_enabled(pool)
        .await
        .map_err(SyncCatalogError::Database)?
    {
        return Ok(None);
    }
    let installed = load_installed_catalog(pool)
        .await
        .map_err(SyncCatalogError::Database)?;
    let previous_version = installed
        .as_ref()
        .map(|catalog| catalog.document.version.clone());
    let document = fetch_remote_catalog(data_url, true)
        .await
        .map_err(SyncCatalogError::Fetch)?;
    if previous_version.as_deref() == Some(document.version.as_str()) {
        return Ok(None);
    }
    let status = apply_catalog(pool, data_url, &document)
        .await
        .map_err(SyncCatalogError::Database)?;
    if let Err(error) = record_auto_sync_audit(
        pool,
        &document,
        previous_version.as_deref(),
        status.installed_version.as_deref(),
    )
    .await
    {
        tracing::warn!(error = %error, "could not record provider catalog auto sync audit");
    }
    Ok(status.installed_version.or(Some(document.version)))
}

async fn record_auto_sync_audit(
    pool: &PgPool,
    document: &CatalogDocument,
    previous_version: Option<&str>,
    installed_version: Option<&str>,
) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    audit::insert(
        &mut conn,
        AuditEntry {
            actor_type: "system",
            actor_user_id: None,
            actor_label: "server",
            action: "system.provider_catalog.auto_sync",
            target_type: Some("provider_catalog"),
            target_user_id: None,
            target_label: Some("providers.json"),
            target_id: installed_version,
            metadata: json!({
                "previous_version": previous_version,
                "remote_version": document.version,
                "installed_version": installed_version,
                "provider_count": document.providers.len(),
            }),
            ip: None,
        },
    )
    .await
}

/// Spawn the periodic provider catalog auto sync worker with the default
/// interval. The caller owns the handle and must abort it during shutdown.
pub fn spawn_auto_sync_worker(pool: PgPool, data_url: Option<String>) -> JoinHandle<()> {
    spawn_auto_sync_worker_with_interval(pool, data_url, AUTO_SYNC_INTERVAL)
}

/// Same worker with a caller-supplied interval (used by tests). The first tick
/// runs after one interval, then repeats; failures are logged and retried on
/// the next tick.
pub fn spawn_auto_sync_worker_with_interval(
    pool: PgPool,
    data_url: Option<String>,
    interval: Duration,
) -> JoinHandle<()> {
    let interval = interval.max(Duration::from_millis(1));
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match auto_sync_once(&pool, data_url.as_deref()).await {
                Ok(Some(version)) => {
                    tracing::info!(version = %version, "auto-synced provider catalog");
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(error = %error, "provider catalog auto sync failed");
                }
            }
        }
    })
}

pub async fn catalog_status(
    pool: &PgPool,
    data_url: Option<&str>,
    refresh: bool,
) -> ProviderCatalogStatus {
    let installed = match load_installed_catalog(pool).await {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(error = %error, "could not load installed provider catalog");
            None
        }
    };
    let source_url = data_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            installed
                .as_ref()
                .and_then(|value| value.source_url.clone())
        });
    let installed_version = installed
        .as_ref()
        .map(|value| value.document.version.clone());
    let installed_at = installed
        .as_ref()
        .map(|value| format_timestamp(value.synced_at));
    let auto_sync = match load_auto_sync_enabled(pool).await {
        Ok(enabled) => enabled,
        Err(error) => {
            tracing::warn!(error = %error, "could not load provider catalog auto sync setting");
            true
        }
    };
    let auto_sync_interval_seconds = AUTO_SYNC_INTERVAL.as_secs();
    match source_url.as_deref() {
        Some(url) => match fetch_remote_catalog(url, refresh).await {
            Ok(document) => {
                let update_available =
                    installed_version.as_deref() != Some(document.version.as_str());
                ProviderCatalogStatus {
                    installed_version,
                    installed_at,
                    remote_version: Some(document.version),
                    update_available,
                    source_url,
                    error: None,
                    auto_sync,
                    auto_sync_interval_seconds,
                }
            }
            Err(error) => ProviderCatalogStatus {
                installed_version,
                installed_at,
                remote_version: None,
                update_available: false,
                source_url,
                error: Some(error),
                auto_sync,
                auto_sync_interval_seconds,
            },
        },
        None => ProviderCatalogStatus {
            installed_version,
            installed_at,
            remote_version: None,
            update_available: false,
            source_url: None,
            error: None,
            auto_sync,
            auto_sync_interval_seconds,
        },
    }
}

pub fn catalog_entry_to_value(provider: &CatalogProvider) -> Value {
    let mut object = Map::new();
    object.insert("title".to_string(), Value::String(provider.title.clone()));
    object.insert(
        "supported_types".to_string(),
        Value::Array(
            provider
                .supported_types
                .iter()
                .map(|value| Value::String(value.clone()))
                .collect(),
        ),
    );
    object.insert(
        "id_type".to_string(),
        Value::Object(
            provider
                .id_types
                .iter()
                .map(|(key, values)| {
                    (
                        key.clone(),
                        if values.len() == 1 {
                            Value::String(values[0].clone())
                        } else {
                            Value::Array(
                                values
                                    .iter()
                                    .map(|value| Value::String(value.clone()))
                                    .collect(),
                            )
                        },
                    )
                })
                .collect(),
        ),
    );
    object.insert(
        "url_schema".to_string(),
        Value::Object(
            provider
                .url_schemas
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        ),
    );
    object.insert(
        "allowed_origins".to_string(),
        Value::Array(
            provider
                .allowed_origins
                .iter()
                .map(|value| Value::String(value.clone()))
                .collect(),
        ),
    );
    object.insert(
        "priority".to_string(),
        Value::Number(serde_json::Number::from(provider.priority)),
    );
    Value::Object(object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_versioned_catalog_and_derives_origins_and_placeholder_rules() {
        let document = parse_catalog_document(&json!({
            "version": 3,
            "providers": {
                "anisrc": {
                    "title": "AniSrc",
                    "id_type": { "anime": "mal" },
                    "url_schema": {
                        "anime": "https://anisrc.ru/embed/anime/{id}/{episode}-{audio}?startAt={start_at}"
                    },
                    "capabilities": { "progress": true, "seek": false, "resume": false, "subtitles": true },
                    "external_audio_switch": true,
                    "priority": 11
                },
                "superembed": {
                    "id_type": { "movie": ["tmdb", "imdb"] },
                    "url_schema": { "movie": "https://multiembed.mov/?video_id={id}&tmdb={tmdb}" },
                    "priority": 16
                }
            }
        }))
        .expect("valid catalog");
        assert_eq!(document.version, "3");
        let anisrc = document.providers.get("anisrc").unwrap();
        assert_eq!(anisrc.allowed_origins, vec!["https://anisrc.ru"]);
        assert_eq!(
            anisrc.id_types.get("anime").unwrap(),
            &vec!["mal".to_string()]
        );
        assert_eq!(anisrc.external_audio_switch, Some(true));
        let superembed = document.providers.get("superembed").unwrap();
        assert_eq!(
            superembed.id_types.get("movie").unwrap(),
            &vec!["tmdb".to_string(), "imdb".to_string()]
        );
    }

    #[test]
    fn rejects_missing_version_unknown_placeholders_and_insecure_origins() {
        assert!(parse_catalog_document(&json!({ "providers": {} })).is_err());
        assert!(parse_catalog_document(&json!({ "version": 1 })).is_err());
        assert!(parse_catalog_document(&json!({
            "version": 1,
            "providers": { "x": { "supported_types": ["movie"], "url_schema": { "movie": "http://x.test/{id}" } } }
        }))
        .is_err());
        assert!(parse_catalog_document(&json!({
            "version": 1,
            "providers": { "x": { "supported_types": ["movie"], "url_schema": { "movie": "https://x.test/{bogus}" } } }
        }))
        .is_err());
    }
}
