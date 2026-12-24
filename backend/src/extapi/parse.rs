//! Request parsing, validation and response helpers for `/api/v1`.

use std::collections::HashMap;

use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, OriginalUri, Request},
    http::{header, HeaderMap, HeaderValue, StatusCode, Uri},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};

use crate::{
    error::ApiError,
    services::{
        self, format_title_ref, normalize_category_name, parse_rfc3339_micros, parse_title_ref,
        progress::ProgressInput, ServiceError,
    },
};

pub const API_BODY_LIMIT_BYTES: usize = 64 * 1024;
pub const BATCH_BODY_LIMIT_BYTES: usize = 256 * 1024;
pub const MAX_URL_BYTES: usize = 2048;
pub const MAX_HEADER_BYTES: usize = 16 * 1024;

/// Detailed error that can be raised either as a whole-request error or inside
/// a batch item result without losing its stable code/message/details.
#[derive(Debug, Clone)]
pub struct ItemError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub details: Value,
}

impl ItemError {
    pub fn validation(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "VALIDATION_ERROR",
            message: message.into(),
            details: json!({ "field": field }),
        }
    }

    pub fn validation_untagged(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "VALIDATION_ERROR",
            message: message.into(),
            details: Value::Null,
        }
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "INVALID_REQUEST",
            message: message.into(),
            details: Value::Null,
        }
    }

    pub fn invalid_request_field(message: impl Into<String>, field: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "INVALID_REQUEST",
            message: message.into(),
            details: json!({ "field": field.into() }),
        }
    }

    pub fn invalid_query(field: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "INVALID_QUERY",
            message: "One or more query parameters are invalid".to_string(),
            details: json!({ "field": field.into() }),
        }
    }

    pub fn payload_too_large() -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            code: "PAYLOAD_TOO_LARGE",
            message: "Request body is too large".to_string(),
            details: Value::Null,
        }
    }

    pub fn unsupported_media_type() -> Self {
        Self {
            status: StatusCode::UNSUPPORTED_MEDIA_TYPE,
            code: "UNSUPPORTED_MEDIA_TYPE",
            message: "Content-Type must be application/json".to_string(),
            details: Value::Null,
        }
    }

    pub fn internal() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "INTERNAL_ERROR",
            message: "Internal server error".to_string(),
            details: Value::Null,
        }
    }

    pub fn from_service(error: ServiceError) -> Self {
        match &error {
            ServiceError::Database(db_error) => {
                tracing::error!(error = %db_error, "database error in external API handler");
                return Self::internal();
            }
            ServiceError::Internal(message) => {
                tracing::error!(error = %message, "internal error in external API handler");
                return Self::internal();
            }
            _ => {}
        }
        Self {
            status: error.http_status(),
            code: error.code(),
            message: error.message().to_string(),
            details: error.details_json(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "message": self.message,
            "details": self.details,
        })
    }

    pub fn into_api(self) -> ApiError {
        let mut error = ApiError::new(self.status, self.code, self.message);
        if !self.details.is_null() {
            error = error.with_details(self.details);
        }
        error
    }
}

impl From<ItemError> for ApiError {
    fn from(error: ItemError) -> Self {
        error.into_api()
    }
}

/// Reject requests whose URL exceeds 2048 bytes or whose header block exceeds
/// 16 KiB, with the shared JSON error envelope.
pub async fn transport_limits(request: Request, next: Next) -> Response {
    // Nested routers strip the mount prefix from the request URI; measure the
    // original client-visible URL when axum preserved it.
    let uri_length = request
        .extensions()
        .get::<OriginalUri>()
        .map(|original| original.0.to_string().len())
        .unwrap_or_else(|| request.uri().to_string().len());
    if uri_length > MAX_URL_BYTES {
        return ItemError::invalid_request_field("Request URL is too long", "url")
            .into_api()
            .into_response();
    }
    let header_bytes: usize = request
        .headers()
        .iter()
        .map(|(name, value)| name.as_str().len() + value.as_bytes().len() + 4)
        .sum();
    if header_bytes > MAX_HEADER_BYTES {
        return ItemError::invalid_request_field("Request headers are too large", "headers")
            .into_api()
            .into_response();
    }
    next.run(request).await
}

