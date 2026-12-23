use std::{fmt, net::IpAddr, path::PathBuf, str::FromStr};

use ipnet::IpNet;
use sqlx::postgres::{PgConnectOptions, PgSslMode};
use url::Url;

use crate::crypto::{is_demo_password, is_template_placeholder};

#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(***)")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerMode {
    Full,
    SyncOnly,
}

impl ServerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::SyncOnly => "sync-only",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "full" => Some(Self::Full),
            "sync-only" => Some(Self::SyncOnly),
            _ => None,
        }
    }

    pub fn is_full(self) -> bool {
        matches!(self, Self::Full)
    }

    pub fn is_sync_only(self) -> bool {
        matches!(self, Self::SyncOnly)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeError {
    message: String,
}

impl ModeError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ModeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppEnv {
    Development,
    Production,
}

impl AppEnv {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbSslMode {
    Disable,
    Prefer,
    Require,
    VerifyCa,
    VerifyFull,
}

impl DbSslMode {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "disable" => Some(Self::Disable),
            "prefer" => Some(Self::Prefer),
            "require" => Some(Self::Require),
            "verify-ca" => Some(Self::VerifyCa),
            "verify-full" => Some(Self::VerifyFull),
            _ => None,
        }
    }

    fn to_sqlx(self) -> PgSslMode {
        match self {
            Self::Disable => PgSslMode::Disable,
            Self::Prefer => PgSslMode::Prefer,
            Self::Require => PgSslMode::Require,
            Self::VerifyCa => PgSslMode::VerifyCa,
            Self::VerifyFull => PgSslMode::VerifyFull,
        }
    }
}

#[derive(Clone)]
pub struct DbConfig {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub user: String,
    pub password: SecretString,
    pub ssl_mode: DbSslMode,
    pub max_connections: u32,
}

