use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use chrono::{DateTime, Duration as ChronoDuration, Utc};

use crate::simkl::SimklError;

/// Shared Simkl request pacing plus the daily-quota pause gate.
///
/// Requests reserve a slot spaced by `1 / max_requests_per_second`. Foreground
/// requests are placed before background refreshes: a background caller waits
/// while foreground waiters are queued.
pub struct SimklLimiter {
    interval: Duration,
    state: Mutex<LimiterState>,
}

struct LimiterState {
    next_slot: Instant,
    paused_until: Option<DateTime<Utc>>,
    foreground_waiting: usize,
}

impl SimklLimiter {
    pub fn new(max_requests_per_second: u32) -> Self {
        let rps = max_requests_per_second.clamp(1, 10);
        Self {
            interval: Duration::from_secs_f64(1.0 / f64::from(rps)),
            state: Mutex::new(LimiterState {
                next_slot: Instant::now(),
                paused_until: None,
                foreground_waiting: 0,
            }),
        }
    }

    pub fn pause_until(&self, until: DateTime<Utc>) {
        let mut state = self.state.lock().expect("simkl limiter poisoned");
        if state
            .paused_until
            .map(|current| until > current)
            .unwrap_or(true)
        {
            state.paused_until = Some(until);
        }
    }

    pub fn pause_for_seconds(&self, seconds: u64) {
        let seconds = seconds.max(1) as i64;
        self.pause_until(Utc::now() + ChronoDuration::seconds(seconds));
    }

    pub fn paused_until(&self) -> Option<DateTime<Utc>> {
        let now = Utc::now();
        let mut state = self.state.lock().expect("simkl limiter poisoned");
        if let Some(until) = state.paused_until {
            if until <= now {
                state.paused_until = None;
            }
        }
        state.paused_until
    }

    fn paused_error(&self) -> Option<SimklError> {
        let now = Utc::now();
        let mut state = self.state.lock().expect("simkl limiter poisoned");
        let until = state.paused_until?;
        if until <= now {
            state.paused_until = None;
            return None;
        }
        let millis = (until - now).num_milliseconds();
        let retry_after = ((millis as f64) / 1000.0).ceil() as u64;
        Some(SimklError::RateLimited {
            retry_after: retry_after.max(1),
            paused: true,
        })
    }

    /// Acquire one Simkl request slot. `foreground` requests take priority over
    /// background cache refreshes.
    pub async fn acquire(&self, foreground: bool) -> Result<(), SimklError> {
        loop {
            if let Some(error) = self.paused_error() {
                return Err(error);
            }

            let (wait, defer_for_foreground) = {
                let mut state = self.state.lock().expect("simkl limiter poisoned");
                if !foreground && state.foreground_waiting > 0 {
                    (Duration::from_millis(25), true)
                } else {
                    if foreground {
                        state.foreground_waiting = state.foreground_waiting.saturating_add(1);
                    }
                    let now = Instant::now();
                    if state.next_slot <= now {
                        state.next_slot = now + self.interval;
                        (Duration::ZERO, false)
                    } else {
                        let wait = state.next_slot - now;
                        state.next_slot += self.interval;
                        (wait, false)
                    }
                }
            };

            if defer_for_foreground {
                tokio::time::sleep(wait).await;
                continue;
            }

            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            if foreground {
                let mut state = self.state.lock().expect("simkl limiter poisoned");
                state.foreground_waiting = state.foreground_waiting.saturating_sub(1);
            }
            if let Some(error) = self.paused_error() {
                return Err(error);
            }
            return Ok(());
        }
    }
}
