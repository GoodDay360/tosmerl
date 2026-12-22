//! Shared service layer used by both the website API and the external
//! `/api/v1` API. Every rule for categories, favorites, watch progress and API
//! tokens lives here so both surfaces behave identically.

pub mod categories;
pub mod favorites;
pub mod progress;
pub mod sync;
pub mod titles;
pub mod tokens;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use crate::error::ApiError;

pub const MAX_CATEGORIES_PER_USER: i64 = 100;
pub const MAX_CATEGORY_IDS_PER_FAVORITE: usize = 100;
pub const MAX_BATCH_ITEMS: usize = 100;
pub const MAX_CATEGORY_NAME_CHARS: usize = 50;
pub const MAX_TOKEN_NAME_CHARS: usize = 50;
pub const MAX_ACTIVE_TOKENS: i64 = 5;
pub const CLIENT_TIMESTAMP_FUTURE_SECONDS: i64 = 300;
pub const MAX_TITLE_REF_BYTES: usize = 64;
pub const MAX_TITLE_REF_DIGITS: usize = 19;

#[derive(Debug)]
pub enum ServiceError {
    Database(sqlx::Error),
    Validation {
        field: Option<&'static str>,
        message: String,
    },
    InvalidQuery(&'static str),
    TitleRefInvalid(String),
    TitleTypeConflict,
    UserNotFound,
    UserDisabled,
    FavoriteNotFound,
    CategoryNotFound,
    CategoryDefaultImmutable,
    CategoryNameConflict,
    CategoryLimitReached,
    CategoryOrderInvalid(String),
    ProgressNotFound,
    ClientTimestampFuture,
    TokenMissing,
    TokenInvalid,
    TokenRevoked,
    TokenExpired,
    TokenNotFound,
    TokenLimitReached,
    ApiAccessDisabled,
    PublicApiDisabled,
    InvalidCursor,
    Internal(String),
}

impl ServiceError {
    pub fn validation(field: &'static str, message: impl Into<String>) -> Self {
        Self::Validation {
            field: Some(field),
            message: message.into(),
        }
    }

    pub fn validation_untagged(message: impl Into<String>) -> Self {
        Self::Validation {
            field: None,
            message: message.into(),
        }
    }

