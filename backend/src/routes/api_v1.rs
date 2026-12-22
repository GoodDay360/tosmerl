//! Router export for `/api/v1`. S2's `router.rs` merges this into the nested
//! `/api/v1` router (full mode when `PUBLIC_API_ENABLED=true`, always in
//! sync-only mode).

use axum::Router;

use crate::{extapi, state::AppState};

/// Build external API routes relative to `/api/v1` (no fallback, CORS or
/// security layers — the mounting router supplies those).
pub fn router(state: &AppState) -> Router<AppState> {
    extapi::router(state)
}