pub fn json_response(status: StatusCode, body: Value) -> Response {
    let mut response = (status, Json(body)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub fn empty_response(status: StatusCode) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub fn bytes_from_extractor(result: Result<Bytes, BytesRejection>) -> Result<Bytes, ApiError> {
    match result {
        Ok(bytes) => Ok(bytes),
        Err(rejection) => {
            let status = rejection.status();
            if status == StatusCode::PAYLOAD_TOO_LARGE {
                Err(ItemError::payload_too_large().into())
            } else {
                Err(ItemError::invalid_request("Could not read request body").into())
            }
        }
    }
}

pub fn require_json_content_type(headers: &HeaderMap) -> Result<(), ApiError> {
    let mut values = headers.get_all(header::CONTENT_TYPE).iter();
    let Some(first) = values.next() else {
        return Err(ItemError::unsupported_media_type().into());
    };
    if values.next().is_some() {
        return Err(ItemError::unsupported_media_type().into());
    }
    let Ok(text) = first.to_str() else {
        return Err(ItemError::unsupported_media_type().into());
    };
    let media_type = text.split(';').next().unwrap_or("").trim();
    if !media_type.eq_ignore_ascii_case("application/json") {
        return Err(ItemError::unsupported_media_type().into());
    }
    Ok(())
}

pub fn json_object(bytes: &[u8]) -> Result<Map<String, Value>, ItemError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ItemError::invalid_request("Malformed JSON request"))?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(ItemError::invalid_request(
            "Request body must be a JSON object",
        )),
    }
}

/// Read the raw body, enforce `application/json`, and parse a strict JSON
/// object (unknown fields are rejected by the caller after this).
pub fn parse_body_map(
    result: Result<Bytes, BytesRejection>,
    headers: &HeaderMap,
) -> Result<(Bytes, Map<String, Value>), ApiError> {
    let bytes = bytes_from_extractor(result)?;
    require_json_content_type(headers)?;
    let map = json_object(&bytes).map_err(ApiError::from)?;
    Ok((bytes, map))
}

pub fn reject_unknown_fields(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), ItemError> {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(ItemError::invalid_request_field(
                format!("Unknown field: {key}"),
                key.clone(),
            ));
        }
    }
    Ok(())
}

pub fn required_string(map: &Map<String, Value>, field: &'static str) -> Result<String, ItemError> {
    match map.get(field) {
        None => Err(ItemError::validation(field, format!("{field} is required"))),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(ItemError::validation(
            field,
            format!("{field} must be a string"),
        )),
    }
}

pub fn optional_string(
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, ItemError> {
    match map.get(field) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(ItemError::validation(
            field,
            format!("{field} must be a string"),
        )),
    }
}

pub fn required_number(map: &Map<String, Value>, field: &'static str) -> Result<f64, ItemError> {
    match map.get(field) {
        None | Some(Value::Null) => {
            Err(ItemError::validation(field, format!("{field} is required")))
        }
        Some(Value::Number(number)) => {
            let value = number
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| {
                    ItemError::validation(field, format!("{field} must be a finite number"))
                })?;
            Ok(value)
        }
        Some(_) => Err(ItemError::validation(
            field,
            format!("{field} must be a number"),
        )),
    }
}

pub fn optional_nullable_number(
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<f64>, ItemError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let value = number
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| {
                    ItemError::validation(field, format!("{field} must be a finite number"))
                })?;
            Ok(Some(value))
        }
        Some(_) => Err(ItemError::validation(
            field,
            format!("{field} must be a number or null"),
        )),
    }
}

pub fn optional_nullable_i32(
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<i32>, ItemError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let value = number
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| {
                    ItemError::validation(field, format!("{field} must be an integer"))
                })?;
            Ok(Some(value))
        }
        Some(_) => Err(ItemError::validation(
            field,
            format!("{field} must be an integer or null"),
        )),
    }
}

pub fn optional_bool(
    map: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<bool>, ItemError> {
    match map.get(field) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(ItemError::validation(
            field,
            format!("{field} must be a boolean"),
        )),
    }
}

/// Parse and validate one external progress input. Shared by `PUT /progress`
/// and each item of `POST /progress/batch`.
pub fn parse_progress_input_map(map: &Map<String, Value>) -> Result<ProgressInput, ItemError> {
    reject_unknown_fields(
        map,
        &[
            "title_ref",
            "type",
            "season",
            "episode",
            "position_seconds",
            "duration_seconds",
            "watched",
            "client_updated_at",
        ],
    )?;
    let title_ref = required_string(map, "title_ref")?;
    let media_type = required_string(map, "type")?;
    let season = optional_nullable_i32(map, "season")?;
    let episode = optional_nullable_i32(map, "episode")?;
    let position_seconds = required_number(map, "position_seconds")?;
    let duration_seconds = optional_nullable_number(map, "duration_seconds")?;
    let watched = optional_bool(map, "watched")?;
    let client_updated_raw = required_string(map, "client_updated_at")?;
    let client_updated_at = parse_rfc3339_micros(&client_updated_raw, "client_updated_at")
        .map_err(ItemError::from_service)?;

    Ok(ProgressInput {
        title_ref,
        media_type,
        season,
        episode,
        position_seconds: Some(position_seconds),
        duration_seconds,
        watched,
        client_updated_at: Some(client_updated_at),
        provider_id: None,
        base_updated_at: None,
    })
}

// ---------------------------------------------------------------------------
// Query string parsing helpers
// ---------------------------------------------------------------------------