impl DbConfig {
    pub fn connect_options(&self) -> PgConnectOptions {
        // Build field-by-field; never join into a URL string, so special
        // characters in the password (@, #, spaces, etc.) are safe.
        PgConnectOptions::new_without_pgpass()
            .host(&self.host)
            .port(self.port)
            .username(&self.user)
            .password(self.password.expose())
            .database(&self.name)
            .ssl_mode(self.ssl_mode.to_sqlx())
            .application_name("tosmerl-server")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimklTtl {
    pub trending_seconds: u64,
    pub search_seconds: u64,
    pub detail_active_seconds: u64,
    pub detail_finished_seconds: u64,
    pub external_id_seconds: u64,
    pub not_found_seconds: u64,
    pub stale_max_seconds: u64,
}

#[derive(Clone)]
pub struct SimklConfig {
    pub client_id: SecretString,
    pub max_requests_per_second: u32,
    pub cache_memory_mb: u64,
    pub cache_max_rows: u64,
    pub ttl: SimklTtl,
    pub airing_max_fresh_seconds: u64,
    pub next_air_grace_seconds: u64,
    pub base_url: String,
    pub data_base_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookieSameSite {
    Lax,
    Strict,
    None,
}

impl CookieSameSite {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lax => "Lax",
            Self::Strict => "Strict",
            Self::None => "None",
        }
    }
}

fn parse_cookie_same_site() -> Result<CookieSameSite, ConfigError> {
    let value = optional_trimmed("COOKIE_SAME_SITE")?
        .unwrap_or_else(|| "lax".to_string())
        .to_ascii_lowercase();
    match value.as_str() {
        "lax" => Ok(CookieSameSite::Lax),
        "strict" => Ok(CookieSameSite::Strict),
        "none" => Ok(CookieSameSite::None),
        _ => Err(ConfigError::new(
            "COOKIE_SAME_SITE must be lax, strict, or none",
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginLimits {
    pub max_failed_attempts: u32,
    pub window_seconds: u64,
}

#[derive(Clone)]
pub struct Config {
    pub app_env: AppEnv,
    pub mode: ServerMode,
    pub server_host: String,
    pub server_port: u16,
    pub public_api_enabled: bool,
    pub database: DbConfig,
    pub frontend_url: Option<String>,
    pub frontend_dist: Option<PathBuf>,
    pub provider_data_url: Option<String>,
    pub simkl: Option<SimklConfig>,
    pub admin_user: Option<String>,
    pub admin_password: Option<SecretString>,
    pub cors_origins: Vec<String>,
    pub api_read_limit_per_minute: u32,
    pub api_write_limit_per_minute: u32,
    pub api_failed_auth_limit_per_minute: u32,
    pub trusted_proxies: Vec<IpNet>,
    pub login_limits: Option<LoginLimits>,
    pub cookie_secure: bool,
    pub cookie_same_site: CookieSameSite,
    pub hsts: bool,
}

impl Config {
    pub fn is_full(&self) -> bool {
        self.mode.is_full()
    }

    pub fn frontend_kind(&self) -> &'static str {
        match self.mode {
            ServerMode::SyncOnly => "disabled",
            ServerMode::Full => {
                if !self.app_env.is_production() {
                    "dev"
                } else if self.frontend_dist.is_some() {
                    "static"
                } else {
                    "external"
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    message: String,
}

impl ConfigError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

/// Load only the backend-local `.env` from the current working directory.
/// Process environment values win over .env values; a missing .env is fine.
pub fn load_dotenv() -> Result<(), ConfigError> {
    match dotenvy::from_filename(".env") {
        Ok(_) => Ok(()),
        Err(dotenvy::Error::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(ConfigError::new(format!("could not load .env: {err}"))),
    }
}

/// `--mode` wins; then SERVER_MODE; then default full.
pub fn resolve_mode(cli_mode: Option<&str>) -> Result<ServerMode, ModeError> {
    if let Some(raw) = cli_mode {
        return ServerMode::parse(raw)
            .ok_or_else(|| ModeError::new("invalid --mode; valid modes are: full, sync-only"));
    }

    match std::env::var("SERVER_MODE") {
        Ok(raw) if !raw.is_empty() => ServerMode::parse(&raw)
            .ok_or_else(|| ModeError::new("invalid SERVER_MODE; valid modes are: full, sync-only")),
        Ok(_) => Ok(ServerMode::Full),
        Err(std::env::VarError::NotPresent) => Ok(ServerMode::Full),
        Err(std::env::VarError::NotUnicode(_)) => Err(ModeError::new(
            "SERVER_MODE must be valid UTF-8; valid modes are: full, sync-only",
        )),
    }
}

fn get_var(name: &str) -> Result<Option<String>, ConfigError> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(ConfigError::new(format!("{name} must be valid UTF-8")))
        }
    }
}

fn required_raw(name: &str) -> Result<String, ConfigError> {
    match get_var(name)? {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(ConfigError::new(format!("{name} is required"))),
    }
}

fn required_trimmed(name: &str) -> Result<String, ConfigError> {
    let value = required_raw(name)?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::new(format!("{name} must not be empty")));
    }
    Ok(trimmed.to_string())
}

fn optional_trimmed(name: &str) -> Result<Option<String>, ConfigError> {
    Ok(get_var(name)?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty()))
}

fn parse_bool_str(name: &str, raw: &str) -> Result<bool, ConfigError> {
    match raw.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(ConfigError::new(format!("{name} must be true or false"))),
    }
}

fn optional_bool(name: &str, default: bool) -> Result<bool, ConfigError> {
    match get_var(name)? {
        Some(raw) => parse_bool_str(name, &raw),
        None => Ok(default),
    }
}

fn parse_u32_range(name: &str, raw: &str, min: u32, max: u32) -> Result<u32, ConfigError> {
    let value: u32 = raw.trim().parse().map_err(|_| {
        ConfigError::new(format!("{name} must be an integer between {min} and {max}"))
    })?;
    if value < min || value > max {
        return Err(ConfigError::new(format!(
            "{name} must be an integer between {min} and {max}"
        )));
    }
    Ok(value)
}

fn parse_u64_range(name: &str, raw: &str, min: u64, max: u64) -> Result<u64, ConfigError> {
    let value: u64 = raw.trim().parse().map_err(|_| {
        ConfigError::new(format!("{name} must be an integer between {min} and {max}"))
    })?;
    if value < min || value > max {
        return Err(ConfigError::new(format!(
            "{name} must be an integer between {min} and {max}"
        )));
    }
    Ok(value)
}

fn optional_u32(name: &str, default: u32, min: u32, max: u32) -> Result<u32, ConfigError> {
    match get_var(name)? {
        Some(raw) => parse_u32_range(name, &raw, min, max),
        None => Ok(default),
    }
}

fn optional_u64(name: &str, default: u64, min: u64, max: u64) -> Result<u64, ConfigError> {
    match get_var(name)? {
        Some(raw) => parse_u64_range(name, &raw, min, max),
        None => Ok(default),
    }
}

fn optional_positive_u64(name: &str, default: u64) -> Result<u64, ConfigError> {
    match get_var(name)? {
        Some(raw) => parse_u64_range(name, &raw, 1, u64::MAX),
        None => Ok(default),
    }
}

/// Validate an exact origin. Returns the normalized ASCII origin.
pub fn validate_origin(value: &str) -> Result<String, String> {
    if value.is_empty() {
        return Err("must not be empty".to_string());
    }
    if value.contains('*') {
        return Err("must not contain '*'".to_string());
    }
    if value.ends_with('/') {
        return Err("must not end with '/'".to_string());
    }
    let url = Url::parse(value).map_err(|_| "must be a valid origin".to_string())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("must not include userinfo".to_string());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("must not include a query or fragment".to_string());
    }
    if url.path() != "/" {
        return Err("must not include a path".to_string());
    }
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err("scheme must be http or https".to_string());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "must include a host".to_string())?;
    if scheme == "http" {
        let bare_host = host.trim_start_matches('[').trim_end_matches(']');
        if !matches!(bare_host, "localhost" | "127.0.0.1" | "::1") {
            return Err("plain HTTP origins are allowed only for localhost".to_string());
        }
    }
    let origin = url.origin().ascii_serialization();
    if origin == "null" {
        return Err("must be a valid origin".to_string());
    }
    Ok(origin)
}

