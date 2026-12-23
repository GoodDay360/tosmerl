use std::collections::{HashMap, HashSet};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    error::ApiError,
    provider_catalog::{load_installed_catalog, CatalogDocument, CatalogProvider},
    services::{self, parse_title_ref},
    time::format_timestamp,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub progress: bool,
    pub seek: bool,
    pub resume: bool,
    pub subtitles: bool,
}

impl ProviderCapabilities {
    const fn none() -> Self {
        Self {
            progress: false,
            seek: false,
            resume: false,
            subtitles: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionMode {
    Mapping,
    ExternalId,
}

#[derive(Debug, Clone, Copy)]
pub struct ProviderMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub supported_types: &'static [&'static str],
    pub capabilities: ProviderCapabilities,
    pub resolution_mode: ResolutionMode,
    pub allowed_origins: &'static [&'static str],
    pub default_base_url: Option<&'static str>,
    pub supports_admin_mappings: bool,
    pub default_priority: i32,
    pub external_audio_switch: bool,
}

pub const PROVIDERS: &[ProviderMeta] = &[
    ProviderMeta {
        id: "framextv",
        name: "frameXTV",
        supported_types: &["movie", "tv", "anime"],
        capabilities: ProviderCapabilities {
            progress: true,
            seek: true,
            resume: true,
            subtitles: true,
        },
        resolution_mode: ResolutionMode::ExternalId,
        allowed_origins: &["https://framextv.app"],
        default_base_url: Some("https://framextv.app"),
        supports_admin_mappings: false,
        default_priority: 10,
        external_audio_switch: false,
    },
    ProviderMeta {
        id: "anisrc",
        name: "AniSrc",
        supported_types: &["anime"],
        capabilities: ProviderCapabilities {
            progress: true,
            seek: false,
            resume: false,
            subtitles: true,
        },
        resolution_mode: ResolutionMode::ExternalId,
        allowed_origins: &["https://anisrc.ru"],
        default_base_url: Some("https://anisrc.ru"),
        supports_admin_mappings: false,
        default_priority: 11,
        external_audio_switch: true,
    },
    ProviderMeta {
        id: "vidsrc",
        name: "VidSrc",
        supported_types: &["movie", "tv"],
        capabilities: ProviderCapabilities::none(),
        resolution_mode: ResolutionMode::ExternalId,
        allowed_origins: &["https://vidsrc.to"],
        default_base_url: Some("https://vidsrc.to"),
        supports_admin_mappings: false,
        default_priority: 15,
        external_audio_switch: false,
    },
    ProviderMeta {
        id: "superembed",
        name: "SuperEmbed",
        supported_types: &["movie", "tv"],
        capabilities: ProviderCapabilities::none(),
        resolution_mode: ResolutionMode::ExternalId,
        allowed_origins: &["https://multiembed.mov", "https://streamingnow.mov"],
        default_base_url: Some("https://multiembed.mov"),
        supports_admin_mappings: false,
        default_priority: 16,
        external_audio_switch: false,
    },
    ProviderMeta {
        id: "youtube",
        name: "YouTube",
        supported_types: &["movie", "tv", "anime"],
        capabilities: ProviderCapabilities {
            progress: true,
            seek: true,
            resume: true,
            subtitles: false,
        },
        resolution_mode: ResolutionMode::Mapping,
        allowed_origins: &[
            "https://www.youtube-nocookie.com",
            "https://www.youtube.com",
        ],
        default_base_url: Some("https://www.youtube-nocookie.com"),
        supports_admin_mappings: true,
        default_priority: 20,
        external_audio_switch: false,
    },
    ProviderMeta {
        id: "vimeo",
        name: "Vimeo",
        supported_types: &["movie", "tv", "anime"],
        capabilities: ProviderCapabilities {
            progress: true,
            seek: true,
            resume: true,
            subtitles: false,
        },
        resolution_mode: ResolutionMode::Mapping,
        allowed_origins: &["https://player.vimeo.com"],
        default_base_url: Some("https://player.vimeo.com"),
        supports_admin_mappings: true,
        default_priority: 30,
        external_audio_switch: false,
    },
    ProviderMeta {
        id: "internet_archive",
        name: "Internet Archive",
        supported_types: &["movie", "tv", "anime"],
        capabilities: ProviderCapabilities::none(),
        resolution_mode: ResolutionMode::Mapping,
        allowed_origins: &["https://archive.org"],
        default_base_url: Some("https://archive.org"),
        supports_admin_mappings: true,
        default_priority: 40,
        external_audio_switch: false,
    },
    ProviderMeta {
        id: "personal_library",
        name: "Personal Library",
        supported_types: &["movie", "tv", "anime"],
        capabilities: ProviderCapabilities {
            progress: true,
            seek: true,
            resume: true,
            subtitles: false,
        },
        resolution_mode: ResolutionMode::Mapping,
        allowed_origins: &[],
        default_base_url: None,
        supports_admin_mappings: true,
        default_priority: 50,
        external_audio_switch: false,
    },
];

pub fn all_providers() -> &'static [ProviderMeta] {
    PROVIDERS
}

pub fn find_provider(id: &str) -> Option<&'static ProviderMeta> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

pub fn allowed_origins_for_provider(id: &str) -> &'static [&'static str] {
    find_provider(id)
        .map(|provider| provider.allowed_origins)
        .unwrap_or(&[])
}

pub fn effective_allowed_origins(meta: &ProviderMeta, base_url: Option<&str>) -> Vec<String> {
    let mut origins: Vec<String> = meta
        .allowed_origins
        .iter()
        .map(|origin| (*origin).to_string())
        .collect();
    if let Some(base) = base_url {
        if !origins.iter().any(|origin| origin == base) {
            origins.push(base.to_string());
        }
    }
    origins
}

/// Effective provider metadata after overlaying the installed runtime catalog
/// on the compiled built-in definitions.
#[derive(Debug, Clone)]
pub struct EffectiveProvider {
    pub id: String,
    pub title: String,
    pub supported_types: Vec<String>,
    pub capabilities: ProviderCapabilities,
    pub resolution_mode: ResolutionMode,
    pub allowed_origins: Vec<String>,
    pub default_base_url: Option<String>,
    pub supports_admin_mappings: bool,
    pub default_priority: i32,
    pub id_types: HashMap<String, Vec<String>>,
    pub default_id_types: HashMap<String, String>,
    pub id_type_overrides: HashMap<String, String>,
    pub url_schemas: HashMap<String, String>,
    pub external_audio_switch: bool,
    pub adapter: Option<String>,
    pub postmessage: Option<Value>,
}

