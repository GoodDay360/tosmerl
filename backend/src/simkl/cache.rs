use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use tokio::sync::watch;

use crate::simkl::SimklError;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Version of the parsed/cached Simkl payload contract. Increment whenever the
/// parser or stored payload shape changes; older `simkl_cache` rows are ignored.
pub const PAYLOAD_VERSION: i16 = 2;

#[derive(Clone, Debug)]
pub struct CacheSpec {
    pub key: String,
    pub endpoint: String,
    pub subject_type: Option<String>,
    pub subject_simkl_id: Option<i64>,
}

impl CacheSpec {
    pub fn new(key: impl Into<String>, endpoint: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            endpoint: endpoint.into(),
            subject_type: None,
            subject_simkl_id: None,
        }
    }

    pub fn with_subject(mut self, media_type: &str, simkl_id: i64) -> Self {
        self.subject_type = Some(media_type.to_string());
        self.subject_simkl_id = Some(simkl_id);
        self
    }
}

#[derive(Clone, Debug)]
pub struct FetchedEntry {
    /// `None` only for a negative (not-found) entry.
    pub value: Option<Value>,
    pub is_negative: bool,
    pub fetched_at: DateTime<Utc>,
    pub fresh_until: DateTime<Utc>,
    pub stale_until: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct CacheOutcome {
    pub value: Option<Value>,
    pub is_negative: bool,
    pub stale: bool,
    pub fetched_at: DateTime<Utc>,
    pub from_cache: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub l1_hits: u64,
    pub l2_hits: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearScope {
    All,
    Expired,
}

#[derive(Clone)]
struct MemEntry {
    outcome: CacheOutcome,
    fresh_until: DateTime<Utc>,
    stale_until: DateTime<Utc>,
    size_bytes: usize,
    last_access: u64,
}

struct MemoryState {
    entries: HashMap<String, MemEntry>,
    bytes: usize,
    access_counter: u64,
}

#[derive(Default)]
struct Counters {
    hits: AtomicU64,
    misses: AtomicU64,
    l1_hits: AtomicU64,
    l2_hits: AtomicU64,
}

#[derive(FromRow)]
struct DbRow {
    payload: Option<Value>,
    is_negative: bool,
    payload_version: i16,
    fetched_at: DateTime<Utc>,
    fresh_until: DateTime<Utc>,
    stale_until: DateTime<Utc>,
}

type InflightMap = HashMap<String, watch::Sender<Option<Result<CacheOutcome, SimklError>>>>;

/// Removes the in-flight entry and wakes followers even if the leader future is
/// cancelled/dropped or panics before completion.
struct InflightGuard {
    cache: Arc<SimklCache>,
    key: String,
    sender: watch::Sender<Option<Result<CacheOutcome, SimklError>>>,
    finished: bool,
}

impl InflightGuard {
    fn new(
        cache: Arc<SimklCache>,
        key: String,
        sender: watch::Sender<Option<Result<CacheOutcome, SimklError>>>,
    ) -> Self {
        Self {
            cache,
            key,
            sender,
            finished: false,
        }
    }

    fn finish(
        mut self,
        result: Result<CacheOutcome, SimklError>,
    ) -> Result<CacheOutcome, SimklError> {
        {
            let mut inflight = self
                .cache
                .inflight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let _ = self.sender.send(Some(result.clone()));
            inflight.remove(&self.key);
        }
        self.finished = true;
        result
    }
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut inflight = self
            .cache
            .inflight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = self.sender.send(Some(Err(SimklError::Internal(
            "Simkl in-flight refresh was cancelled".to_string(),
        ))));
        inflight.remove(&self.key);
    }
}

/// Two-tier Simkl cache: bounded in-memory L1 and mandatory PostgreSQL
/// `simkl_cache` L2 write-through with single-flight fetch coalescing.
pub struct SimklCache {
    pool: PgPool,
    max_memory_bytes: usize,
    max_rows: i64,
    memory: Mutex<MemoryState>,
    inflight: Mutex<InflightMap>,
    background_backoff: Mutex<HashMap<String, Instant>>,
    counters: Counters,
}

impl SimklCache {
    pub fn new(pool: PgPool, memory_mb: u64, max_rows: u64) -> Self {
        let max_memory_bytes = (memory_mb as usize).saturating_mul(1024 * 1024);
        Self {
            pool,
            max_memory_bytes,
            max_rows: i64::try_from(max_rows).unwrap_or(i64::MAX),
            memory: Mutex::new(MemoryState {
                entries: HashMap::new(),
                bytes: 0,
                access_counter: 0,
            }),
            inflight: Mutex::new(HashMap::new()),
            background_backoff: Mutex::new(HashMap::new()),
            counters: Counters::default(),
        }
    }