fn parse_origin_list(name: &str, raw: Option<String>) -> Result<Vec<String>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let mut origins = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let origin = validate_origin(part)
            .map_err(|reason| ConfigError::new(format!("{name}: {reason}")))?;
        if !origins.iter().any(|existing| existing == &origin) {
            origins.push(origin);
        }
    }
    Ok(origins)
}

fn parse_trusted_proxies(raw: Option<String>) -> Result<Vec<IpNet>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let net = IpNet::from_str(part)
            .map_err(|_| ConfigError::new("TRUSTED_PROXIES must contain IPv4/IPv6 CIDRs"))?;
        out.push(net);
    }
    Ok(out)
}

fn parse_db_config() -> Result<DbConfig, ConfigError> {
    let host = required_trimmed("DATABASE_HOST")?;
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ConfigError::new(
            "DATABASE_HOST must be a host name or address without whitespace",
        ));
    }
    let port_raw = required_raw("DATABASE_PORT")?;
    let port = parse_u16_required("DATABASE_PORT", &port_raw)?;
    let name = required_trimmed("DATABASE_NAME")?;
    let user = required_trimmed("DATABASE_USER")?;
    let password = required_raw("DATABASE_PASSWORD")?;
    if password.is_empty() {
        return Err(ConfigError::new("DATABASE_PASSWORD must not be empty"));
    }
    let ssl_mode = match get_var("DATABASE_SSL_MODE")? {
        Some(raw) if !raw.trim().is_empty() => DbSslMode::parse(&raw).ok_or_else(|| {
            ConfigError::new(
                "DATABASE_SSL_MODE must be disable, prefer, require, verify-ca, or verify-full",
            )
        })?,
        _ => DbSslMode::Prefer,
    };
    let max_connections = optional_u32("DATABASE_MAX_CONNECTIONS", 10, 1, 200)?;
    Ok(DbConfig {
        host,
        port,
        name,
        user,
        password: SecretString::new(password),
        ssl_mode,
        max_connections,
    })
}

fn parse_u16_required(name: &str, raw: &str) -> Result<u16, ConfigError> {
    let value: u32 = raw
        .trim()
        .parse()
        .map_err(|_| ConfigError::new(format!("{name} must be an integer between 1 and 65535")))?;
    if value == 0 || value > u16::MAX as u32 {
        return Err(ConfigError::new(format!(
            "{name} must be an integer between 1 and 65535"
        )));
    }
    Ok(value as u16)
}