impl EffectiveProvider {
    pub fn supports_type(&self, media_type: &str) -> bool {
        self.supported_types
            .iter()
            .any(|supported| supported == media_type)
    }
}

fn effective_from_static(meta: &ProviderMeta) -> EffectiveProvider {
    let mut id_types: HashMap<String, Vec<String>> = HashMap::new();
    match meta.id {
        "framextv" => {
            id_types.insert("movie".to_string(), vec!["tmdb".to_string()]);
            id_types.insert("tv".to_string(), vec!["tmdb".to_string()]);
            id_types.insert("anime".to_string(), vec!["anilist".to_string()]);
        }
        "anisrc" => {
            id_types.insert("anime".to_string(), vec!["mal".to_string()]);
        }
        "vidsrc" | "superembed" => {
            id_types.insert(
                "movie".to_string(),
                vec!["tmdb".to_string(), "imdb".to_string()],
            );
            id_types.insert(
                "tv".to_string(),
                vec!["tmdb".to_string(), "imdb".to_string()],
            );
        }
        _ => {}
    }
    EffectiveProvider {
        id: meta.id.to_string(),
        title: meta.name.to_string(),
        supported_types: meta
            .supported_types
            .iter()
            .map(|value| (*value).to_string())
            .collect(),
        capabilities: meta.capabilities,
        resolution_mode: meta.resolution_mode,
        allowed_origins: meta
            .allowed_origins
            .iter()
            .map(|value| (*value).to_string())
            .collect(),
        default_base_url: meta.default_base_url.map(ToString::to_string),
        supports_admin_mappings: meta.supports_admin_mappings,
        default_priority: meta.default_priority,
        id_types,
        default_id_types: HashMap::new(),
        id_type_overrides: HashMap::new(),
        url_schemas: HashMap::new(),
        external_audio_switch: meta.external_audio_switch,
        adapter: None,
        postmessage: None,
    }
}

fn first_id_types(id_types: &HashMap<String, Vec<String>>) -> HashMap<String, String> {
    id_types
        .iter()
        .filter_map(|(media_type, values)| {
            values
                .first()
                .map(|value| (media_type.clone(), value.clone()))
        })
        .collect()
}

fn apply_catalog_entry(
    base: Option<&EffectiveProvider>,
    meta: Option<&ProviderMeta>,
    entry: &CatalogProvider,
) -> EffectiveProvider {
    let default_base_url = entry
        .url_schemas
        .values()
        .find_map(|template| template_origin_of(template))
        .or_else(|| entry.allowed_origins.first().cloned())
        .or_else(|| base.and_then(|value| value.default_base_url.clone()));
    let supported_types = if entry.supported_types.is_empty() {
        base.map(|value| value.supported_types.clone())
            .unwrap_or_default()
    } else {
        entry.supported_types.clone()
    };
    let allowed_origins = if entry.allowed_origins.is_empty() {
        base.map(|value| value.allowed_origins.clone())
            .unwrap_or_default()
    } else {
        entry.allowed_origins.clone()
    };
    let resolution_mode = if !entry.url_schemas.is_empty() {
        ResolutionMode::ExternalId
    } else {
        base.map(|value| value.resolution_mode)
            .unwrap_or(ResolutionMode::Mapping)
    };
    let supports_admin_mappings = entry.supports_admin_mappings.unwrap_or_else(|| {
        base.map(|value| value.supports_admin_mappings)
            .unwrap_or(false)
    });
    EffectiveProvider {
        id: entry.id.clone(),
        title: entry.title.clone(),
        supported_types,
        capabilities: entry.capabilities,
        resolution_mode,
        allowed_origins,
        default_base_url,
        supports_admin_mappings,
        default_priority: meta
            .map(|value| value.default_priority)
            .unwrap_or(entry.priority),
        id_types: entry.id_types.clone(),
        default_id_types: HashMap::new(),
        id_type_overrides: HashMap::new(),
        url_schemas: entry.url_schemas.clone(),
        external_audio_switch: entry.external_audio_switch.unwrap_or_else(|| {
            base.map(|value| value.external_audio_switch)
                .unwrap_or(false)
        }),
        adapter: entry.adapter.clone(),
        postmessage: entry.postmessage.clone(),
    }
}

fn template_origin_of(template: &str) -> Option<String> {
    let rest = template.trim().strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains('@') || host.contains('{') || host.contains('}') {
        return None;
    }
    let url = url::Url::parse(&format!("https://{host}")).ok()?;
    Some(url.origin().ascii_serialization())
}

pub fn effective_providers(catalog: Option<&CatalogDocument>) -> Vec<EffectiveProvider> {
    let mut out: Vec<EffectiveProvider> = Vec::new();
    for meta in PROVIDERS {
        let base = effective_from_static(meta);
        let entry = catalog.and_then(|document| document.providers.get(meta.id));
        let effective = match entry {
            Some(entry) => apply_catalog_entry(Some(&base), Some(meta), entry),
            None => base,
        };
        out.push(effective);
    }
    if let Some(document) = catalog {
        for (id, entry) in &document.providers {
            if out.iter().any(|provider| provider.id == *id) {
                continue;
            }
            out.push(apply_catalog_entry(None, None, entry));
        }
    }
    for provider in &mut out {
        provider.default_id_types = first_id_types(&provider.id_types);
    }
    out
}

async fn apply_id_type_overrides(
    pool: &PgPool,
    definitions: &mut [EffectiveProvider],
) -> Result<(), sqlx::Error> {
    let rows: Vec<(String, Value)> =
        sqlx::query_as("SELECT provider_id, overrides FROM provider_id_type_overrides")
            .fetch_all(pool)
            .await?;
    for (provider_id, value) in rows {
        let Some(provider) = definitions
            .iter_mut()
            .find(|provider| provider.id == provider_id)
        else {
            continue;
        };
        let Some(overrides) = value.as_object() else {
            continue;
        };
        let mut applied = HashMap::new();
        for (media_type, id_type_value) in overrides {
            let Some(id_type) = id_type_value
                .as_str()
                .filter(|value| is_supported_id_type(value))
            else {
                continue;
            };
            if !provider.supports_type(media_type) {
                continue;
            }
            provider
                .id_types
                .insert(media_type.clone(), vec![id_type.to_string()]);
            applied.insert(media_type.clone(), id_type.to_string());
        }
        provider.id_type_overrides = applied;
    }
    Ok(())
}