    /// Stable uppercase error code from the API contract.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Database(_) => "INTERNAL_ERROR",
            Self::Validation { .. } => "VALIDATION_ERROR",
            Self::InvalidQuery(_) => "INVALID_QUERY",
            Self::TitleRefInvalid(_) => "TITLE_REF_INVALID",
            Self::TitleTypeConflict => "TITLE_TYPE_CONFLICT",
            Self::UserNotFound => "USER_NOT_FOUND",
            Self::UserDisabled => "USER_DISABLED",
            Self::FavoriteNotFound => "FAVORITE_NOT_FOUND",
            Self::CategoryNotFound => "CATEGORY_NOT_FOUND",
            Self::CategoryDefaultImmutable => "CATEGORY_DEFAULT_IMMUTABLE",
            Self::CategoryNameConflict => "CATEGORY_NAME_CONFLICT",
            Self::CategoryLimitReached => "CATEGORY_LIMIT_REACHED",
            Self::CategoryOrderInvalid(_) => "CATEGORY_ORDER_INVALID",
            Self::ProgressNotFound => "PROGRESS_NOT_FOUND",
            Self::ClientTimestampFuture => "CLIENT_TIMESTAMP_FUTURE",
            Self::TokenMissing => "TOKEN_MISSING",
            Self::TokenInvalid => "TOKEN_INVALID",
            Self::TokenRevoked => "TOKEN_REVOKED",
            Self::TokenExpired => "TOKEN_EXPIRED",
            Self::TokenNotFound => "TOKEN_NOT_FOUND",
            Self::TokenLimitReached => "TOKEN_LIMIT_REACHED",
            Self::ApiAccessDisabled => "API_ACCESS_DISABLED",
            Self::PublicApiDisabled => "PUBLIC_API_DISABLED",
            Self::InvalidCursor => "INVALID_CURSOR",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    /// Failed token-authentication attempts counted by the per-IP limiter.
    pub fn is_failed_auth(&self) -> bool {
        matches!(
            self,
            Self::TokenMissing | Self::TokenInvalid | Self::TokenRevoked | Self::TokenExpired
        )
    }
}

impl From<sqlx::Error> for ServiceError {
    fn from(value: sqlx::Error) -> Self {
        map_db_error(value)
    }
}

/// Map trigger and unique-constraint violations raised by the schema back to
/// stable service error codes.
pub fn map_db_error(error: sqlx::Error) -> ServiceError {
    if let sqlx::Error::Database(db_error) = &error {
        let message = db_error.message();
        if message.contains("CATEGORY_DEFAULT_IMMUTABLE") {
            return ServiceError::CategoryDefaultImmutable;
        }
        if message.contains("CATEGORY_LIMIT_REACHED") {
            return ServiceError::CategoryLimitReached;
        }
        if message.contains("TOKEN_LIMIT_REACHED") {
            return ServiceError::TokenLimitReached;
        }
        if db_error.is_unique_violation() {
            if let Some(constraint) = db_error.constraint() {
                if constraint == "favorite_categories_user_name_ci_key" {
                    return ServiceError::CategoryNameConflict;
                }
            }
        }
    }
    ServiceError::Database(error)
}

impl ServiceError {
    /// HTTP status mapped to this error for API surfaces.
    pub fn http_status(&self) -> StatusCode {
        match self {
            ServiceError::Database(_) | ServiceError::Internal(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
            ServiceError::Validation { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            ServiceError::InvalidQuery(_) => StatusCode::BAD_REQUEST,
            ServiceError::TitleRefInvalid(_) => StatusCode::BAD_REQUEST,
            ServiceError::TitleTypeConflict => StatusCode::CONFLICT,
            ServiceError::UserNotFound => StatusCode::NOT_FOUND,
            ServiceError::UserDisabled => StatusCode::FORBIDDEN,
            ServiceError::FavoriteNotFound => StatusCode::NOT_FOUND,
            ServiceError::CategoryNotFound => StatusCode::NOT_FOUND,
            ServiceError::CategoryDefaultImmutable => StatusCode::FORBIDDEN,
            ServiceError::CategoryNameConflict => StatusCode::CONFLICT,
            ServiceError::CategoryLimitReached => StatusCode::CONFLICT,
            ServiceError::CategoryOrderInvalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            ServiceError::ProgressNotFound => StatusCode::NOT_FOUND,
            ServiceError::ClientTimestampFuture => StatusCode::UNPROCESSABLE_ENTITY,
            ServiceError::TokenMissing
            | ServiceError::TokenInvalid
            | ServiceError::TokenRevoked
            | ServiceError::TokenExpired => StatusCode::UNAUTHORIZED,
            ServiceError::TokenNotFound => StatusCode::NOT_FOUND,
            ServiceError::TokenLimitReached => StatusCode::CONFLICT,
            ServiceError::ApiAccessDisabled => StatusCode::FORBIDDEN,
            ServiceError::PublicApiDisabled => StatusCode::FORBIDDEN,
            ServiceError::InvalidCursor => StatusCode::BAD_REQUEST,
        }
    }

    /// Developer-facing fallback message (never a secret or SQL detail).
    pub fn message(&self) -> &'static str {
        match self {
            ServiceError::Database(_) | ServiceError::Internal(_) => "Internal server error",
            ServiceError::Validation { .. } => "Request validation failed",
            ServiceError::InvalidQuery(_) => "One or more query parameters are invalid",
            ServiceError::TitleRefInvalid(_) => "Invalid title reference",
            ServiceError::TitleTypeConflict => "Existing title has a different media type",
            ServiceError::UserNotFound => "User not found",
            ServiceError::UserDisabled => "User account is disabled",
            ServiceError::FavoriteNotFound => "Favorite not found",
            ServiceError::CategoryNotFound => "Category not found",
            ServiceError::CategoryDefaultImmutable => {
                "The Default category cannot be renamed, reordered or deleted"
            }
            ServiceError::CategoryNameConflict => "A category with that name already exists",
            ServiceError::CategoryLimitReached => "Category limit reached",
            ServiceError::CategoryOrderInvalid(_) => "Category order is invalid",
            ServiceError::ProgressNotFound => "Progress item not found",
            ServiceError::ClientTimestampFuture => {
                "The client timestamp is more than five minutes in the future"
            }
            ServiceError::TokenMissing => "Bearer token required",
            ServiceError::TokenInvalid => "Bearer token is invalid",
            ServiceError::TokenRevoked => "Bearer token has been revoked",
            ServiceError::TokenExpired => "Bearer token has expired",
            ServiceError::TokenNotFound => "Token not found",
            ServiceError::TokenLimitReached => "Maximum active token limit reached",
            ServiceError::ApiAccessDisabled => "API access is disabled for this user",
            ServiceError::PublicApiDisabled => "External API is disabled",
            ServiceError::InvalidCursor => "Pagination cursor is invalid or expired",
        }
    }

    pub fn details_json(&self) -> Value {
        match self {
            ServiceError::Validation {
                field: Some(field), ..
            } => json!({ "field": field }),
            ServiceError::InvalidQuery(field) => json!({ "field": field }),
            ServiceError::Validation { field: None, .. } => Value::Null,
            ServiceError::CategoryOrderInvalid(reason) => json!({ "reason": reason }),
            ServiceError::ClientTimestampFuture => json!({ "field": "client_updated_at" }),
            _ => Value::Null,
        }
    }
}

impl From<ServiceError> for ApiError {
    fn from(error: ServiceError) -> Self {
        match &error {
            ServiceError::Database(db_error) => return ApiError::internal(db_error),
            ServiceError::Internal(message) => return ApiError::internal(message),
            _ => {}
        }
        let mut api_error = ApiError::new(error.http_status(), error.code(), error.message());
        let details = error.details_json();
        if !details.is_null() {
            api_error = api_error.with_details(details);
        }
        api_error
    }
}

/// Parse a canonical `simkl:<positive integer without leading zeros>` ref.
pub fn parse_title_ref(raw: &str) -> Result<i64, ServiceError> {
    let invalid = || ServiceError::TitleRefInvalid("Invalid title reference".to_string());
    if raw.len() > MAX_TITLE_REF_BYTES {
        return Err(invalid());
    }
    let Some(rest) = raw.strip_prefix("simkl:") else {
        return Err(invalid());
    };
    if rest.is_empty()
        || rest.len() > MAX_TITLE_REF_DIGITS
        || rest.starts_with('0')
        || !rest.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid());
    }
    let simkl_id: i64 = rest.parse().map_err(|_| invalid())?;
    if simkl_id <= 0 {
        return Err(invalid());
    }
    Ok(simkl_id)
}

