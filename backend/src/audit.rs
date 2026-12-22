use std::net::IpAddr;

use serde_json::Value;
use sqlx::PgConnection;

pub struct AuditEntry<'a> {
    pub actor_type: &'a str,
    pub actor_user_id: Option<uuid::Uuid>,
    pub actor_label: &'a str,
    pub action: &'a str,
    pub target_type: Option<&'a str>,
    pub target_user_id: Option<uuid::Uuid>,
    pub target_label: Option<&'a str>,
    pub target_id: Option<&'a str>,
    pub metadata: Value,
    pub ip: Option<IpAddr>,
}

pub fn cli_actor_label() -> String {
    let raw = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "cli".to_string());
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "cli".to_string()
    } else {
        trimmed.chars().take(128).collect()
    }
}

/// Insert an audit row using the given connection/transaction. No caller may
/// put passwords, tokens, hashes, CSRF values, or client IDs in metadata.
pub async fn insert(conn: &mut PgConnection, entry: AuditEntry<'_>) -> Result<(), sqlx::Error> {
    let ip_text = entry.ip.map(|ip| ip.to_string());
    sqlx::query(
        r#"
        INSERT INTO audit_logs
            (actor_type, actor_user_id, actor_label, action,
             target_type, target_user_id, target_label, target_id, metadata, ip)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::inet)
        "#,
    )
    .bind(entry.actor_type)
    .bind(entry.actor_user_id)
    .bind(entry.actor_label)
    .bind(entry.action)
    .bind(entry.target_type)
    .bind(entry.target_user_id)
    .bind(entry.target_label)
    .bind(entry.target_id)
    .bind(entry.metadata)
    .bind(ip_text)
    .execute(conn)
    .await?;
    Ok(())
}