pub async fn load_effective_providers(
    pool: &PgPool,
) -> Result<Vec<EffectiveProvider>, sqlx::Error> {
    let installed = load_installed_catalog(pool).await?;
    let mut definitions = effective_providers(installed.as_ref().map(|value| &value.document));
    apply_id_type_overrides(pool, &mut definitions).await?;
    Ok(definitions)
}

pub fn effective_allowed_origins_for(
    provider: &EffectiveProvider,
    base_url: Option<&str>,
) -> Vec<String> {
    let mut origins = provider.allowed_origins.clone();
    if let Some(base) = base_url {
        if !origins.iter().any(|origin| origin == base) {
            origins.push(base.to_string());
        }
    }
    origins
}

/// Normalize an admin-entered provider hostname/base URL to an https origin.
pub fn normalize_provider_base_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 255 {
        return Err("base_url must be 1..255 characters");
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let url = url::Url::parse(&candidate).map_err(|_| "base_url must be a valid hostname")?;
    if url.scheme() != "https" {
        return Err("base_url must use https");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("base_url must not include credentials");
    }
    if url.host_str().is_none() {
        return Err("base_url must include a hostname");
    }
    if url.path() != "/" && !url.path().is_empty() {
        return Err("base_url must be an origin without a path");
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("base_url must not include a query or fragment");
    }
    Ok(url.origin().ascii_serialization())
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub priority: i32,
    pub supported_types: Vec<String>,
    pub source_type: String,
    pub capabilities: ProviderCapabilities,
    pub allowed_origins: Vec<String>,
    pub external_audio_switch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub postmessage: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminProvider {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub supported_types: Vec<String>,
    pub source_type: String,
    pub capabilities: ProviderCapabilities,
    pub allowed_origins: Vec<String>,
    pub base_url: Option<String>,
    pub rights_source: Option<String>,
    pub rights_url: Option<String>,
    pub supports_admin_mappings: bool,
    pub external_audio_switch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    pub id_types: HashMap<String, String>,
    pub default_id_types: HashMap<String, String>,
    pub id_type_overrides: HashMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub postmessage: Option<Value>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ProviderDefaults {
    pub movie: String,
    pub tv: String,
    pub anime: String,
}

pub async fn load_provider_defaults(pool: &PgPool) -> Result<ProviderDefaults, sqlx::Error> {
    sqlx::query_as::<_, ProviderDefaults>(
        r#"
        SELECT
            COALESCE(MAX(provider_id) FILTER (WHERE media_type = 'movie'), 'framextv') AS movie,
            COALESCE(MAX(provider_id) FILTER (WHERE media_type = 'tv'), 'framextv') AS tv,
            COALESCE(MAX(provider_id) FILTER (WHERE media_type = 'anime'), 'framextv') AS anime
        FROM provider_type_defaults
        "#,
    )
    .fetch_one(pool)
    .await
}

impl AdminProvider {
    pub fn to_provider_info(&self) -> ProviderInfo {
        ProviderInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            priority: self.priority,
            supported_types: self.supported_types.clone(),
            source_type: self.source_type.clone(),
            capabilities: self.capabilities,
            allowed_origins: self.allowed_origins.clone(),
            external_audio_switch: self.external_audio_switch,
            adapter: self.adapter.clone(),
            postmessage: self.postmessage.clone(),
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub base_url: Option<String>,
    pub rights_source: Option<String>,
    pub rights_url: Option<String>,
}

async fn load_provider_rows(pool: &PgPool) -> Result<Vec<ProviderRow>, sqlx::Error> {
    sqlx::query_as::<_, ProviderRow>(
        r#"
        SELECT id, name, enabled, priority, base_url, rights_source, rights_url
        FROM providers
        ORDER BY priority ASC, id ASC
        "#,
    )
    .fetch_all(pool)
    .await
}

fn admin_provider_from_row(row: ProviderRow, meta: &EffectiveProvider) -> AdminProvider {
    AdminProvider {
        id: meta.id.clone(),
        name: row.name.clone(),
        enabled: row.enabled,
        priority: row.priority,
        supported_types: meta.supported_types.clone(),
        source_type: "direct".to_string(),
        capabilities: meta.capabilities,
        allowed_origins: effective_allowed_origins_for(meta, row.base_url.as_deref()),
        base_url: row.base_url,
        rights_source: row.rights_source,
        rights_url: row.rights_url,
        supports_admin_mappings: meta.supports_admin_mappings,
        external_audio_switch: meta.external_audio_switch,
        adapter: meta.adapter.clone(),
        id_types: first_id_types(&meta.id_types),
        default_id_types: meta.default_id_types.clone(),
        id_type_overrides: meta.id_type_overrides.clone(),
        postmessage: meta.postmessage.clone(),
    }
}

/// Enabled providers, merged with their database priority/state, ordered by
/// priority then id.
pub async fn list_enabled_providers(pool: &PgPool) -> Result<Vec<ProviderInfo>, sqlx::Error> {
    let rows = load_provider_rows(pool).await?;
    let definitions = load_effective_providers(pool).await?;
    let mut out = Vec::new();
    for row in rows {
        if !row.enabled {
            continue;
        }
        let Some(meta) = definitions.iter().find(|meta| meta.id == row.id) else {
            tracing::warn!(provider_id = %row.id, "ignoring unknown provider row");
            continue;
        };
        out.push(admin_provider_from_row(row, meta).to_provider_info());
    }
    Ok(out)
}

pub async fn list_admin_providers(pool: &PgPool) -> Result<Vec<AdminProvider>, sqlx::Error> {
    let rows = load_provider_rows(pool).await?;
    let definitions = load_effective_providers(pool).await?;
    let mut out = Vec::new();
    for row in rows {
        let Some(meta) = definitions.iter().find(|meta| meta.id == row.id) else {
            tracing::warn!(provider_id = %row.id, "ignoring unknown provider row");
            continue;
        };
        out.push(admin_provider_from_row(row, meta));
    }
    Ok(out)
}

pub async fn get_admin_provider(
    pool: &PgPool,
    provider_id: &str,
) -> Result<Option<AdminProvider>, sqlx::Error> {
    let row = sqlx::query_as::<_, ProviderRow>(
        r#"
        SELECT id, name, enabled, priority, base_url, rights_source, rights_url
        FROM providers
        WHERE id = $1
        "#,
    )
    .bind(provider_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let definitions = load_effective_providers(pool).await?;
    let Some(meta) = definitions.iter().find(|meta| meta.id == row.id) else {
        return Ok(None);
    };
    Ok(Some(admin_provider_from_row(row, meta)))
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct MappingRow {
    pub id: Uuid,
    pub provider_id: String,
    pub simkl_id: i64,
    pub media_type: String,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub video_id: String,
    pub url: Option<String>,
    pub rights_source: String,
    pub rights_url: Option<String>,
    pub label: Option<String>,
    pub is_trailer: bool,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MappingView {
    pub id: String,
    pub provider_id: String,
    pub title_ref: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub video_id: String,
    pub url: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub rights_source: String,
    pub rights_url: Option<String>,
    pub label: Option<String>,
    pub is_trailer: bool,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl MappingRow {
    pub fn to_view(&self) -> MappingView {
        MappingView {
            id: self.id.to_string(),
            provider_id: self.provider_id.clone(),
            title_ref: services::format_title_ref(self.simkl_id),
            media_type: self.media_type.clone(),
            video_id: self.video_id.clone(),
            url: self.url.clone(),
            season: self.season_number,
            episode: self.episode_number,
            rights_source: self.rights_source.clone(),
            rights_url: self.rights_url.clone(),
            label: self.label.clone(),
            is_trailer: self.is_trailer,
            active: self.enabled,
            created_at: format_timestamp(self.created_at),
            updated_at: format_timestamp(self.updated_at),
        }
    }
}

pub const MAPPING_SELECT_COLUMNS: &str = r#"
    m.id, m.provider_id, t.simkl_id, t.type AS media_type,
    m.season_number, m.episode_number, m.video_id, m.url,
    m.rights_source, m.rights_url, m.label, m.is_trailer, m.enabled,
    m.created_at, m.updated_at
"#;

#[derive(Debug, Clone, Serialize)]
pub struct ResolveSource {
    pub provider_id: String,
    pub priority: i32,
    pub url: String,
    pub source_type: String,
    pub capabilities: ProviderCapabilities,
    pub allowed_origins: Vec<String>,
    pub is_trailer: bool,
    pub video_id: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WatchLink {
    pub name: String,
    pub url: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolveResponse {
    pub title_ref: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub availability: String,
    pub selected_provider_id: Option<String>,
    pub sources: Vec<ResolveSource>,
    pub where_to_watch: Vec<WatchLink>,
}

#[derive(Debug, Clone)]
pub struct ResolveTarget {
    pub title_ref: String,
    pub media_type: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub audio: Option<String>,
    pub start_at: Option<i32>,
    pub provider_id: Option<String>,
}

#[derive(FromRow)]
struct ResolveTitleRow {
    id: Uuid,
    media_type: String,
    simkl_id: i64,
    tmdb_id: Option<String>,
    imdb_id: Option<String>,
    mal_id: Option<String>,
    anilist_id: Option<String>,
    tvdb_id: Option<String>,
    anidb_id: Option<String>,
    watch_links: Value,
}

#[derive(FromRow)]
struct ResolveMappingRow {
    provider_id: String,
    season_number: Option<i32>,
    episode_number: Option<i32>,
    video_id: String,
    url: Option<String>,
    label: Option<String>,
    is_trailer: bool,
}

fn provider_not_found() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "PROVIDER_NOT_FOUND",
        "Provider not found",
    )
}

fn provider_disabled() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "PROVIDER_DISABLED",
        "Provider is disabled",
    )
}

fn title_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "TITLE_NOT_FOUND", "Title not found")
}

fn title_type_conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "TITLE_TYPE_CONFLICT",
        "Title type does not match the stored record",
    )
}

fn invalid_query(field: &str, message: &str) -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "INVALID_QUERY",
        "One or more query parameters are invalid",
    )
    .with_details(json!({"field": field, "reason": message}))
}