fn parse_server_host() -> Result<String, ConfigError> {
    let host = required_trimmed("SERVER_HOST")?;
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ConfigError::new(
            "SERVER_HOST must be a host name or IP address without whitespace",
        ));
    }
    Ok(host)
}

fn parse_admin_settings(
    app_env: AppEnv,
) -> Result<(Option<String>, Option<SecretString>), ConfigError> {
    let admin_user = optional_trimmed("ADMIN_USER")?;
    let admin_password = get_var("ADMIN_PASSWORD")?
        .filter(|value| !value.is_empty())
        .map(SecretString::new);

    if app_env.is_production() {
        if let Some(password) = &admin_password {
            if is_template_placeholder(password.expose()) || is_demo_password(password.expose()) {
                return Err(ConfigError::new(
                    "ADMIN_PASSWORD must not be a placeholder or demo value in production",
                ));
            }
        }
    }
    Ok((admin_user, admin_password))
}

fn parse_simkl_config() -> Result<SimklConfig, ConfigError> {
    let client_id = required_trimmed("SIMKL_CLIENT_ID")?;
    if is_template_placeholder(&client_id) {
        return Err(ConfigError::new(
            "SIMKL_CLIENT_ID must be a real client ID, not a template placeholder",
        ));
    }
    let max_requests_per_second = optional_u32("SIMKL_MAX_REQUESTS_PER_SECOND", 5, 1, 10)?;
    let cache_memory_mb = optional_u64("SIMKL_CACHE_MEMORY_MB", 64, 1, 4096)?;
    let cache_max_rows = optional_u64("SIMKL_CACHE_MAX_ROWS", 50_000, 1, 10_000_000)?;
    let ttl = SimklTtl {
        trending_seconds: optional_positive_u64("SIMKL_TRENDING_TTL_SECONDS", 3_600)?,
        search_seconds: optional_positive_u64("SIMKL_SEARCH_TTL_SECONDS", 21_600)?,
        detail_active_seconds: optional_positive_u64("SIMKL_DETAIL_ACTIVE_TTL_SECONDS", 21_600)?,
        detail_finished_seconds: optional_positive_u64(
            "SIMKL_DETAIL_FINISHED_TTL_SECONDS",
            86_400,
        )?,
        external_id_seconds: optional_positive_u64("SIMKL_EXTERNAL_ID_TTL_SECONDS", 604_800)?,
        not_found_seconds: optional_positive_u64("SIMKL_NOT_FOUND_TTL_SECONDS", 1_800)?,
        stale_max_seconds: optional_positive_u64("SIMKL_STALE_MAX_SECONDS", 604_800)?,
    };
    let airing_max_fresh_seconds = optional_positive_u64("SIMKL_AIRING_MAX_FRESH_SECONDS", 1_800)?;
    let next_air_grace_seconds = optional_u64("SIMKL_NEXT_AIR_GRACE_SECONDS", 900, 0, 86_400)?;
    let base_url = match optional_trimmed("SIMKL_BASE_URL")? {
        Some(raw) => validate_origin(&raw)
            .map_err(|reason| ConfigError::new(format!("SIMKL_BASE_URL: {reason}")))?,
        None => "https://api.simkl.com".to_string(),
    };
    let data_base_url = match optional_trimmed("SIMKL_DATA_BASE_URL")? {
        Some(raw) => validate_origin(&raw)
            .map_err(|reason| ConfigError::new(format!("SIMKL_DATA_BASE_URL: {reason}")))?,
        None => "https://data.simkl.in".to_string(),
    };
    Ok(SimklConfig {
        client_id: SecretString::new(client_id),
        max_requests_per_second,
        cache_memory_mb,
        cache_max_rows,
        ttl,
        airing_max_fresh_seconds,
        next_air_grace_seconds,
        base_url,
        data_base_url,
    })
}