pub fn format_title_ref(simkl_id: i64) -> String {
    format!("simkl:{simkl_id}")
}

/// Truncate a timestamp to PostgreSQL microsecond precision so stored values
/// compare equal across round-trips.
pub fn truncate_micros(
    value: DateTime<Utc>,
    field: &'static str,
) -> Result<DateTime<Utc>, ServiceError> {
    DateTime::from_timestamp_micros(value.timestamp_micros())
        .ok_or_else(|| ServiceError::validation(field, format!("{field} is out of range")))
}

/// Parse RFC 3339 with an explicit timezone offset and normalize to UTC
/// microsecond precision.
pub fn parse_rfc3339_micros(raw: &str, field: &'static str) -> Result<DateTime<Utc>, ServiceError> {
    let bytes = raw.as_bytes();
    if bytes.len() < 20 || !matches!(bytes.get(10), Some(b'T' | b't')) {
        return Err(ServiceError::validation(
            field,
            format!("{field} must be an RFC 3339 timestamp with timezone"),
        ));
    }
    let parsed = DateTime::parse_from_rfc3339(raw).map_err(|_| {
        ServiceError::validation(
            field,
            format!("{field} must be an RFC 3339 timestamp with timezone"),
        )
    })?;
    truncate_micros(parsed.with_timezone(&Utc), field)
}

pub fn is_media_type(value: &str) -> bool {
    matches!(value, "movie" | "tv" | "anime")
}

/// Normalize to Unicode NFC, then trim surrounding whitespace. Applied before
/// length checks so decomposed/combining input compares equal to its composed
/// form (duplicate detection is NFC-insensitive).
fn normalize_nfc_trimmed(raw: &str) -> String {
    let composed: String = raw.nfc().collect();
    composed.trim().to_string()
}

/// Normalize and validate a category name shared by website and external API.
/// Applies Unicode NFC, trims surrounding whitespace and enforces 1..=50
/// Unicode code points.
pub fn normalize_category_name(raw: &str) -> Result<String, ServiceError> {
    let normalized = normalize_nfc_trimmed(raw);
    let length = normalized.chars().count();
    if !(1..=MAX_CATEGORY_NAME_CHARS).contains(&length) {
        return Err(ServiceError::validation(
            "name",
            "name must be between 1 and 50 characters",
        ));
    }
    Ok(normalized)
}

pub fn normalize_token_name(raw: &str) -> Result<String, ServiceError> {
    let normalized = normalize_nfc_trimmed(raw);
    let length = normalized.chars().count();
    if !(1..=MAX_TOKEN_NAME_CHARS).contains(&length) {
        return Err(ServiceError::validation(
            "name",
            "name must be between 1 and 50 characters",
        ));
    }
    Ok(normalized)
}
