pub mod cache;
pub mod limiter;
pub mod parse;
pub mod service;
pub mod types;

use axum::http::StatusCode;

use crate::error::ApiError;

pub use cache::{CacheStats, ClearScope, SimklCache, PAYLOAD_VERSION};
pub use service::SimklService;
pub use types::*;

#[derive(Debug, Clone)]
pub enum SimklError {
    NotConfigured,
    NotFound,
    Unavailable(String),
    RateLimited { retry_after: u64, paused: bool },
    AuthError,
    InvalidInput(String),
    Internal(String),
}

impl std::fmt::Display for SimklError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => f.write_str("Simkl is not configured"),
            Self::NotFound => f.write_str("Simkl resource not found"),
            Self::Unavailable(reason) => write!(f, "Simkl unavailable: {reason}"),
            Self::RateLimited {
                retry_after,
                paused,
            } => write!(f, "Simkl rate limited ({retry_after}s, paused={paused})"),
            Self::AuthError => f.write_str("Simkl authentication failed"),
            Self::InvalidInput(reason) => write!(f, "Invalid Simkl query: {reason}"),
            Self::Internal(reason) => write!(f, "Simkl internal error: {reason}"),
        }
    }
}

impl std::error::Error for SimklError {}

impl From<SimklError> for ApiError {
    fn from(error: SimklError) -> Self {
        match error {
            SimklError::NotConfigured => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "NOT_CONFIGURED",
                "Simkl is not configured",
            ),
            SimklError::NotFound => {
                ApiError::new(StatusCode::NOT_FOUND, "TITLE_NOT_FOUND", "Title not found")
            }
            SimklError::Unavailable(reason) => {
                tracing::warn!(reason = %reason, "simkl unavailable");
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "SIMKL_UNAVAILABLE",
                    "Simkl metadata is unavailable",
                )
            }
            SimklError::RateLimited { retry_after, .. } => ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "SIMKL_RATE_LIMITED",
                "Simkl rate limit reached",
            )
            .with_retry_after(retry_after),
            SimklError::AuthError => ApiError::new(
                StatusCode::BAD_GATEWAY,
                "SIMKL_AUTH_ERROR",
                "Simkl configuration is invalid",
            ),
            SimklError::InvalidInput(reason) => ApiError::new(
                StatusCode::BAD_REQUEST,
                "INVALID_QUERY",
                "One or more query parameters are invalid",
            )
            .with_details(serde_json::json!({ "reason": reason })),
            SimklError::Internal(reason) => ApiError::internal(reason),
        }
    }
}