fn validation(field: &str, reason: &str) -> ApiError {
    ApiError::validation("Request validation failed")
        .with_details(json!({"field": field, "reason": reason}))
}

fn parse_optional_i32(raw: Option<&str>, field: &str) -> Result<Option<i32>, ApiError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => value
            .parse::<i32>()
            .map(Some)
            .map_err(|_| invalid_query(field, &format!("{field} must be an integer"))),
    }
}

pub fn parse_resolve_target(
    title_ref: &str,
    media_type: &str,
    season_raw: Option<&str>,
    episode_raw: Option<&str>,
    audio_raw: Option<&str>,
    start_at_raw: Option<&str>,
    provider_id: Option<&str>,
) -> Result<ResolveTarget, ApiError> {
    let simkl_id = parse_title_ref(title_ref).map_err(ApiError::from)?;
    let media_type = if media_type.trim().is_empty() {
        // The title row can supply the type only after parsing; callers pass
        // type explicitly. Defaulting to the ref prefix is not possible.
        return Err(invalid_query("type", "type is required"));
    } else {
        media_type.trim().to_ascii_lowercase()
    };
    if !matches!(media_type.as_str(), "movie" | "tv" | "anime") {
        return Err(invalid_query("type", "type must be movie, tv, or anime"));
    }
    let season = parse_optional_i32(season_raw, "season")?;
    let episode = parse_optional_i32(episode_raw, "episode")?;
    if media_type == "movie" {
        if season.is_some() || episode.is_some() {
            return Err(validation(
                "season",
                "season and episode must be omitted for a movie",
            ));
        }
    } else {
        match (season, episode) {
            (None, None) => {}
            (Some(season), Some(episode)) => {
                if !(0..=9999).contains(&season) {
                    return Err(validation("season", "season must be 0..9999"));
                }
                if !(1..=99_999).contains(&episode) {
                    return Err(validation("episode", "episode must be 1..99999"));
                }
            }
            _ => {
                return Err(validation(
                    "season",
                    "season and episode must be provided together",
                ))
            }
        }
    }
    let audio = match audio_raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        None => None,
        Some("sub") => Some("sub".to_string()),
        Some("dub") => Some("dub".to_string()),
        Some(_) => {
            return Err(invalid_query("audio", "audio must be sub or dub"));
        }
    };
    let start_at = match start_at_raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(raw) => Some(
            raw.parse::<i32>()
                .ok()
                .filter(|value| *value >= 0)
                .ok_or_else(|| {
                    invalid_query("start_at", "start_at must be a non-negative integer")
                })?,
        ),
    };
    let provider_id = provider_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    Ok(ResolveTarget {
        title_ref: services::format_title_ref(simkl_id),
        media_type,
        season,
        episode,
        audio,
        start_at,
        provider_id,
    })
}

