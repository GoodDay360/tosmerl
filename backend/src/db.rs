use std::{fmt, time::Duration};

use serde_json::json;
use sqlx::{postgres::PgPoolOptions, PgPool};
use uuid::Uuid;

use crate::{
    audit::{self, AuditEntry},
    config::Config,
    crypto::{hash_password, is_template_placeholder, password_policy_error},
    models::UserRow,
};

pub async fn connect(config: &crate::config::DbConfig) -> Result<PgPool, sqlx::Error> {
    let options = config.connect_options();
    tokio::time::timeout(
        Duration::from_secs(10),
        PgPoolOptions::new()
            .max_connections(config.max_connections)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options),
    )
    .await
    .map_err(|_| sqlx::Error::PoolTimedOut)?
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

pub async fn admin_exists(pool: &PgPool) -> Result<bool, sqlx::Error> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE role = 'admin' LIMIT 1")
        .fetch_optional(pool)
        .await?;
    Ok(row.is_some())
}

pub fn validate_admin_username(username: &str) -> Result<(), String> {
    if username != username.trim() {
        return Err("ADMIN_USER must not have leading or trailing whitespace".to_string());
    }
    crate::accounts::validate_username(username)
        .map_err(|reason| format!("ADMIN_USER {reason}"))
}

#[derive(Debug)]
pub enum BootstrapError {
    MissingAdminUser,
    InvalidAdminUser(String),
    MissingAdminPassword,
    InvalidAdminPassword(String),
    PlaceholderAdminPassword,
    Hash(String),
    UsernameConflict(String),
    Database(sqlx::Error),
}

impl fmt::Display for BootstrapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingAdminUser => {
                write!(
                    f,
                    "ADMIN_USER is required when bootstrapping the first admin"
                )
            }
            Self::InvalidAdminUser(reason) => write!(f, "ADMIN_USER: {reason}"),
            Self::MissingAdminPassword => {
                write!(
                    f,
                    "ADMIN_PASSWORD is required when bootstrapping the first admin"
                )
            }
            Self::InvalidAdminPassword(reason) => write!(f, "ADMIN_PASSWORD: {reason}"),
            Self::PlaceholderAdminPassword => {
                write!(f, "ADMIN_PASSWORD must not be a template placeholder")
            }
            Self::Hash(reason) => write!(f, "could not hash ADMIN_PASSWORD: {reason}"),
            Self::UsernameConflict(username) => write!(
                f,
                "ADMIN_USER collides with an existing non-admin user ({username})"
            ),
            Self::Database(error) => write!(f, "admin bootstrap database error: {error}"),
        }
    }
}

impl std::error::Error for BootstrapError {}

impl From<sqlx::Error> for BootstrapError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

/// Ensure at least one admin exists. Never overwrites or promotes an existing
/// user; the first admin is created with the ADMIN_PASSWORD from the environment
/// and logs in directly without a forced password change.
pub async fn ensure_bootstrap_admin(
    pool: &PgPool,
    config: &Config,
) -> Result<Option<Uuid>, BootstrapError> {
    if admin_exists(pool).await? {
        return Ok(None);
    }

    let username = config
        .admin_user
        .clone()
        .ok_or(BootstrapError::MissingAdminUser)?;
    validate_admin_username(&username).map_err(BootstrapError::InvalidAdminUser)?;

    let password = config
        .admin_password
        .as_ref()
        .ok_or(BootstrapError::MissingAdminPassword)?;
    if is_template_placeholder(password.expose()) {
        return Err(BootstrapError::PlaceholderAdminPassword);
    }
    if let Some(reason) = password_policy_error(password.expose(), Some(&username)) {
        return Err(BootstrapError::InvalidAdminPassword(reason.to_string()));
    }

    let password_hash = hash_password(password.expose())
        .map_err(|error| BootstrapError::Hash(error.to_string()))?;

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('tosmerl:admin_bootstrap', 0))")
        .execute(&mut *tx)
        .await?;

    // Re-check under the lock; another process may have bootstrapped.
    let existing: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE role = 'admin' LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;
    if existing.is_some() {
        tx.commit().await?;
        return Ok(None);
    }

    let collision: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE lower(username) = lower($1) LIMIT 1")
            .bind(&username)
            .fetch_optional(&mut *tx)
            .await?;
    if collision.is_some() {
        return Err(BootstrapError::UsernameConflict(username));
    }

    let user_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO users
            (username, role, api_access_enabled, password_hash, must_change_password)
        VALUES ($1, 'admin', false, $2, false)
        RETURNING id
        "#,
    )
    .bind(&username)
    .bind(&password_hash)
    .fetch_one(&mut *tx)
    .await?;

    let target_id = user_id.to_string();
    audit::insert(
        &mut tx,
        AuditEntry {
            actor_type: "system",
            actor_user_id: None,
            actor_label: "server",
            action: "system.admin_bootstrap",
            target_type: Some("user"),
            target_user_id: Some(user_id),
            target_label: Some(&username),
            target_id: Some(&target_id),
            metadata: json!({
                "role": "admin",
                "must_change_password": false,
                "api_access_enabled": false
            }),
            ip: None,
        },
    )
    .await?;

    tx.commit().await?;
    Ok(Some(user_id))
}

/// Fetch a user by case-insensitive username.
pub async fn find_user_by_username(
    pool: &PgPool,
    username: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as::<_, UserRow>(
        r#"
        SELECT id, username, role, api_access_enabled, locale, theme, accent,
               password_hash, must_change_password, disabled_at, last_login_at,
               created_at, updated_at
        FROM users
        WHERE lower(username) = lower($1)
        "#,
    )
    .bind(username)
    .fetch_optional(pool)
    .await
}
