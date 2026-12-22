//! In-process fixed-window limiters for `/api/v1`: per-token and per-user
//! read/write buckets plus per-IP failed-authentication attempts. Website
//! traffic never touches these buckets.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::json;
use uuid::Uuid;

use crate::error::ApiError;

const WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitScope {
    Token,
    User,
    Ip,
}

impl LimitScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Token => "token",
            Self::User => "user",
            Self::Ip => "ip",
        }
    }
}

struct Window {
    start: Instant,
    count: u32,
}

pub struct ExternalRateLimits {
    read_limit: u32,
    write_limit: u32,
    failed_auth_limit: u32,
    request_windows: Mutex<HashMap<String, Window>>,
    failed_windows: Mutex<HashMap<IpAddr, Window>>,
}

impl ExternalRateLimits {
    pub fn new(read_limit: u32, write_limit: u32, failed_auth_limit: u32) -> Self {
        Self {
            read_limit: read_limit.max(1),
            write_limit: write_limit.max(1),
            failed_auth_limit: failed_auth_limit.max(1),
            request_windows: Mutex::new(HashMap::new()),
            failed_windows: Mutex::new(HashMap::new()),
        }
    }

    fn retry_after(window: &Window, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(window.start);
        let remaining = WINDOW.saturating_sub(elapsed);
        let millis = remaining.as_millis();
        if millis == 0 {
            1
        } else {
            u64::try_from(millis.div_ceil(1000)).unwrap_or(u64::MAX)
        }
    }

    /// Check and consume both the per-token and per-user buckets for this
    /// request class. Neither bucket is consumed when either is exhausted.
    pub fn check_request(
        &self,
        token_id: Uuid,
        user_id: Uuid,
        is_write: bool,
    ) -> Result<(), (LimitScope, u64)> {
        let limit = if is_write {
            self.write_limit
        } else {
            self.read_limit
        };
        let class = if is_write { 'w' } else { 'r' };
        let token_key = format!("t:{token_id}:{class}");
        let user_key = format!("u:{user_id}:{class}");
        let now = Instant::now();

        let mut windows = self
            .request_windows
            .lock()
            .expect("external rate-limit mutex poisoned");
        if windows.len() > 4096 {
            windows.retain(|_, window| now.saturating_duration_since(window.start) < WINDOW);
        }

        if let Some(window) = windows.get(&token_key) {
            if now.saturating_duration_since(window.start) < WINDOW && window.count >= limit {
                return Err((LimitScope::Token, Self::retry_after(window, now)));
            }
        }
        if let Some(window) = windows.get(&user_key) {
            if now.saturating_duration_since(window.start) < WINDOW && window.count >= limit {
                return Err((LimitScope::User, Self::retry_after(window, now)));
            }
        }

        for key in [token_key, user_key] {
            let window = windows.entry(key).or_insert(Window {
                start: now,
                count: 0,
            });
            if now.saturating_duration_since(window.start) >= WINDOW {
                window.start = now;
                window.count = 0;
            }
            window.count = window.count.saturating_add(1);
        }
        Ok(())
    }

    /// True when the IP's failed-auth bucket is already at its limit.
    pub fn check_failed_auth(&self, ip: IpAddr) -> Result<(), u64> {
        let now = Instant::now();
        let windows = self
            .failed_windows
            .lock()
            .expect("failed-auth limiter mutex poisoned");
        if let Some(window) = windows.get(&ip) {
            if now.saturating_duration_since(window.start) < WINDOW
                && window.count >= self.failed_auth_limit
            {
                return Err(Self::retry_after(window, now));
            }
        }
        Ok(())
    }

    pub fn record_failed_auth(&self, ip: IpAddr) {
        let now = Instant::now();
        let mut windows = self
            .failed_windows
            .lock()
            .expect("failed-auth limiter mutex poisoned");
        if windows.len() > 4096 {
            windows.retain(|_, window| now.saturating_duration_since(window.start) < WINDOW);
        }
        let window = windows.entry(ip).or_insert(Window {
            start: now,
            count: 0,
        });
        if now.saturating_duration_since(window.start) >= WINDOW {
            window.start = now;
            window.count = 0;
        }
        window.count = window.count.saturating_add(1);
    }
}

pub fn rate_limit_error(retry_after: u64, scope: LimitScope) -> ApiError {
    ApiError::rate_limited(retry_after).with_details(json!({
        "scope": scope.as_str(),
        "retry_after_seconds": retry_after
    }))
}