fn provider_for_resolve<'a>(
    provider_id: &str,
    rows: &'a [ProviderRow],
    definitions: &'a [EffectiveProvider],
) -> Result<(&'a EffectiveProvider, &'a ProviderRow), ApiError> {
    let meta = definitions
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or_else(provider_not_found)?;
    let row = rows
        .iter()
        .find(|row| row.id == provider_id)
        .ok_or_else(provider_not_found)?;
    if !row.enabled {
        return Err(provider_disabled());
    }
    Ok((meta, row))
}

pub const SUPPORTED_ID_TYPES: &[&str] =
    &["mal", "imdb", "tmdb", "anilist", "tvdb", "anidb", "simkl"];

pub fn is_supported_id_type(value: &str) -> bool {
    SUPPORTED_ID_TYPES.contains(&value)
}

fn is_numeric_external_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 19
        && raw.bytes().all(|byte| byte.is_ascii_digit())
        && raw.chars().any(|ch| ch != '0')
}

fn source_capabilities(meta: &EffectiveProvider) -> ProviderCapabilities {
    meta.capabilities
}

fn is_imdb_external_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() > 2
        && trimmed.len() <= 19
        && trimmed.starts_with("tt")
        && trimmed[2..].bytes().all(|byte| byte.is_ascii_digit())
}

fn external_provider_id<'a>(tmdb_id: Option<&'a str>, imdb_id: Option<&'a str>) -> Option<&'a str> {
    if let Some(tmdb) = tmdb_id
        .map(str::trim)
        .filter(|id| is_numeric_external_id(id))
    {
        return Some(tmdb);
    }
    imdb_id.map(str::trim).filter(|id| is_imdb_external_id(id))
}

fn catalog_external_id(row: &ResolveTitleRow, id_type: &str) -> Option<String> {
    let raw = match id_type {
        "tmdb" => row
            .tmdb_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_numeric_external_id(id))
            .map(ToString::to_string),
        "imdb" => row
            .imdb_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_imdb_external_id(id))
            .map(ToString::to_string),
        "mal" => row
            .mal_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_numeric_external_id(id))
            .map(ToString::to_string),
        "anilist" => row
            .anilist_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_numeric_external_id(id))
            .map(ToString::to_string),
        "tvdb" => row
            .tvdb_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_numeric_external_id(id))
            .map(ToString::to_string),
        "anidb" => row
            .anidb_id
            .as_deref()
            .map(str::trim)
            .filter(|id| is_numeric_external_id(id))
            .map(ToString::to_string),
        "simkl" => {
            let value = row.simkl_id.to_string();
            is_numeric_external_id(&value).then_some(value)
        }
        _ => None,
    }?;
    Some(raw)
}

fn render_catalog_template(
    template: &str,
    target: &ResolveTarget,
    id: &str,
    id_type: &str,
) -> Option<String> {
    let mut out = String::with_capacity(template.len() + id.len());
    let bytes = template.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'{' {
            let end_rel = template[index + 1..].find('}')?;
            let name = &template[index + 1..index + 1 + end_rel];
            let replacement = match name {
                "id" => id.to_string(),
                "season" => {
                    let season = target.season?;
                    if !(0..=9999).contains(&season) {
                        return None;
                    }
                    season.to_string()
                }
                "episode" => {
                    let episode = target.episode?;
                    if !(1..=99_999).contains(&episode) {
                        return None;
                    }
                    episode.to_string()
                }
                "audio" => {
                    let audio = target.audio.as_deref().unwrap_or("sub");
                    if !matches!(audio, "sub" | "dub") {
                        return None;
                    }
                    audio.to_string()
                }
                "start_at" => target
                    .start_at
                    .filter(|value| *value > 0)
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                "tmdb" => {
                    if id_type == "tmdb" {
                        "1".to_string()
                    } else {
                        String::new()
                    }
                }
                _ => return None,
            };
            out.push_str(&replacement);
            index += end_rel + 2;
        } else {
            out.push(bytes[index] as char);
            index += 1;
        }
    }
    Some(out)
}

fn build_catalog_provider_url(
    meta: &EffectiveProvider,
    base_url: Option<&str>,
    target: &ResolveTarget,
    row: &ResolveTitleRow,
) -> Option<String> {
    let template = meta.url_schemas.get(&target.media_type)?;
    let id_types = meta.id_types.get(&target.media_type)?;
    let (id_type, id) = id_types
        .iter()
        .find_map(|id_type| catalog_external_id(row, id_type).map(|id| (id_type.as_str(), id)))?;
    let mut rendered_template = template.trim().to_string();
    if let Some(base) = base_url {
        let origin = template_origin_of(&rendered_template)?;
        if let Some(rest) = rendered_template.strip_prefix(&origin) {
            rendered_template = format!("{}{}", base.trim_end_matches('/'), rest);
        }
    }
    let filled = render_catalog_template(&rendered_template, target, &id, id_type)?;
    let mut url = url::Url::parse(&filled).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let filtered: Vec<(String, String)> = pairs
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .cloned()
        .collect();
    if filtered.len() != pairs.len() {
        if filtered.is_empty() {
            url.set_query(None);
        } else {
            url.set_query(None);
            let mut query = url.query_pairs_mut();
            for (key, value) in filtered {
                query.append_pair(&key, &value);
            }
        }
    }
    let origin = url.origin().ascii_serialization();
    let allowed = effective_allowed_origins_for(meta, base_url);
    if !allowed.iter().any(|candidate| *candidate == origin) {
        return None;
    }
    Some(url.to_string())
}

