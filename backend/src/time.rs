use chrono::{DateTime, SecondsFormat, Utc};

/// RFC 3339 UTC with millisecond precision, e.g. `2026-12-22T12:00:00.000Z`.
pub fn format_timestamp(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}
