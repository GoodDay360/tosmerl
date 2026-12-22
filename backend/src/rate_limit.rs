use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::config::LoginLimits;

struct Bucket {
    window_start: Instant,
    failures: u32,
}

/// In-memory fixed-window login failure limiter, keyed independently by IP and
/// normalized username. A successful login clears both keys for that attempt.
pub struct LoginRateLimiter {
    limits: LoginLimits,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl LoginRateLimiter {
    pub fn new(limits: LoginLimits) -> Self {
        Self {
            limits,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn ip_key(ip: IpAddr) -> String {
        format!("ip:{ip}")
    }

    fn user_key(username: &str) -> String {
        format!("user:{}", username.trim().to_lowercase())
    }

    fn prune_and_get_retry(&self, now: Instant, key: &str) -> Option<u64> {
        let buckets = self.buckets.lock().expect("login limiter poisoned");
        let bucket = buckets.get(key)?;
        let window = Duration::from_secs(self.limits.window_seconds);
        let elapsed = now.saturating_duration_since(bucket.window_start);
        if elapsed >= window {
            return None;
        }
        if bucket.failures >= self.limits.max_failed_attempts {
            let remaining = window - elapsed;
            let seconds = remaining.as_secs_f64().ceil() as u64;
            return Some(seconds.max(1));
        }
        None
    }

    /// Returns `Err(retry_after_seconds)` when either key is currently locked.
    pub fn check(&self, ip: IpAddr, username: &str) -> Result<(), u64> {
        let now = Instant::now();
        let ip_retry = self.prune_and_get_retry(now, &Self::ip_key(ip));
        let user_retry = self.prune_and_get_retry(now, &Self::user_key(username));
        match (ip_retry, user_retry) {
            (None, None) => Ok(()),
            (Some(a), Some(b)) => Err(a.max(b)),
            (Some(a), None) => Err(a),
            (None, Some(b)) => Err(b),
        }
    }

    pub fn record_failure(&self, ip: IpAddr, username: &str) {
        let now = Instant::now();
        let window = Duration::from_secs(self.limits.window_seconds);
        let mut buckets = self.buckets.lock().expect("login limiter poisoned");
        for key in [Self::ip_key(ip), Self::user_key(username)] {
            let bucket = buckets.entry(key).or_insert(Bucket {
                window_start: now,
                failures: 0,
            });
            if now.saturating_duration_since(bucket.window_start) >= window {
                bucket.window_start = now;
                bucket.failures = 0;
            }
            bucket.failures = bucket.failures.saturating_add(1);
        }
        // Bound the map against unbounded random usernames/IPs: when large,
        // drop expired buckets opportunistically.
        if buckets.len() > 4096 {
            buckets.retain(|_, bucket| now.saturating_duration_since(bucket.window_start) < window);
        }
    }

    pub fn clear_after_success(&self, ip: IpAddr, username: &str) {
        let mut buckets = self.buckets.lock().expect("login limiter poisoned");
        buckets.remove(&Self::ip_key(ip));
        buckets.remove(&Self::user_key(username));
    }
}