fn build_external_provider_url(
    meta: &EffectiveProvider,
    base_url: Option<&str>,
    target: &ResolveTarget,
    row: &ResolveTitleRow,
) -> Option<String> {
    if !meta.url_schemas.is_empty() {
        return build_catalog_provider_url(meta, base_url, target, row);
    }
    let tmdb_id = row.tmdb_id.as_deref();
    let imdb_id = row.imdb_id.as_deref();
    let mal_id = row.mal_id.as_deref();
    let anilist_id = row.anilist_id.as_deref();
    let base = base_url.or(meta.default_base_url.as_deref())?;
    match meta.id.as_str() {
        "framextv" => build_frame_tv_url(base, target, tmdb_id, anilist_id),
        "anisrc" => build_anisrc_url(base, target, mal_id),
        "vidsrc" => {
            let id = external_provider_id(tmdb_id, imdb_id)?;
            match target.media_type.as_str() {
                "movie" => Some(format!("{base}/embed/movie/{id}")),
                "tv" => {
                    let season = target.season?;
                    let episode = target.episode?;
                    if !(0..=9999).contains(&season) || !(1..=99_999).contains(&episode) {
                        return None;
                    }
                    Some(format!("{base}/embed/tv/{id}/{season}/{episode}"))
                }
                _ => None,
            }
        }
        "superembed" => {
            let tmdb = tmdb_id
                .map(str::trim)
                .filter(|id| is_numeric_external_id(id));
            let imdb = imdb_id.map(str::trim).filter(|id| is_imdb_external_id(id));
            match target.media_type.as_str() {
                "movie" => {
                    if let Some(tmdb) = tmdb {
                        Some(format!("{base}/?video_id={tmdb}&tmdb=1"))
                    } else {
                        imdb.map(|id| format!("{base}/?video_id={id}"))
                    }
                }
                "tv" => {
                    let season = target.season?;
                    let episode = target.episode?;
                    if !(0..=9999).contains(&season) || !(1..=99_999).contains(&episode) {
                        return None;
                    }
                    if let Some(tmdb) = tmdb {
                        Some(format!(
                            "{base}/?video_id={tmdb}&tmdb=1&s={season}&e={episode}"
                        ))
                    } else {
                        imdb.map(|id| format!("{base}/?video_id={id}&s={season}&e={episode}"))
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn build_anisrc_url(base: &str, target: &ResolveTarget, mal_id: Option<&str>) -> Option<String> {
    if target.media_type != "anime" {
        return None;
    }
    let mal = mal_id?.trim();
    if !is_numeric_external_id(mal) {
        return None;
    }
    let episode = target.episode?;
    if !(1..=99_999).contains(&episode) {
        return None;
    }
    let audio = target.audio.as_deref().unwrap_or("sub");
    if !matches!(audio, "sub" | "dub") {
        return None;
    }
    let mut url = format!("{base}/embed/anime/{mal}/{episode}-{audio}");
    if let Some(start_at) = target.start_at.filter(|value| *value > 0) {
        url.push_str(&format!("?startAt={start_at}"));
    }
    Some(url)
}

fn build_frame_tv_url(
    base: &str,
    target: &ResolveTarget,
    tmdb_id: Option<&str>,
    anilist_id: Option<&str>,
) -> Option<String> {
    // frameXTV's embed player reads id/type/season/episode from the query
    // string. Its anime route ignores the path id and falls back to id=21
    // (One Piece) when id is absent, so the anime URL must carry it.
    match target.media_type.as_str() {
        "movie" => {
            let tmdb = tmdb_id?.trim();
            if !is_numeric_external_id(tmdb) {
                return None;
            }
            Some(format!("{base}/embed/{tmdb}?type=movie&id={tmdb}"))
        }
        "tv" => {
            let tmdb = tmdb_id?.trim();
            if !is_numeric_external_id(tmdb) {
                return None;
            }
            let season = target.season?;
            let episode = target.episode?;
            if !(0..=9999).contains(&season) || !(1..=99_999).contains(&episode) {
                return None;
            }
            Some(format!(
                "{base}/embed/{tmdb}/{season}/{episode}?type=tv&id={tmdb}&season={season}&episode={episode}"
            ))
        }
        "anime" => {
            let anilist = anilist_id?.trim();
            if !is_numeric_external_id(anilist) {
                return None;
            }
            let mut url = format!("{base}/embed/anime/{anilist}?type=anime&id={anilist}");
            if let (Some(season), Some(episode)) = (target.season, target.episode) {
                if !(0..=9999).contains(&season) || !(1..=99_999).contains(&episode) {
                    return None;
                }
                url.push_str(&format!("&season={season}&episode={episode}"));
            }
            Some(url)
        }
        _ => None,
    }
}

pub fn validate_video_id(provider_id: &str, video_id: &str) -> Result<(), String> {
    let video_id = video_id.trim();
    if video_id.is_empty() || video_id.len() > 200 {
        return Err("video_id must be 1..200 characters".to_string());
    }
    match provider_id {
        "youtube" => {
            if video_id.len() == 11
                && video_id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            {
                Ok(())
            } else {
                Err("youtube video_id must be 11 characters of [A-Za-z0-9_-]".to_string())
            }
        }
        "vimeo" => {
            if video_id.chars().all(|ch| ch.is_ascii_digit()) {
                Ok(())
            } else {
                Err("vimeo video_id must be numeric".to_string())
            }
        }
        "internet_archive" => {
            if video_id.len() <= 200
                && video_id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            {
                Ok(())
            } else {
                Err("internet_archive video_id must match [A-Za-z0-9._-]".to_string())
            }
        }
        "personal_library" => Ok(()),
        _ => {
            if video_id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            {
                Ok(())
            } else {
                Err("video_id must match [A-Za-z0-9._-]".to_string())
            }
        }
    }
}

pub fn validate_mapping_url(provider_id: &str, raw: &str) -> Result<(), String> {
    validate_mapping_url_with_base(provider_id, raw, None)
}

pub fn validate_mapping_url_with_base(
    provider_id: &str,
    raw: &str,
    base_url: Option<&str>,
) -> Result<(), String> {
    let allowed: Vec<String> = allowed_origins_for_provider(provider_id)
        .iter()
        .map(|origin| (*origin).to_string())
        .collect();
    validate_mapping_url_with_origins(provider_id, raw, base_url, &allowed)
}

pub fn validate_mapping_url_with_origins(
    provider_id: &str,
    raw: &str,
    base_url: Option<&str>,
    allowed_origins: &[String],
) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("url must be 1..2048 characters".to_string());
    }
    if provider_id == "personal_library" {
        if trimmed.starts_with('/') {
            if trimmed.starts_with("//") {
                return Err("url must not be protocol-relative".to_string());
            }
            return Ok(());
        }
        let url = url::Url::parse(trimmed).map_err(|_| "url must be a valid URL".to_string())?;
        return match url.scheme() {
            "https" => Ok(()),
            "http"
                if url
                    .host_str()
                    .map(|host| {
                        matches!(
                            host.trim_start_matches('[').trim_end_matches(']'),
                            "localhost" | "127.0.0.1" | "::1"
                        )
                    })
                    .unwrap_or(false) =>
            {
                Ok(())
            }
            "http" => Err("url must use https (plain HTTP only for localhost)".to_string()),
            _ => Err("url must use https or a local path".to_string()),
        };
    }
    let url = url::Url::parse(trimmed).map_err(|_| "url must be a valid URL".to_string())?;
    if url.scheme() != "https" {
        return Err("url must use https".to_string());
    }
    let origin = url.origin().ascii_serialization();
    if !allowed_origins.iter().any(|candidate| candidate == &origin)
        && base_url != Some(origin.as_str())
    {
        return Err("url origin is not allowed for this provider".to_string());
    }
    Ok(())
}

fn build_mapping_source(
    meta: &EffectiveProvider,
    priority: i32,
    mapping: &ResolveMappingRow,
    target: &ResolveTarget,
    frontend_url: Option<&str>,
    base_url: Option<&str>,
) -> Option<ResolveSource> {
    let base = base_url.or(meta.default_base_url.as_deref());
    let allowed_origins = effective_allowed_origins_for(meta, base_url);
    let url = match mapping
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(existing) => {
            if validate_mapping_url_with_origins(
                meta.id.as_str(),
                existing,
                base_url,
                &allowed_origins,
            )
            .is_err()
            {
                tracing::warn!(
                    provider_id = meta.id,
                    "ignoring provider mapping with disallowed URL"
                );
                return None;
            }
            existing.to_string()
        }
        None => match meta.id.as_str() {
            "youtube" => {
                if validate_video_id(meta.id.as_str(), &mapping.video_id).is_err() {
                    return None;
                }
                let base = base?;
                let mut url = url::Url::parse(&format!("{base}/embed/placeholder")).ok()?;
                url.set_path(&format!("/embed/{}", mapping.video_id.trim()));
                {
                    let mut query = url.query_pairs_mut();
                    query.append_pair("enablejsapi", "1");
                    query.append_pair("playsinline", "1");
                    query.append_pair("rel", "0");
                    if let Some(origin) = frontend_url.filter(|value| !value.is_empty()) {
                        query.append_pair("origin", origin);
                    }
                }
                url.to_string()
            }
            "vimeo" => {
                if validate_video_id(meta.id.as_str(), &mapping.video_id).is_err() {
                    return None;
                }
                let base = base?;
                format!("{base}/video/{}?controls=1", mapping.video_id.trim())
            }
            "internet_archive" => {
                if validate_video_id(meta.id.as_str(), &mapping.video_id).is_err() {
                    return None;
                }
                let base = base?;
                format!("{base}/embed/{}", mapping.video_id.trim())
            }
            _ => return None,
        },
    };
    Some(ResolveSource {
        provider_id: meta.id.clone(),
        priority,
        url,
        source_type: "direct".to_string(),
        capabilities: source_capabilities(meta),
        allowed_origins,
        is_trailer: mapping.is_trailer,
        video_id: Some(mapping.video_id.clone()),
        season: target.season,
        episode: target.episode,
    })
}

fn mapping_matches_target(mapping: &ResolveMappingRow, target: &ResolveTarget) -> bool {
    if mapping.is_trailer {
        return true;
    }
    if target.media_type == "movie" {
        mapping.season_number.is_none() && mapping.episode_number.is_none()
    } else {
        match (target.season, target.episode) {
            (Some(season), Some(episode)) => {
                mapping.season_number == Some(season) && mapping.episode_number == Some(episode)
            }
            _ => false,
        }
    }
}

fn parse_watch_links(value: &Value) -> Vec<WatchLink> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let (raw_url, raw_name) = match item {
            Value::String(url) => (Some(url.as_str()), None),
            Value::Object(object) => (
                object.get("url").and_then(Value::as_str),
                object
                    .get("name")
                    .or_else(|| object.get("label"))
                    .and_then(Value::as_str),
            ),
            _ => (None, None),
        };
        let Some(raw_url) = raw_url.map(str::trim).filter(|url| !url.is_empty()) else {
            continue;
        };
        let url = match url::Url::parse(raw_url) {
            Ok(url) if url.scheme() == "https" => url,
            _ => continue,
        };
        let name = raw_name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ToString::to_string)
            .or_else(|| url.host_str().map(ToString::to_string))
            .unwrap_or_else(|| "Watch".to_string());
        out.push(WatchLink {
            name,
            url: url.to_string(),
            source: "simkl".to_string(),
        });
        if out.len() >= 10 {
            break;
        }
    }
    out
}

