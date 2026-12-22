use axum::{
    extract::{rejection::QueryRejection, Query, State},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::FromRow;

use super::{
    invalid_query, optional_query_text, pagination, parse_query, parse_time_filter,
    reject_unknown_query, AdminContext, QueryMap,
};
use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
    time::format_timestamp,
};

#[derive(FromRow)]
struct AuditLogRow {
    id: i64,
    actor_type: String,
    actor_label: String,
    action: String,
    target_type: Option<String>,
    target_id: Option<String>,
    target_label: Option<String>,
    ip: Option<String>,
    metadata: Value,
    created_at: DateTime<Utc>,
}

pub(super) async fn list_audit_logs(
    _admin: AdminContext,
    State(state): State<AppState>,
    query: Result<Query<QueryMap>, QueryRejection>,
) -> ApiResult<Response> {
    let params = parse_query(query)?;
    reject_unknown_query(
        &params,
        &[
            "action",
            "actor_label",
            "target_type",
            "target_id",
            "from",
            "to",
            "page",
            "limit",
        ],
    )?;

    let action = optional_query_text(&params, "action", 128)?;
    let actor_label = optional_query_text(&params, "actor_label", 128)?;
    let target_type = optional_query_text(&params, "target_type", 64)?;
    let target_id = optional_query_text(&params, "target_id", 128)?;
    let from = parse_time_filter(&params, "from")?;
    let to = parse_time_filter(&params, "to")?;
    if let (Some(from), Some(to)) = (from, to) {
        if from > to {
            return Err(invalid_query(Some("from")));
        }
    }
    let page = pagination(&params)?;
    let fetch_limit = page
        .limit
        .checked_add(1)
        .ok_or_else(|| invalid_query(Some("limit")))?;

    let mut rows = sqlx::query_as::<_, AuditLogRow>(
        r#"
        SELECT id, actor_type, actor_label, action,
               target_type, target_id, target_label,
               ip::text AS ip, metadata, created_at
        FROM audit_logs
        WHERE ($1::text IS NULL OR action = $1)
          AND ($2::text IS NULL OR actor_label = $2)
          AND ($3::text IS NULL OR target_type = $3)
          AND ($4::text IS NULL OR target_id = $4)
          AND ($5::timestamptz IS NULL OR created_at >= $5)
          AND ($6::timestamptz IS NULL OR created_at <= $6)
        ORDER BY created_at DESC, id DESC
        LIMIT $7 OFFSET $8
        "#,
    )
    .bind(&action)
    .bind(&actor_label)
    .bind(&target_type)
    .bind(&target_id)
    .bind(from)
    .bind(to)
    .bind(fetch_limit)
    .bind(page.offset)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let has_more = rows.len() as i64 > page.limit;
    if has_more {
        rows.truncate(page.limit as usize);
    }

    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id.to_string(),
                "created_at": format_timestamp(row.created_at),
                "actor_type": row.actor_type,
                "actor_label": row.actor_label,
                "action": row.action,
                "target_type": row.target_type,
                "target_id": row.target_id,
                "target_label": row.target_label,
                "ip": row.ip,
                "metadata": row.metadata
            })
        })
        .collect();

    Ok(Json(json!({
        "items": items,
        "page": page.page,
        "limit": page.limit,
        "has_more": has_more
    }))
    .into_response())
}