fn parse_frontend_dist(app_env: AppEnv) -> Result<Option<PathBuf>, ConfigError> {
    if !app_env.is_production() {
        return Ok(None);
    }
    let Some(raw) = optional_trimmed("FRONTEND_DIST")? else {
        return Ok(None);
    };
    let path = PathBuf::from(&raw);
    let metadata = std::fs::metadata(&path).map_err(|_| {
        ConfigError::new(
            "FRONTEND_DIST must point to an existing readable directory containing index.html",
        )
    })?;
    if !metadata.is_dir() {
        return Err(ConfigError::new("FRONTEND_DIST must point to a directory"));
    }
    let index = path.join("index.html");
    let index_metadata = std::fs::metadata(&index)
        .map_err(|_| ConfigError::new("FRONTEND_DIST must contain a readable index.html"))?;
    if !index_metadata.is_file() {
        return Err(ConfigError::new(
            "FRONTEND_DIST index.html must be a regular file",
        ));
    }
    std::fs::File::open(&index)
        .map_err(|_| ConfigError::new("FRONTEND_DIST index.html must be readable"))?;
    let canonical = std::fs::canonicalize(&path)
        .map_err(|_| ConfigError::new("FRONTEND_DIST could not be resolved to a canonical path"))?;
    Ok(Some(canonical))
}