/// Resolve eligible direct providers for a stored title. This function never
/// calls Simkl; it only uses stored external IDs, mappings, blocks and links.
pub async fn resolve_providers(
    pool: &PgPool,
    frontend_url: Option<&str>,
    target: ResolveTarget,
) -> Result<ResolveResponse, ApiError> {
    let provider_rows = load_provider_rows(pool).await.map_err(ApiError::internal)?;
    let definitions = load_effective_providers(pool)
        .await
        .map_err(ApiError::internal)?;

    if let Some(provider_id) = target.provider_id.as_deref() {
        let _ = provider_for_resolve(provider_id, &provider_rows, &definitions)?;
    }

    let simkl_id = parse_title_ref(&target.title_ref).map_err(ApiError::from)?;
    let title_row = sqlx::query_as::<_, ResolveTitleRow>(
        r#"
        SELECT id, type AS media_type, simkl_id, tmdb_id, imdb_id, mal_id, anilist_id, tvdb_id, anidb_id, watch_links
        FROM titles
        WHERE simkl_id = $1 AND type = $2
        ORDER BY created_at ASC, id ASC
        LIMIT 1
        "#,
    )
    .bind(simkl_id)
    .bind(&target.media_type)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::internal)?
    .ok_or_else(title_not_found)?;
    if title_row.media_type != target.media_type {
        return Err(title_type_conflict());
    }

    let blocked: HashSet<String> =
        sqlx::query_scalar("SELECT provider_id FROM provider_title_blocks WHERE title_id = $1")
            .bind(title_row.id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::internal)?
            .into_iter()
            .collect();

    let mappings = sqlx::query_as::<_, ResolveMappingRow>(
        r#"
        SELECT provider_id, season_number, episode_number, video_id, url, label, is_trailer
        FROM provider_mappings
        WHERE title_id = $1 AND enabled = true AND source_type = 'direct'
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(title_row.id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::internal)?;

    let mut sources: Vec<ResolveSource> = Vec::new();

    for row in &provider_rows {
        if !row.enabled {
            continue;
        }
        if let Some(filter) = target.provider_id.as_deref() {
            if row.id != filter {
                continue;
            }
        }
        if blocked.contains(&row.id) {
            continue;
        }
        let Some(meta) = definitions.iter().find(|meta| meta.id == row.id) else {
            continue;
        };
        if !meta.supports_type(&target.media_type) {
            continue;
        }
        match meta.resolution_mode {
            ResolutionMode::ExternalId => {
                if let Some(url) =
                    build_external_provider_url(meta, row.base_url.as_deref(), &target, &title_row)
                {
                    sources.push(ResolveSource {
                        provider_id: meta.id.clone(),
                        priority: row.priority,
                        url,
                        source_type: "direct".to_string(),
                        capabilities: source_capabilities(meta),
                        allowed_origins: effective_allowed_origins_for(
                            meta,
                            row.base_url.as_deref(),
                        ),
                        is_trailer: false,
                        video_id: None,
                        season: target.season,
                        episode: target.episode,
                    });
                }
            }
            ResolutionMode::Mapping => {
                if !meta.supports_admin_mappings {
                    continue;
                }
                let mut selected_playable = false;
                for mapping in mappings
                    .iter()
                    .filter(|mapping| mapping.provider_id == meta.id)
                {
                    if !mapping_matches_target(mapping, &target) {
                        continue;
                    }
                    if !mapping.is_trailer && selected_playable {
                        continue;
                    }
                    let Some(source) = build_mapping_source(
                        meta,
                        row.priority,
                        mapping,
                        &target,
                        frontend_url,
                        row.base_url.as_deref(),
                    ) else {
                        continue;
                    };
                    if !source.is_trailer {
                        selected_playable = true;
                    }
                    sources.push(source);
                }
            }
        }
    }

    let mut where_to_watch = parse_watch_links(&title_row.watch_links);
    let mut seen_watch_urls: HashSet<String> =
        where_to_watch.iter().map(|link| link.url.clone()).collect();
    let playable_urls: HashSet<String> = sources
        .iter()
        .filter(|source| !source.is_trailer)
        .map(|source| source.url.clone())
        .collect();
    for mapping in &mappings {
        if mapping.is_trailer || blocked.contains(&mapping.provider_id) {
            continue;
        }
        let Some(raw_url) = mapping
            .url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let Some(meta) = definitions
            .iter()
            .find(|meta| meta.id == mapping.provider_id)
        else {
            continue;
        };
        let provider_would_be_playable = provider_rows
            .iter()
            .find(|row| row.id == mapping.provider_id)
            .map(|row| row.enabled && meta.supports_type(&target.media_type))
            .unwrap_or(false);
        if provider_would_be_playable {
            continue;
        }
        let allowed = effective_allowed_origins_for(
            meta,
            provider_rows
                .iter()
                .find(|row| row.id == mapping.provider_id)
                .and_then(|row| row.base_url.as_deref()),
        );
        if validate_mapping_url_with_origins(&meta.id, raw_url, None, &allowed).is_err() {
            continue;
        }
        let Ok(parsed) = url::Url::parse(raw_url) else {
            continue;
        };
        if parsed.scheme() != "https" {
            continue;
        }
        let url = parsed.to_string();
        if playable_urls.contains(&url)
            || playable_urls
                .iter()
                .any(|playable| playable.trim() == raw_url)
            || !seen_watch_urls.insert(url.clone())
        {
            continue;
        }
        let name = mapping
            .label
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                provider_rows
                    .iter()
                    .find(|row| row.id == mapping.provider_id)
                    .map(|row| row.name.clone())
                    .unwrap_or_else(|| meta.title.clone())
            });
        where_to_watch.push(WatchLink {
            name,
            url,
            source: "provider_mapping".to_string(),
        });
        if where_to_watch.len() >= 10 {
            break;
        }
    }

    sources.sort_by(|left, right| {
        left.priority
            .cmp(&right.priority)
            .then_with(|| left.is_trailer.cmp(&right.is_trailer))
            .then_with(|| left.provider_id.cmp(&right.provider_id))
    });

    let defaults = load_provider_defaults(pool)
        .await
        .map_err(ApiError::internal)?;
    let default_provider = match title_row.media_type.as_str() {
        "movie" => defaults.movie.as_str(),
        "tv" => defaults.tv.as_str(),
        "anime" => defaults.anime.as_str(),
        _ => "",
    };
    let selected_provider_id = sources
        .iter()
        .find(|source| !source.is_trailer && source.provider_id == default_provider)
        .or_else(|| sources.iter().find(|source| !source.is_trailer))
        .map(|source| source.provider_id.clone());
    let availability = if selected_provider_id.is_some() {
        "playable"
    } else if !where_to_watch.is_empty() {
        "where_to_watch"
    } else {
        "not_available"
    };

    Ok(ResolveResponse {
        title_ref: services::format_title_ref(title_row.simkl_id),
        media_type: title_row.media_type,
        season: target.season,
        episode: target.episode,
        availability: availability.to_string(),
        selected_provider_id,
        sources,
        where_to_watch,
    })
}