    pub fn payload_version() -> i16 {
        PAYLOAD_VERSION
    }

    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.counters.hits.load(Ordering::Relaxed),
            misses: self.counters.misses.load(Ordering::Relaxed),
            l1_hits: self.counters.l1_hits.load(Ordering::Relaxed),
            l2_hits: self.counters.l2_hits.load(Ordering::Relaxed),
        }
    }

    pub fn memory_stats(&self) -> (u64, u64) {
        let memory = self.memory.lock().expect("simkl cache memory poisoned");
        (
            memory.entries.len() as u64,
            u64::try_from(memory.bytes).unwrap_or(u64::MAX),
        )
    }

    pub async fn db_row_count(&self) -> Result<u64, sqlx::Error> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM simkl_cache")
            .fetch_one(&self.pool)
            .await?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    fn estimate_size(key: &str, payload: Option<&Value>) -> usize {
        let payload_size = payload
            .map(|value| {
                serde_json::to_vec(value)
                    .map(|bytes| bytes.len())
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        key.len().saturating_add(payload_size).saturating_add(128)
    }

    fn memory_get(&self, key: &str) -> Option<MemEntry> {
        let mut memory = self.memory.lock().expect("simkl cache memory poisoned");
        let next_access = memory.access_counter.wrapping_add(1);
        memory.access_counter = next_access;
        let entry = memory.entries.get_mut(key)?;
        entry.last_access = next_access;
        Some(entry.clone())
    }

    fn memory_put(&self, key: &str, entry: MemEntry) {
        if self.max_memory_bytes == 0 || entry.size_bytes > self.max_memory_bytes {
            let mut memory = self.memory.lock().expect("simkl cache memory poisoned");
            if let Some(old) = memory.entries.remove(key) {
                memory.bytes = memory.bytes.saturating_sub(old.size_bytes);
            }
            return;
        }
        let mut memory = self.memory.lock().expect("simkl cache memory poisoned");
        if let Some(old) = memory.entries.remove(key) {
            memory.bytes = memory.bytes.saturating_sub(old.size_bytes);
        }
        memory.bytes = memory.bytes.saturating_add(entry.size_bytes);
        memory.entries.insert(key.to_string(), entry);
        while memory.bytes > self.max_memory_bytes && !memory.entries.is_empty() {
            let victim = memory
                .entries
                .iter()
                .min_by_key(|(candidate_key, candidate)| {
                    (candidate.last_access, (*candidate_key).clone())
                })
                .map(|(candidate_key, _)| candidate_key.clone());
            let Some(victim) = victim else {
                break;
            };
            if let Some(removed) = memory.entries.remove(&victim) {
                memory.bytes = memory.bytes.saturating_sub(removed.size_bytes);
            }
        }
    }

    fn make_mem_entry(
        key: &str,
        outcome: &CacheOutcome,
        fresh_until: DateTime<Utc>,
        stale_until: DateTime<Utc>,
    ) -> MemEntry {
        MemEntry {
            outcome: outcome.clone(),
            fresh_until,
            stale_until,
            size_bytes: Self::estimate_size(key, outcome.value.as_ref()),
            last_access: 0,
        }
    }

    async fn db_get(&self, key: &str) -> Result<Option<DbRow>, sqlx::Error> {
        let row = sqlx::query_as::<_, DbRow>(
            r#"
            SELECT payload, is_negative, payload_version, fetched_at,
                   fresh_until, stale_until
            FROM simkl_cache
            WHERE cache_key = $1
            "#,
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await?;
        if let Some(ref row) = row {
            if row.payload_version != PAYLOAD_VERSION {
                let _ = sqlx::query(
                    "DELETE FROM simkl_cache WHERE cache_key = $1 AND payload_version <> $2",
                )
                .bind(key)
                .bind(PAYLOAD_VERSION)
                .execute(&self.pool)
                .await;
                return Ok(None);
            }
            let _ = sqlx::query(
                "UPDATE simkl_cache SET last_accessed_at = clock_timestamp() WHERE cache_key = $1",
            )
            .bind(key)
            .execute(&self.pool)
            .await;
        }
        Ok(row)
    }

    async fn db_upsert(
        &self,
        spec: &CacheSpec,
        fetched: &FetchedEntry,
        fresh_until: DateTime<Utc>,
        stale_until: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            INSERT INTO simkl_cache
                (cache_key, endpoint, user_id, subject_type, subject_simkl_id,
                 payload, is_negative, payload_version, fetched_at, fresh_until,
                 stale_until, last_accessed_at, created_at, updated_at)
            VALUES
                ($1, $2, NULL, $3, $4, $5, $6, $7, $8, $9, $10,
                 clock_timestamp(), clock_timestamp(), clock_timestamp())
            ON CONFLICT (cache_key) DO UPDATE SET
                endpoint = EXCLUDED.endpoint,
                subject_type = EXCLUDED.subject_type,
                subject_simkl_id = EXCLUDED.subject_simkl_id,
                payload = EXCLUDED.payload,
                is_negative = EXCLUDED.is_negative,
                payload_version = EXCLUDED.payload_version,
                fetched_at = EXCLUDED.fetched_at,
                fresh_until = EXCLUDED.fresh_until,
                stale_until = EXCLUDED.stale_until,
                last_accessed_at = clock_timestamp(),
                updated_at = clock_timestamp()
            "#,
        )
        .bind(&spec.key)
        .bind(&spec.endpoint)
        .bind(spec.subject_type.as_deref())
        .bind(spec.subject_simkl_id)
        .bind(fetched.value.clone())
        .bind(fetched.is_negative)
        .bind(PAYLOAD_VERSION)
        .bind(fetched.fetched_at)
        .bind(fresh_until)
        .bind(stale_until)
        .execute(&self.pool)
        .await?;
        self.enforce_db_cap().await
    }

    async fn enforce_db_cap(&self) -> Result<(), sqlx::Error> {
        if self.max_rows <= 0 {
            let _ = sqlx::query("DELETE FROM simkl_cache")
                .execute(&self.pool)
                .await?;
            return Ok(());
        }
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM simkl_cache")
            .fetch_one(&self.pool)
            .await?;
        let excess = count.saturating_sub(self.max_rows);
        if excess > 0 {
            sqlx::query(
                r#"
                DELETE FROM simkl_cache
                WHERE cache_key IN (
                    SELECT cache_key
                    FROM simkl_cache
                    ORDER BY last_accessed_at ASC, cache_key ASC
                    LIMIT $1
                )
                "#,
            )
            .bind(excess)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    async fn check_cache(&self, key: &str) -> Result<Option<CacheOutcome>, SimklError> {
        let now = Utc::now();
        if let Some(entry) = self.memory_get(key) {
            if now < entry.fresh_until {
                self.counters.hits.fetch_add(1, Ordering::Relaxed);
                self.counters.l1_hits.fetch_add(1, Ordering::Relaxed);
                let mut outcome = entry.outcome;
                outcome.stale = false;
                outcome.from_cache = true;
                return Ok(Some(outcome));
            }
            if !entry.outcome.is_negative && now < entry.stale_until {
                self.counters.hits.fetch_add(1, Ordering::Relaxed);
                self.counters.l1_hits.fetch_add(1, Ordering::Relaxed);
                let mut outcome = entry.outcome;
                outcome.stale = true;
                outcome.from_cache = true;
                return Ok(Some(outcome));
            }
        }

        let row = self.db_get(key).await.map_err(|error| {
            tracing::error!(error = %error, "simkl cache database read failed");
            SimklError::Internal("Simkl cache database read failed".to_string())
        })?;
        let Some(row) = row else {
            return Ok(None);
        };

        let outcome = CacheOutcome {
            value: row.payload,
            is_negative: row.is_negative,
            stale: false,
            fetched_at: row.fetched_at,
            from_cache: true,
        };
        if now < row.fresh_until {
            self.counters.hits.fetch_add(1, Ordering::Relaxed);
            self.counters.l2_hits.fetch_add(1, Ordering::Relaxed);
            let entry = Self::make_mem_entry(key, &outcome, row.fresh_until, row.stale_until);
            self.memory_put(key, entry);
            return Ok(Some(outcome));
        }
        if !outcome.is_negative && now < row.stale_until {
            self.counters.hits.fetch_add(1, Ordering::Relaxed);
            self.counters.l2_hits.fetch_add(1, Ordering::Relaxed);
            let entry = Self::make_mem_entry(key, &outcome, row.fresh_until, row.stale_until);
            self.memory_put(key, entry);
            let mut stale = outcome;
            stale.stale = true;
            return Ok(Some(stale));
        }
        Ok(None)
    }

    async fn store_fetched(
        &self,
        spec: &CacheSpec,
        fetched: FetchedEntry,
    ) -> Result<CacheOutcome, SimklError> {
        if fetched.is_negative && fetched.value.is_some() {
            return Err(SimklError::Internal(
                "Invalid negative Simkl cache entry".to_string(),
            ));
        }
        if !fetched.is_negative && fetched.value.is_none() {
            return Err(SimklError::Internal(
                "Missing Simkl cache payload".to_string(),
            ));
        }

        let fresh_until = fetched.fresh_until.max(fetched.fetched_at);
        let stale_until = if fetched.is_negative {
            fresh_until
        } else {
            fetched.stale_until.max(fresh_until)
        };

        let outcome = CacheOutcome {
            value: fetched.value.clone(),
            is_negative: fetched.is_negative,
            stale: false,
            fetched_at: fetched.fetched_at,
            from_cache: false,
        };

        self.db_upsert(spec, &fetched, fresh_until, stale_until)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "simkl cache database write failed");
                SimklError::Internal("Simkl cache database write failed".to_string())
            })?;

        let entry = Self::make_mem_entry(&spec.key, &outcome, fresh_until, stale_until);
        self.memory_put(&spec.key, entry);
        Ok(outcome)
    }

    fn spawn_background_refresh<F>(self: &Arc<Self>, spec: CacheSpec, fetch: Arc<F>)
    where
        F: Fn(bool) -> BoxFuture<Result<FetchedEntry, SimklError>> + Send + Sync + 'static,
    {
        {
            let backoff = self
                .background_backoff
                .lock()
                .expect("simkl cache backoff poisoned");
            if let Some(until) = backoff.get(&spec.key) {
                if Instant::now() < *until {
                    return;
                }
            }
        }
        {
            let inflight = self.inflight.lock().expect("simkl cache inflight poisoned");
            if inflight.contains_key(&spec.key) {
                return;
            }
        }

        let cache = Arc::clone(self);
        tokio::spawn(async move {
            if let Err(error) = cache.fetch_coalesced(&spec, fetch, false).await {
                tracing::debug!(
                    endpoint = %spec.endpoint,
                    error = ?error,
                    "simkl background refresh failed; stale entry retained"
                );
            }
        });
    }

    async fn fetch_coalesced<F>(
        self: &Arc<Self>,
        spec: &CacheSpec,
        fetch: Arc<F>,
        foreground: bool,
    ) -> Result<CacheOutcome, SimklError>
    where
        F: Fn(bool) -> BoxFuture<Result<FetchedEntry, SimklError>> + Send + Sync + 'static,
    {
        let (sender, follower) = {
            let mut inflight = self.inflight.lock().expect("simkl cache inflight poisoned");
            if let Some(sender) = inflight.get(&spec.key) {
                (sender.clone(), true)
            } else {
                let (sender, _receiver) =
                    watch::channel::<Option<Result<CacheOutcome, SimklError>>>(None);
                inflight.insert(spec.key.clone(), sender.clone());
                (sender, false)
            }
        };

        if follower {
            let mut receiver = sender.subscribe();
            let mut outcome = match receiver.wait_for(|value| value.is_some()).await {
                Ok(value) => value.clone().unwrap_or_else(|| {
                    Err(SimklError::Internal(
                        "Simkl in-flight refresh ended without a result".to_string(),
                    ))
                }),
                Err(_) => Err(SimklError::Internal(
                    "Simkl in-flight refresh channel closed".to_string(),
                )),
            };
            if let Ok(cached) = &mut outcome {
                cached.from_cache = true;
            }
            return outcome;
        }

        self.counters.misses.fetch_add(1, Ordering::Relaxed);
        let guard = InflightGuard::new(Arc::clone(self), spec.key.clone(), sender);
        let result = match fetch(foreground).await {
            Ok(fetched) => self.store_fetched(spec, fetched).await,
            Err(error) => Err(error),
        };
        let result = guard.finish(result);

        {
            let mut backoff = self
                .background_backoff
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if result.is_err() {
                backoff.insert(spec.key.clone(), Instant::now() + Duration::from_secs(10));
            } else {
                backoff.remove(&spec.key);
            }
        }
        result
    }

    /// Return a fresh/stale cached entry or fetch once with all concurrent
    /// callers coalesced onto a single upstream request.
    pub async fn get_or_fetch<F>(
        self: &Arc<Self>,
        spec: CacheSpec,
        fetch: F,
    ) -> Result<CacheOutcome, SimklError>
    where
        F: Fn(bool) -> BoxFuture<Result<FetchedEntry, SimklError>> + Send + Sync + 'static,
    {
        let fetch = Arc::new(fetch);
        if let Some(outcome) = self.check_cache(&spec.key).await? {
            if outcome.stale {
                self.spawn_background_refresh(spec, Arc::clone(&fetch));
            }
            return Ok(outcome);
        }
        self.fetch_coalesced(&spec, fetch, true).await
    }

    /// Write a fetched entry through both tiers, bypassing TTL freshness
    /// checks. Used by admin title refresh.
    pub async fn force_store(
        &self,
        spec: &CacheSpec,
        fetched: FetchedEntry,
    ) -> Result<CacheOutcome, SimklError> {
        self.store_fetched(spec, fetched).await
    }

    /// Clear memory + PostgreSQL rows. `Expired` removes entries whose stale
    /// window ended (and obsolete payload versions); `All` wipes everything.
    pub async fn clear(&self, scope: ClearScope) -> Result<(u64, u64), SimklError> {
        let now = Utc::now();
        let memory_removed = {
            let mut memory = self.memory.lock().expect("simkl cache memory poisoned");
            let before = memory.entries.len();
            match scope {
                ClearScope::All => memory.entries.clear(),
                ClearScope::Expired => {
                    memory.entries.retain(|_, entry| entry.stale_until > now);
                }
            }
            memory.bytes = memory.entries.values().map(|entry| entry.size_bytes).sum();
            (before.saturating_sub(memory.entries.len())) as u64
        };

        let db_result =
            match scope {
                ClearScope::All => {
                    sqlx::query("DELETE FROM simkl_cache")
                        .execute(&self.pool)
                        .await
                }
                ClearScope::Expired => sqlx::query(
                    "DELETE FROM simkl_cache WHERE stale_until <= now() OR payload_version <> $1",
                )
                .bind(PAYLOAD_VERSION)
                .execute(&self.pool)
                .await,
            };
        let db_removed = db_result
            .map(|result| result.rows_affected())
            .map_err(|error| {
                tracing::error!(error = %error, "simkl cache clear failed");
                SimklError::Internal("Simkl cache clear failed".to_string())
            })?;
        Ok((memory_removed, db_removed))
    }

    /// Scheduled cleanup: remove expired stale windows and enforce row cap.
    pub async fn cleanup_expired(&self) -> Result<(u64, u64), SimklError> {
        let removed = self.clear(ClearScope::Expired).await?;
        self.enforce_db_cap().await.map_err(|error| {
            tracing::error!(error = %error, "simkl cache cap cleanup failed");
            SimklError::Internal("Simkl cache cleanup failed".to_string())
        })?;
        Ok(removed)
    }
}