/// Optional runtime provider catalog URL. Empty or unset uses the repository
/// copy so provider definitions can be updated without rebuilding the server.
fn parse_provider_data_url() -> Result<Option<String>, ConfigError> {
    let raw = optional_trimmed("PROVIDER_DATA_URL")?;
    let value =
        raw.unwrap_or_else(|| crate::provider_catalog::DEFAULT_PROVIDER_DATA_URL.to_string());
    let url = Url::parse(&value)
        .map_err(|_| ConfigError::new("PROVIDER_DATA_URL must be a valid URL"))?;
    if url.scheme() != "https" {
        return Err(ConfigError::new("PROVIDER_DATA_URL must use https"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ConfigError::new(
            "PROVIDER_DATA_URL must not include credentials",
        ));
    }
    if url.host_str().is_none() {
        return Err(ConfigError::new(
            "PROVIDER_DATA_URL must include a hostname",
        ));
    }
    Ok(Some(value))
}

/// Load and validate server configuration for the already-resolved mode.
/// Only variables required by that mode are read or validated.
pub fn load_config(mode: ServerMode) -> Result<Config, ConfigError> {
    let app_env = match get_var("APP_ENV")? {
        None => AppEnv::Development,
        Some(raw) => match raw.trim() {
            "" | "development" => AppEnv::Development,
            "production" => AppEnv::Production,
            _ => {
                return Err(ConfigError::new(
                    "APP_ENV must be development or production",
                ))
            }
        },
    };

    let server_host = parse_server_host()?;
    let port_raw = required_raw("SERVER_PORT")?;
    let server_port = parse_u16_required("SERVER_PORT", &port_raw)?;
    let public_api_enabled = optional_bool("PUBLIC_API_ENABLED", true)?;
    if mode.is_sync_only() && !public_api_enabled {
        return Err(ConfigError::new(
            "PUBLIC_API_ENABLED must be true in sync-only mode",
        ));
    }

    let database = parse_db_config()?;
    let cors_origins = parse_origin_list(
        "PUBLIC_API_CORS_ORIGINS",
        get_var("PUBLIC_API_CORS_ORIGINS")?,
    )?;
    let trusted_proxies = parse_trusted_proxies(get_var("TRUSTED_PROXIES")?)?;
    let api_read_limit_per_minute = optional_u32("API_READ_LIMIT_PER_MINUTE", 60, 1, 10_000)?;
    let api_write_limit_per_minute = optional_u32("API_WRITE_LIMIT_PER_MINUTE", 20, 1, 10_000)?;
    let api_failed_auth_limit_per_minute =
        optional_u32("API_FAILED_AUTH_LIMIT_PER_MINUTE", 20, 1, 10_000)?;

    match mode {
        ServerMode::SyncOnly => Ok(Config {
            app_env,
            mode,
            server_host,
            server_port,
            public_api_enabled,
            database,
            frontend_url: None,
            frontend_dist: None,
            provider_data_url: None,
            simkl: None,
            admin_user: None,
            admin_password: None,
            cors_origins,
            api_read_limit_per_minute,
            api_write_limit_per_minute,
            api_failed_auth_limit_per_minute,
            trusted_proxies,
            login_limits: None,
            cookie_secure: app_env.is_production(),
            cookie_same_site: CookieSameSite::Lax,
            hsts: false,
        }),
        ServerMode::Full => {
            let frontend_raw = required_raw("FRONTEND_URL")?;
            let frontend_url = validate_origin(frontend_raw.trim())
                .map_err(|reason| ConfigError::new(format!("FRONTEND_URL: {reason}")))?;
            let frontend_dist = parse_frontend_dist(app_env)?;
            let provider_data_url = parse_provider_data_url()?;
            let simkl = parse_simkl_config()?;
            let (admin_user, admin_password) = parse_admin_settings(app_env)?;
            let login_limits = Some(LoginLimits {
                max_failed_attempts: optional_u32("LOGIN_MAX_FAILED_ATTEMPTS", 10, 1, 1_000)?,
                window_seconds: optional_u64("LOGIN_WINDOW_SECONDS", 900, 60, 86_400)?,
            });
            let cookie_secure = app_env.is_production() || frontend_url.starts_with("https://");
            let cookie_same_site = parse_cookie_same_site()?;
            if cookie_same_site == CookieSameSite::None && !cookie_secure {
                return Err(ConfigError::new(
                    "COOKIE_SAME_SITE=none requires an HTTPS FRONTEND_URL",
                ));
            }
            let hsts = app_env.is_production() && frontend_url.starts_with("https://");
            Ok(Config {
                app_env,
                mode,
                server_host,
                server_port,
                public_api_enabled,
                database,
                frontend_url: Some(frontend_url),
                frontend_dist,
                provider_data_url,
                simkl: Some(simkl),
                admin_user,
                admin_password,
                cors_origins,
                api_read_limit_per_minute,
                api_write_limit_per_minute,
                api_failed_auth_limit_per_minute,
                trusted_proxies,
                login_limits,
                cookie_secure,
                cookie_same_site,
                hsts,
            })
        }
    }
}

/// Minimal config for management commands: DB + PUBLIC_API_ENABLED only.
/// Mode is resolved separately for consistent CLI behavior.
#[derive(Clone)]
pub struct ManagementConfig {
    pub mode: ServerMode,
    pub database: DbConfig,
    pub public_api_enabled: bool,
}

pub fn load_management_config(mode: ServerMode) -> Result<ManagementConfig, ConfigError> {
    let database = parse_db_config()?;
    let public_api_enabled = optional_bool("PUBLIC_API_ENABLED", true)?;
    Ok(ManagementConfig {
        mode,
        database,
        public_api_enabled,
    })
}

pub fn trusted_proxy_contains(proxies: &[IpNet], ip: IpAddr) -> bool {
    proxies.iter().any(|net| net.contains(&ip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_validation_normalizes_and_rejects_paths() {
        assert_eq!(
            validate_origin("http://localhost:5173").unwrap(),
            "http://localhost:5173"
        );
        assert_eq!(
            validate_origin("https://app.example.com:443").unwrap(),
            "https://app.example.com"
        );
        assert!(validate_origin("http://example.com").is_err());
        assert!(validate_origin("http://localhost:5173/").is_err());
        assert!(validate_origin("http://localhost:5173/path").is_err());
        assert!(validate_origin("http://localhost:5173?x=1").is_err());
        assert!(validate_origin("https://*.example.com").is_err());
        assert!(validate_origin("https://user:pass@example.com").is_err());
        assert!(validate_origin("https://example.com#frag").is_err());
        assert_eq!(
            validate_origin("http://[::1]:5173").unwrap(),
            "http://[::1]:5173"
        );
    }

    #[test]
    fn placeholder_checks_do_not_expose_values() {
        assert!(is_template_placeholder("CHANGE_ME_DATABASE_PASSWORD"));
        assert!(is_template_placeholder("INSERT_PLACEHOLDER"));
        assert!(!is_template_placeholder("0123456789abcdef0123456789abcdef"));
        assert!(!is_demo_password("a-long-real-password"));
    }

    #[test]
    fn bool_parser_is_strict() {
        assert!(parse_bool_str("X", "true").unwrap());
        assert!(!parse_bool_str("X", "false").unwrap());
        assert!(parse_bool_str("X", "1").is_err());
        assert!(parse_bool_str("X", "TRUE").is_err());
    }
}
