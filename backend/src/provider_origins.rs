use sqlx::PgPool;

use crate::provider_catalog::load_installed_catalog;

/// Static adapter metadata for CSP/registry consumers.
pub fn allowed_origins_for_provider(provider_id: &str) -> &'static [&'static str] {
    crate::providers::allowed_origins_for_provider(provider_id)
}

/// Enabled provider origins, deduplicated, ordered by provider priority.
/// Origins from the installed (admin-synced) provider catalog are included so
/// updated provider domains are allowed without rebuilding the backend.
pub async fn enabled_provider_origins(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT id, base_url FROM providers WHERE enabled = true ORDER BY priority, id",
    )
    .fetch_all(pool)
    .await?;
    let installed = load_installed_catalog(pool).await.ok().flatten();
    let definitions =
        crate::providers::effective_providers(installed.as_ref().map(|value| &value.document));
    let mut origins: Vec<String> = Vec::new();
    for (id, base_url) in rows {
        if let Some(definition) = definitions.iter().find(|definition| definition.id == id) {
            for origin in &definition.allowed_origins {
                if !origins.iter().any(|existing| existing == origin) {
                    origins.push(origin.clone());
                }
            }
        } else {
            for origin in crate::providers::allowed_origins_for_provider(&id) {
                if !origins.iter().any(|existing| existing == *origin) {
                    origins.push((*origin).to_string());
                }
            }
        }
        if let Some(base) = base_url {
            if !origins.iter().any(|existing| existing == &base) {
                origins.push(base);
            }
        }
    }
    Ok(origins)
}

pub fn build_csp(nonce: &str, frame_origins: &[String]) -> String {
    let frame_src = if frame_origins.is_empty() {
        "'none'".to_string()
    } else {
        frame_origins.join(" ")
    };
    let media_src = if frame_origins.is_empty() {
        "'self' blob:".to_string()
    } else {
        format!("'self' blob: {}", frame_origins.join(" "))
    };
    format!(
        "default-src 'self'; script-src 'self'; worker-src 'self'; manifest-src 'self'; style-src 'self' 'nonce-{nonce}'; font-src 'self'; img-src 'self' data: https://simkl.in; media-src {media_src}; connect-src 'self'; frame-src {frame_src}; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'; upgrade-insecure-requests;"
    )
}