pub fn parse_query(uri: &Uri, allowed: &[&str]) -> Result<HashMap<String, String>, ApiError> {
    let mut params = HashMap::new();
    if let Some(raw) = uri.query() {
        for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            let key = key.into_owned();
            if !allowed.contains(&key.as_str()) {
                return Err(ItemError::invalid_query(key).into());
            }
            if params.contains_key(&key) {
                return Err(ItemError::invalid_query(key).into());
            }
            params.insert(key, value.into_owned());
        }
    }
    Ok(params)
}

pub fn query_limit(params: &HashMap<String, String>) -> Result<i64, ApiError> {
    match params.get("limit") {
        None => Ok(50),
        Some(raw) => {
            let value: i64 = raw.parse().map_err(|_| ItemError::invalid_query("limit"))?;
            if !(1..=100).contains(&value) {
                return Err(ItemError::invalid_query("limit").into());
            }
            Ok(value)
        }
    }
}

pub fn query_cursor(params: &HashMap<String, String>) -> Option<&str> {
    params.get("cursor").map(String::as_str)
}

pub fn query_bool(
    params: &HashMap<String, String>,
    name: &'static str,
) -> Result<Option<bool>, ApiError> {
    match params.get(name) {
        None => Ok(None),
        Some(raw) if raw == "true" => Ok(Some(true)),
        Some(raw) if raw == "false" => Ok(Some(false)),
        Some(_) => Err(ItemError::invalid_query(name).into()),
    }
}

pub fn query_media_type(params: &HashMap<String, String>) -> Result<Option<String>, ApiError> {
    match params.get("type") {
        None => Ok(None),
        Some(raw) if services::is_media_type(raw) => Ok(Some(raw.clone())),
        Some(_) => Err(ItemError::invalid_query("type").into()),
    }
}

pub fn query_updated_since(
    params: &HashMap<String, String>,
) -> Result<Option<DateTime<Utc>>, ApiError> {
    match params.get("updated_since") {
        None => Ok(None),
        Some(raw) => {
            let parsed = parse_rfc3339_micros(raw, "updated_since")
                .map_err(|_| ItemError::invalid_query("updated_since"))?;
            Ok(Some(parsed))
        }
    }
}

/// Parse `title_ref` query filter; malformed refs are 400 `TITLE_REF_INVALID`.
pub fn query_title_ref(params: &HashMap<String, String>) -> Result<Option<String>, ApiError> {
    match params.get("title_ref") {
        None => Ok(None),
        Some(raw) => {
            let id = parse_title_ref(raw).map_err(ApiError::from)?;
            Ok(Some(format_title_ref(id)))
        }
    }
}

/// Validate a `{title_ref}` path segment and return its canonical form.
pub fn validate_title_ref_path(raw: &str) -> Result<String, ApiError> {
    let id = parse_title_ref(raw).map_err(ApiError::from)?;
    Ok(format_title_ref(id))
}

/// Parse and normalize a category name before idempotency claiming.
pub fn validated_category_name(raw: &str) -> Result<String, ApiError> {
    normalize_category_name(raw)
        .map_err(ItemError::from_service)
        .map_err(ApiError::from)
}

/// Extract `name` from a category create body.
pub fn parse_category_create(map: &Map<String, Value>) -> Result<String, ApiError> {
    reject_unknown_fields(map, &["name"]).map_err(ApiError::from)?;
    let name = required_string(map, "name").map_err(ApiError::from)?;
    validated_category_name(&name)
}

pub fn parse_category_update(
    map: &Map<String, Value>,
) -> Result<services::categories::CategoryPatch, ApiError> {
    reject_unknown_fields(map, &["name", "sort_order"]).map_err(ApiError::from)?;
    let name = optional_string(map, "name").map_err(ApiError::from)?;
    let sort_order = match map.get("sort_order") {
        None => None,
        Some(Value::Number(number)) => {
            let value = number
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| {
                    ItemError::validation("sort_order", "sort_order must be an integer")
                })?;
            Some(value)
        }
        Some(_) => {
            return Err(ItemError::validation("sort_order", "sort_order must be an integer").into())
        }
    };
    Ok(services::categories::CategoryPatch { name, sort_order })
}

pub fn parse_favorite_input(map: &Map<String, Value>) -> Result<String, ApiError> {
    reject_unknown_fields(map, &["type"]).map_err(ApiError::from)?;
    required_string(map, "type").map_err(ApiError::from)
}

pub fn parse_category_ids(map: &Map<String, Value>) -> Result<Vec<uuid::Uuid>, ApiError> {
    reject_unknown_fields(map, &["category_ids"]).map_err(ApiError::from)?;
    let Some(value) = map.get("category_ids") else {
        return Err(ItemError::validation("category_ids", "category_ids is required").into());
    };
    let Value::Array(items) = value else {
        return Err(ItemError::validation("category_ids", "category_ids must be an array").into());
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(text) = item else {
            return Err(
                ItemError::validation("category_ids", "category_ids must contain strings").into(),
            );
        };
        let id = uuid::Uuid::parse_str(text)
            .map_err(|_| ItemError::from_service(ServiceError::CategoryNotFound))?;
        ids.push(id);
    }
    Ok(ids)
}
