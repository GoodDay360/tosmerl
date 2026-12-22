use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use chrono::{DateTime, NaiveDate, Utc};
use reqwest::{header, redirect::Policy, StatusCode};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use crate::{
    config::SimklConfig,
    simkl::{
        cache::{
            BoxFuture, CacheSpec, CacheStats, ClearScope, FetchedEntry, SimklCache, PAYLOAD_VERSION,
        },
        limiter::SimklLimiter,
        parse::{
            attribution, compute_detail_freshness, compute_episodes_freshness, detail_is_active,
            genres_for_type, normalize_media_type, parse_episodes, parse_redirect_location,
            parse_title_cards, parse_title_detail, plural_for_type, title_write_from_card,
            title_write_from_detail, ttl_freshness, TitleWrite,
        },
        types::{
            AiringResponse, BrowseResponse, EpisodesResponse, ExternalIdResult, GenresResponse,
            SearchResponse, TitleCard, TitleDetail, TrendingResponse,
        },
        SimklError,
    },
    time::format_timestamp,
};

const APP_NAME: &str = "tosmerl";
const USER_AGENT: &str = "tosmerl/1.0";

struct Recent429 {
    at: DateTime<Utc>,
    endpoint: String,
    retry_after_seconds: u64,
}

struct Metrics {
    day: Mutex<NaiveDate>,
    calls_today: AtomicU64,
    last_success_at: Mutex<Option<DateTime<Utc>>>,
    recent_429: Mutex<VecDeque<Recent429>>,
}

impl Metrics {
    fn new() -> Self {
        Self {
            day: Mutex::new(Utc::now().date_naive()),
            calls_today: AtomicU64::new(0),
            last_success_at: Mutex::new(None),
            recent_429: Mutex::new(VecDeque::new()),
        }
    }

    fn reset_day_if_needed(&self) {
        let today = Utc::now().date_naive();
        let mut day = self.day.lock().expect("simkl metrics poisoned");
        if *day != today {
            *day = today;
            self.calls_today.store(0, Ordering::Relaxed);
        }
    }

    fn record_call(&self) {
        self.reset_day_if_needed();
        self.calls_today.fetch_add(1, Ordering::Relaxed);
    }

    fn calls_today(&self) -> u64 {
        self.reset_day_if_needed();
        self.calls_today.load(Ordering::Relaxed)
    }

    fn record_success(&self) {
        *self.last_success_at.lock().expect("simkl metrics poisoned") = Some(Utc::now());
    }

    fn last_success_at(&self) -> Option<DateTime<Utc>> {
        *self.last_success_at.lock().expect("simkl metrics poisoned")
    }

    fn record_429(&self, endpoint: &str, retry_after_seconds: u64) {
        let mut recent = self.recent_429.lock().expect("simkl metrics poisoned");
        recent.push_back(Recent429 {
            at: Utc::now(),
            endpoint: endpoint.to_string(),
            retry_after_seconds,
        });
        while recent.len() > 20 {
            recent.pop_front();
        }
    }

    fn recent_429(&self) -> Vec<Recent429> {
        self.recent_429
            .lock()
            .expect("simkl metrics poisoned")
            .iter()
            .map(|event| Recent429 {
                at: event.at,
                endpoint: event.endpoint.clone(),
                retry_after_seconds: event.retry_after_seconds,
            })
            .collect()
    }
}

pub struct SimklService {
    config: Arc<SimklConfig>,
    http: reqwest::Client,
    cache: Arc<SimklCache>,
    limiter: Arc<SimklLimiter>,
    search_lock: Arc<tokio::sync::Mutex<()>>,
    metrics: Arc<Metrics>,
    pool: PgPool,
}

impl SimklService {
    pub fn new(pool: PgPool, config: SimklConfig) -> Result<Arc<Self>, String> {
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(5))
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| {
                format!(
                    "could not initialize Simkl HTTP client: {}",
                    error.without_url()
                )
            })?;
        let cache = Arc::new(SimklCache::new(
            pool.clone(),
            config.cache_memory_mb,
            config.cache_max_rows,
        ));
        let limiter = Arc::new(SimklLimiter::new(config.max_requests_per_second));
        let service = Arc::new(Self {
            config: Arc::new(config),
            http,
            cache,
            limiter,
            search_lock: Arc::new(tokio::sync::Mutex::new(())),
            metrics: Arc::new(Metrics::new()),
            pool,
        });

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let weak = Arc::downgrade(&service);
            handle.spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(300));
                interval.tick().await;
                loop {
                    interval.tick().await;
                    let Some(service) = weak.upgrade() else {
                        break;
                    };
                    if let Err(error) = service.cache.cleanup_expired().await {
                        tracing::warn!(error = ?error, "simkl cache cleanup failed");
                    }
                }
            });
        }
        Ok(service)
    }

    fn build_url(
        &self,
        base: &str,
        path: &str,
        params: &[(String, String)],
    ) -> Result<String, SimklError> {
        let mut url = url::Url::parse(base)
            .map_err(|_| SimklError::Internal("Invalid Simkl base URL".to_string()))?;
        url.set_path(path);
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("client_id", self.config.client_id.expose());
            query.append_pair("app-name", APP_NAME);
            query.append_pair("app-version", env!("CARGO_PKG_VERSION"));
            for (key, value) in params {
                query.append_pair(key, value);
            }
        }
        Ok(url.to_string())
    }

    async fn send_request(
        &self,
        base: &str,
        path: &str,
        params: &[(String, String)],
        foreground: bool,
    ) -> Result<Option<reqwest::Response>, SimklError> {
        let mut attempt = 0u32;
        let mut burst_retried = false;
        loop {
            self.limiter.acquire(foreground).await?;
            let url = self.build_url(base, path, params)?;
            self.metrics.record_call();
            let response = self
                .http
                .get(&url)
                .header(header::ACCEPT, "application/json")
                .send()
                .await
                .map_err(|error| {
                    SimklError::Unavailable(format!(
                        "Simkl request failed: {}",
                        error.without_url()
                    ))
                })?;
            let status = response.status();
            if status.is_success() || status.is_redirection() {
                self.metrics.record_success();
                return Ok(Some(response));
            }
            if status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if matches!(
                status,
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::PRECONDITION_FAILED
            ) {
                return Err(SimklError::AuthError);
            }
            if status == StatusCode::TOO_MANY_REQUESTS {
                let retry_header = parse_retry_after(response.headers());
                let body = response.text().await.unwrap_or_default();
                let error_code = error_code_from_body(&body);
                let retry_after = retry_header.unwrap_or(60).max(1);
                let daily = matches!(
                    error_code.as_deref(),
                    Some("user_limit_exceeded" | "app_limit_exceeded")
                ) || (error_code.is_none()
                    && retry_header.map(|seconds| seconds > 5).unwrap_or(false));
                self.metrics.record_429(&endpoint_label(path), retry_after);
                if daily {
                    self.limiter.pause_for_seconds(retry_after);
                    return Err(SimklError::RateLimited {
                        retry_after,
                        paused: true,
                    });
                }
                if !burst_retried {
                    burst_retried = true;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                self.limiter.pause_for_seconds(retry_after);
                return Err(SimklError::RateLimited {
                    retry_after,
                    paused: true,
                });
            }
            if matches!(status.as_u16(), 500 | 502 | 503) {
                attempt += 1;
                if attempt >= 5 {
                    return Err(SimklError::Unavailable(format!(
                        "Simkl returned HTTP {}",
                        status.as_u16()
                    )));
                }
                let delay = Duration::from_millis(
                    150u64.saturating_mul(1u64 << (attempt.saturating_sub(1)).min(5)),
                );
                tokio::time::sleep(delay).await;
                continue;
            }
            return Err(SimklError::Unavailable(format!(
                "Simkl returned HTTP {}",
                status.as_u16()
            )));
        }
    }

    async fn send_get(
        &self,
        base: &str,
        path: &str,
        params: &[(String, String)],
        foreground: bool,
    ) -> Result<Option<Value>, SimklError> {
        let Some(response) = self.send_request(base, path, params, foreground).await? else {
            return Ok(None);
        };
        if !response.status().is_success() {
            return Err(SimklError::Unavailable(format!(
                "Simkl returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let value: Value = response.json().await.map_err(|error| {
            SimklError::Unavailable(format!(
                "Simkl returned invalid JSON: {}",
                error.without_url()
            ))
        })?;
        Ok(Some(value))
    }

    async fn send_redirect(
        &self,
        params: &[(String, String)],
        foreground: bool,
    ) -> Result<Option<String>, SimklError> {
        let Some(response) = self
            .send_request(&self.config.base_url, "/redirect", params, foreground)
            .await?
        else {
            return Ok(None);
        };
        if response.status().is_redirection() || response.status().is_success() {
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            return Ok(location);
        }
        Err(SimklError::Unavailable(format!(
            "Simkl redirect returned HTTP {}",
            response.status().as_u16()
        )))
    }

    pub async fn search(
        self: &Arc<Self>,
        query: &str,
        media_type: Option<&str>,
        sort: Option<&str>,
        page: u32,
        limit: u32,
    ) -> Result<SearchResponse, SimklError> {
        let query = query.trim();
        let q_len = query.chars().count();
        if !(2..=100).contains(&q_len) {
            return Err(SimklError::InvalidInput(
                "q must be between 2 and 100 characters".to_string(),
            ));
        }
        let media = match media_type {
            None | Some("") | Some("all") => "all",
            Some(raw) => normalize_media_type(raw).ok_or_else(|| {
                SimklError::InvalidInput("type must be all, movie, tv, or anime".to_string())
            })?,
        };
        let sort_value = match sort.map(str::trim).filter(|value| !value.is_empty()) {
            None => None,
            Some(raw) => match raw {
                "relevance" | "release-date" | "last-air-date" | "title" | "rank" => {
                    Some(raw.to_string())
                }
                _ => {
                    return Err(SimklError::InvalidInput(
                        "sort must be relevance, release-date, last-air-date, title, or rank"
                            .to_string(),
                    ))
                }
            },
        };
        let page = page.max(1);
        let limit = limit.clamp(1, 50);
        let q_norm = query.to_lowercase();
        let sort_key = sort_value.as_deref().unwrap_or("relevance");
        let mut params = vec![
            ("q".to_string(), query.to_string()),
            ("extended".to_string(), "full".to_string()),
            ("page".to_string(), page.to_string()),
            ("limit".to_string(), limit.to_string()),
        ];
        if let Some(sort_value) = &sort_value {
            params.push(("sort".to_string(), sort_value.clone()));
        }
        let path = format!("/search/{media}");
        let spec = CacheSpec::new(
            format!("search:{media}:{q_norm}:{sort_key}:{page}:{limit}"),
            "search",
        );
        let ttl = self.config.ttl.search_seconds;
        let stale_max = self.config.ttl.stale_max_seconds;
        let fetch_service = Arc::clone(self);
        let fetch_path = path;
        let fetch_params = params;
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let path = fetch_path.clone();
            let params = fetch_params.clone();
            Box::pin(async move {
                let _search_guard = service.search_lock.lock().await;
                let Some(value) = service
                    .send_get(&service.config.base_url, &path, &params, foreground)
                    .await?
                else {
                    return Ok(negative_entry(&service.config, Utc::now()));
                };
                let now = Utc::now();
                let (fresh_until, stale_until) = ttl_freshness(ttl, stale_max, now);
                Ok(FetchedEntry {
                    value: Some(value),
                    is_negative: false,
                    fetched_at: now,
                    fresh_until,
                    stale_until,
                })
            })
        };

        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().unwrap_or(Value::Null);
        let mut items = parse_title_cards(&raw, if media == "all" { None } else { Some(media) });
        for item in &mut items {
            item.stale = outcome.stale;
        }
        if !outcome.from_cache {
            self.upsert_cards(&items).await?;
        }
        let has_more = items.len() as u32 >= limit;
        Ok(SearchResponse {
            items,
            page,
            limit,
            has_more,
            query: query.to_string(),
            stale: outcome.stale,
            fetched_at: format_timestamp(outcome.fetched_at),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn browse(
        self: &Arc<Self>,
        media_type: &str,
        genre: Option<&str>,
        country: Option<&str>,
        network: Option<&str>,
        year: Option<&str>,
        sort: Option<&str>,
        page: u32,
        limit: u32,
    ) -> Result<BrowseResponse, SimklError> {
        let media = normalize_media_type(media_type).ok_or_else(|| {
            SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
        })?;
        let genre = normalize_slug_segment(genre.unwrap_or("all"), "genre")?;
        let country = normalize_slug_segment(country.unwrap_or("all"), "country")?;
        let network = normalize_slug_segment(network.unwrap_or("all"), "network")?;
        let year = normalize_year_segment(year.unwrap_or("all"))?;
        let sort_value = normalize_browse_sort(sort)?;
        let page = page.clamp(1, 20);
        let limit = limit.clamp(1, 50);
        let path = match media {
            "movie" => format!("/movies/genres/{genre}/movies/{country}/{year}/{sort_value}"),
            "tv" => format!("/tv/genres/{genre}/tv/{country}/{network}/{year}/{sort_value}"),
            "anime" => format!("/anime/genres/{genre}/anime/{network}/{year}/{sort_value}"),
            _ => unreachable!("media type validated"),
        };
        let params = vec![
            ("page".to_string(), page.to_string()),
            ("limit".to_string(), limit.to_string()),
        ];
        let spec = CacheSpec::new(
            format!(
                "browse:{media}:{genre}:{country}:{network}:{year}:{sort_value}:{page}:{limit}"
            ),
            "browse",
        );
        let ttl = self.config.ttl.search_seconds;
        let stale_max = self.config.ttl.stale_max_seconds;
        let fetch_service = Arc::clone(self);
        let fetch_path = path;
        let fetch_params = params;
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let path = fetch_path.clone();
            let params = fetch_params.clone();
            Box::pin(async move {
                let _sequential = service.search_lock.lock().await;
                let Some(value) = service
                    .send_get(&service.config.base_url, &path, &params, foreground)
                    .await?
                else {
                    return Ok(negative_entry(&service.config, Utc::now()));
                };
                let now = Utc::now();
                let (fresh_until, stale_until) = ttl_freshness(ttl, stale_max, now);
                Ok(FetchedEntry {
                    value: Some(value),
                    is_negative: false,
                    fetched_at: now,
                    fresh_until,
                    stale_until,
                })
            })
        };

        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().unwrap_or(Value::Null);
        let mut items = parse_title_cards(&raw, Some(media));
        for item in &mut items {
            item.stale = outcome.stale;
        }
        if !outcome.from_cache {
            self.upsert_cards(&items).await?;
        }
        let has_more = items.len() as u32 >= limit && page < 20;
        Ok(BrowseResponse {
            items,
            page,
            limit,
            has_more,
            stale: outcome.stale,
            fetched_at: format_timestamp(outcome.fetched_at),
            source: "simkl".to_string(),
        })
    }

    pub async fn airing(
        self: &Arc<Self>,
        media_type: &str,
        date: Option<&str>,
        sort: Option<&str>,
    ) -> Result<AiringResponse, SimklError> {
        let media = match normalize_media_type(media_type) {
            Some("tv") => "tv",
            Some("anime") => "anime",
            _ => {
                return Err(SimklError::InvalidInput(
                    "type must be tv or anime for airing".to_string(),
                ))
            }
        };
        let date = normalize_airing_date(date.unwrap_or("today"))?;
        let sort = match sort.map(str::trim).filter(|value| !value.is_empty()) {
            None => "time".to_string(),
            Some("time" | "rank" | "popularity") => sort.unwrap().trim().to_string(),
            _ => {
                return Err(SimklError::InvalidInput(
                    "sort must be time, rank, or popularity".to_string(),
                ))
            }
        };
        let path = format!("/{media}/airing");
        let params = vec![
            ("date".to_string(), date.clone()),
            ("sort".to_string(), sort.clone()),
        ];
        let spec = CacheSpec::new(format!("airing:{media}:{date}:{sort}"), "airing");
        let ttl = self.config.ttl.trending_seconds;
        let stale_max = self.config.ttl.stale_max_seconds;
        let fetch_service = Arc::clone(self);
        let fetch_path = path;
        let fetch_params = params;
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let path = fetch_path.clone();
            let params = fetch_params.clone();
            Box::pin(async move {
                let _sequential = service.search_lock.lock().await;
                let Some(value) = service
                    .send_get(&service.config.base_url, &path, &params, foreground)
                    .await?
                else {
                    return Ok(negative_entry(&service.config, Utc::now()));
                };
                let now = Utc::now();
                let (fresh_until, stale_until) = ttl_freshness(ttl, stale_max, now);
                Ok(FetchedEntry {
                    value: Some(value),
                    is_negative: false,
                    fetched_at: now,
                    fresh_until,
                    stale_until,
                })
            })
        };
        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().unwrap_or(Value::Null);
        let mut items = parse_title_cards(&raw, Some(media));
        for item in &mut items {
            item.stale = outcome.stale;
        }
        if !outcome.from_cache {
            self.upsert_cards(&items).await?;
        }
        Ok(AiringResponse {
            items,
            date,
            stale: outcome.stale,
            fetched_at: format_timestamp(outcome.fetched_at),
        })
    }

    pub async fn trending(
        self: &Arc<Self>,
        media_type: &str,
        window: Option<&str>,
    ) -> Result<TrendingResponse, SimklError> {
        let media = normalize_media_type(media_type).ok_or_else(|| {
            SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
        })?;
        let window = match window.map(str::trim).filter(|value| !value.is_empty()) {
            None => "today",
            Some("today") => "today",
            Some("week") => "week",
            _ => {
                return Err(SimklError::InvalidInput(
                    "window must be today or week".to_string(),
                ))
            }
        };
        let plural = plural_for_type(media).ok_or_else(|| {
            SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
        })?;
        let data_path = format!("/discover/trending/{plural}/{window}_100.json");
        let api_path = format!("/{plural}/trending");
        let spec = CacheSpec::new(format!("trending:{media}:{window}"), "trending");
        let ttl = self.config.ttl.trending_seconds;
        let stale_max = self.config.ttl.stale_max_seconds;
        let fetch_service = Arc::clone(self);
        let fetch_data_path = data_path;
        let fetch_api_path = api_path;
        let fetch_plural = plural.to_string();
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let data_path = fetch_data_path.clone();
            let api_path = fetch_api_path.clone();
            let plural = fetch_plural.clone();
            Box::pin(async move {
                let data_result = service
                    .send_get(&service.config.data_base_url, &data_path, &[], foreground)
                    .await;
                let value = match data_result {
                    Ok(Some(value)) => value,
                    _ => {
                        match service
                            .send_get(&service.config.base_url, &api_path, &[], foreground)
                            .await?
                        {
                            Some(value) => value,
                            None => return Ok(negative_entry(&service.config, Utc::now())),
                        }
                    }
                };
                let selected = if value.is_array() {
                    value
                } else {
                    value
                        .get(&plural)
                        .cloned()
                        .unwrap_or(Value::Array(Vec::new()))
                };
                let now = Utc::now();
                let (fresh_until, stale_until) = ttl_freshness(ttl, stale_max, now);
                Ok(FetchedEntry {
                    value: Some(selected),
                    is_negative: false,
                    fetched_at: now,
                    fresh_until,
                    stale_until,
                })
            })
        };
        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().unwrap_or(Value::Array(Vec::new()));
        let mut items = parse_title_cards(&raw, Some(media));
        for item in &mut items {
            item.stale = outcome.stale;
        }
        if !outcome.from_cache {
            self.upsert_cards(&items).await?;
        }
        Ok(TrendingResponse {
            items,
            fetched_at: format_timestamp(outcome.fetched_at),
            stale: outcome.stale,
            attribution: attribution(),
        })
    }

    pub fn genres(media_type: &str) -> Result<GenresResponse, SimklError> {
        let media = normalize_media_type(media_type).ok_or_else(|| {
            SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
        })?;
        Ok(GenresResponse {
            items: genres_for_type(media),
            stale: false,
        })
    }

    pub async fn title_detail(
        self: &Arc<Self>,
        media_type: &str,
        simkl_id: i64,
    ) -> Result<TitleDetail, SimklError> {
        let media = normalize_media_type(media_type).ok_or_else(|| {
            SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
        })?;
        if simkl_id <= 0 {
            return Err(SimklError::InvalidInput(
                "simkl_id must be a positive integer".to_string(),
            ));
        }
        let spec = detail_cache_spec(media, simkl_id);
        let fetch_service = Arc::clone(self);
        let fetch_media = media.to_string();
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let media = fetch_media.clone();
            Box::pin(async move { fetch_detail_entry(service, media, simkl_id, foreground).await })
        };
        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().ok_or_else(|| {
            SimklError::Internal("Cached Simkl detail had no payload".to_string())
        })?;
        let mut detail = parse_title_detail(&raw, media, simkl_id, outcome.fetched_at);
        detail.card.stale = outcome.stale;
        Ok(detail)
    }

    pub async fn episodes(
        self: &Arc<Self>,
        media_type: &str,
        simkl_id: i64,
    ) -> Result<EpisodesResponse, SimklError> {
        let media = match normalize_media_type(media_type) {
            Some("tv") => "tv",
            Some("anime") => "anime",
            _ => {
                return Err(SimklError::InvalidInput(
                    "episodes are only available for tv and anime".to_string(),
                ))
            }
        };
        if simkl_id <= 0 {
            return Err(SimklError::InvalidInput(
                "simkl_id must be a positive integer".to_string(),
            ));
        }
        let spec = episodes_cache_spec(media, simkl_id);
        let fetch_service = Arc::clone(self);
        let fetch_media = media.to_string();
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let media = fetch_media.clone();
            Box::pin(
                async move { fetch_episodes_entry(service, media, simkl_id, foreground).await },
            )
        };
        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().unwrap_or(Value::Array(Vec::new()));
        let items = parse_episodes(&raw);
        Ok(EpisodesResponse {
            items,
            stale: outcome.stale,
            fetched_at: format_timestamp(outcome.fetched_at),
        })
    }

    pub async fn resolve_external_id(
        self: &Arc<Self>,
        kind: &str,
        value: &str,
        media_type: Option<&str>,
    ) -> Result<ExternalIdResult, SimklError> {
        let kind = kind.trim().to_ascii_lowercase();
        if !matches!(
            kind.as_str(),
            "imdb" | "tmdb" | "tvdb" | "mal" | "anidb" | "anilist" | "kitsu"
        ) {
            return Err(SimklError::InvalidInput(
                "unsupported external ID kind".to_string(),
            ));
        }
        let value = value.trim();
        if value.is_empty() || value.chars().count() > 128 {
            return Err(SimklError::InvalidInput(
                "external ID must be 1..128 characters".to_string(),
            ));
        }
        let media = match media_type {
            None => None,
            Some(raw) => Some(normalize_media_type(raw).ok_or_else(|| {
                SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
            })?),
        };
        let media_key = media.unwrap_or("all");
        let spec = CacheSpec::new(
            format!("external:{kind}:{}:{media_key}", value.to_lowercase()),
            "external_id",
        );
        let fetch_service = Arc::clone(self);
        let fetch_kind = kind.clone();
        let fetch_value = value.to_string();
        let fetch_media = media.map(str::to_string);
        let fetch = move |foreground: bool| -> BoxFuture<Result<FetchedEntry, SimklError>> {
            let service = Arc::clone(&fetch_service);
            let kind = fetch_kind.clone();
            let value = fetch_value.clone();
            let media = fetch_media.clone();
            Box::pin(
                async move { fetch_external_entry(service, kind, value, media, foreground).await },
            )
        };
        let outcome = self.cache.get_or_fetch(spec, fetch).await?;
        if outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        let raw = outcome.value.clone().ok_or_else(|| {
            SimklError::Internal("Cached external ID payload missing".to_string())
        })?;
        serde_json::from_value::<ExternalIdResult>(raw)
            .map_err(|_| SimklError::Internal("Cached external ID payload was invalid".to_string()))
    }

    pub async fn refresh_title(
        self: &Arc<Self>,
        media_type: &str,
        simkl_id: i64,
    ) -> Result<Value, SimklError> {
        let media = normalize_media_type(media_type).ok_or_else(|| {
            SimklError::InvalidInput("type must be movie, tv, or anime".to_string())
        })?;
        if simkl_id <= 0 {
            return Err(SimklError::InvalidInput(
                "simkl_id must be a positive integer".to_string(),
            ));
        }

        let detail_entry =
            fetch_detail_entry(Arc::clone(self), media.to_string(), simkl_id, true).await?;
        let episodes_entry = if media == "movie" {
            None
        } else {
            Some(fetch_episodes_entry(Arc::clone(self), media.to_string(), simkl_id, true).await?)
        };

        let detail_outcome = self
            .cache
            .force_store(&detail_cache_spec(media, simkl_id), detail_entry)
            .await?;
        if let Some(episodes_entry) = episodes_entry {
            self.cache
                .force_store(&episodes_cache_spec(media, simkl_id), episodes_entry)
                .await?;
        }

        if detail_outcome.is_negative {
            return Err(SimklError::NotFound);
        }
        Ok(json!({
            "refreshed": true,
            "stale": false,
            "fetched_at": format_timestamp(detail_outcome.fetched_at),
        }))
    }

    pub async fn clear_cache(&self, scope: &str) -> Result<Value, SimklError> {
        let scope = match scope.trim() {
            "all" => ClearScope::All,
            "expired" => ClearScope::Expired,
            _ => {
                return Err(SimklError::InvalidInput(
                    "scope must be all or expired".to_string(),
                ))
            }
        };
        let (memory, db) = self.cache.clear(scope).await?;
        Ok(json!({
            "cleared_memory_entries": memory,
            "cleared_db_rows": db,
        }))
    }

    pub async fn cleanup_cache(&self) -> Result<(u64, u64), SimklError> {
        self.cache.cleanup_expired().await
    }

    pub async fn admin_status(&self) -> Result<Value, SimklError> {
        let db_rows = self.cache.db_row_count().await.map_err(|error| {
            tracing::error!(error = %error, "could not count simkl_cache rows");
            SimklError::Internal("Could not read Simkl cache statistics".to_string())
        })?;
        let stats = self.cache.stats();
        let (memory_entries, memory_bytes) = self.cache.memory_stats();
        let total = stats.hits.saturating_add(stats.misses);
        let hit_rate = if total > 0 {
            stats.hits as f64 / total as f64
        } else {
            0.0
        };
        let recent = self.metrics.recent_429();
        let recent_events: Vec<Value> = recent
            .iter()
            .map(|event| {
                json!({
                    "at": format_timestamp(event.at),
                    "endpoint": event.endpoint,
                    "retry_after_seconds": event.retry_after_seconds,
                })
            })
            .collect();
        Ok(json!({
            "configured": true,
            "cache": {
                "hit_rate": hit_rate,
                "hits": stats.hits,
                "misses": stats.misses,
                "memory_entries": memory_entries,
                "memory_bytes": memory_bytes,
                "db_rows": db_rows,
            },
            "calls_today": self.metrics.calls_today(),
            "recent_429": {
                "count": recent.len(),
                "events": recent_events,
            },
            "paused_until": self.limiter.paused_until().map(format_timestamp),
            "last_success_at": self.metrics.last_success_at().map(format_timestamp),
            "capabilities": {
                "anonymous_search": true,
                "trending_files": true,
                "redirect_lookup": true,
                "payload_version": PAYLOAD_VERSION,
            },
        }))
    }

    pub fn cache_stats(&self) -> CacheStats {
        self.cache.stats()
    }

    pub fn memory_stats(&self) -> (u64, u64) {
        self.cache.memory_stats()
    }

    pub async fn db_cache_rows(&self) -> Result<u64, SimklError> {
        self.cache.db_row_count().await.map_err(|error| {
            tracing::error!(error = %error, "could not count simkl_cache rows");
            SimklError::Internal("Could not read Simkl cache row count".to_string())
        })
    }

    pub fn paused_until(&self) -> Option<DateTime<Utc>> {
        self.limiter.paused_until()
    }

    pub fn detail_is_active_for_test(value: &Value) -> bool {
        detail_is_active(value, Utc::now())
    }

    async fn upsert_title_write(&self, write: &TitleWrite) -> Result<(), SimklError> {
        let mut conn = self.pool.acquire().await.map_err(cache_db_error)?;
        upsert_title_write_conn(&mut conn, write)
            .await
            .map_err(cache_db_error)
    }

    async fn upsert_cards(&self, cards: &[TitleCard]) -> Result<(), SimklError> {
        if cards.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await.map_err(cache_db_error)?;
        for card in cards {
            if let Some(write) = title_write_from_card(card) {
                upsert_title_write_conn(&mut tx, &write)
                    .await
                    .map_err(cache_db_error)?;
            }
        }
        tx.commit().await.map_err(cache_db_error)?;
        Ok(())
    }
}

fn cache_db_error(error: sqlx::Error) -> SimklError {
    tracing::error!(error = %error, "simkl title metadata write failed");
    SimklError::Internal("Simkl title metadata write failed".to_string())
}

fn detail_cache_spec(media_type: &str, simkl_id: i64) -> CacheSpec {
    CacheSpec::new(format!("detail:{media_type}:{simkl_id}"), "detail")
        .with_subject(media_type, simkl_id)
}

fn episodes_cache_spec(media_type: &str, simkl_id: i64) -> CacheSpec {
    CacheSpec::new(format!("episodes:{media_type}:{simkl_id}"), "episodes")
        .with_subject(media_type, simkl_id)
}

fn negative_entry(config: &SimklConfig, now: DateTime<Utc>) -> FetchedEntry {
    let (fresh_until, _) = ttl_freshness(
        config.ttl.not_found_seconds,
        config.ttl.stale_max_seconds,
        now,
    );
    FetchedEntry {
        value: None,
        is_negative: true,
        fetched_at: now,
        fresh_until,
        stale_until: fresh_until,
    }
}

async fn fetch_detail_entry(
    service: Arc<SimklService>,
    media_type: String,
    simkl_id: i64,
    foreground: bool,
) -> Result<FetchedEntry, SimklError> {
    let plural = plural_for_type(&media_type)
        .ok_or_else(|| SimklError::InvalidInput("type must be movie, tv, or anime".to_string()))?;
    let path = format!("/{plural}/{simkl_id}");
    let params = vec![("extended".to_string(), "full".to_string())];
    let Some(value) = service
        .send_get(&service.config.base_url, &path, &params, foreground)
        .await?
    else {
        return Ok(negative_entry(&service.config, Utc::now()));
    };
    let now = Utc::now();
    let detail = parse_title_detail(&value, &media_type, simkl_id, now);
    if let Some(mut write) = title_write_from_detail(&detail) {
        write.metadata_fetched_at = Some(now);
        service.upsert_title_write(&write).await?;
    }
    let (fresh_until, stale_until) = compute_detail_freshness(&value, &service.config, now);
    Ok(FetchedEntry {
        value: Some(value),
        is_negative: false,
        fetched_at: now,
        fresh_until,
        stale_until,
    })
}

async fn fetch_episodes_entry(
    service: Arc<SimklService>,
    media_type: String,
    simkl_id: i64,
    foreground: bool,
) -> Result<FetchedEntry, SimklError> {
    let path = match media_type.as_str() {
        "tv" => format!("/tv/episodes/{simkl_id}"),
        "anime" => format!("/anime/episodes/{simkl_id}"),
        _ => {
            return Err(SimklError::InvalidInput(
                "episodes are only available for tv and anime".to_string(),
            ))
        }
    };
    let Some(value) = service
        .send_get(&service.config.base_url, &path, &[], foreground)
        .await?
    else {
        return Ok(negative_entry(&service.config, Utc::now()));
    };
    let now = Utc::now();
    let (fresh_until, stale_until) = compute_episodes_freshness(&value, &service.config, now);
    Ok(FetchedEntry {
        value: Some(value),
        is_negative: false,
        fetched_at: now,
        fresh_until,
        stale_until,
    })
}

async fn fetch_external_entry(
    service: Arc<SimklService>,
    kind: String,
    value: String,
    media_type: Option<String>,
    foreground: bool,
) -> Result<FetchedEntry, SimklError> {
    let mut params = vec![("to".to_string(), "simkl".to_string()), (kind, value)];
    if let Some(media_type) = media_type {
        params.push(("type".to_string(), media_type));
    }
    let Some(location) = service.send_redirect(&params, foreground).await? else {
        return Ok(negative_entry(&service.config, Utc::now()));
    };
    let resolved = parse_redirect_location(&location).ok_or_else(|| {
        SimklError::Unavailable("Simkl redirect did not return a Simkl title URL".to_string())
    })?;
    let value = serde_json::to_value(resolved)
        .map_err(|_| SimklError::Internal("Could not encode Simkl redirect result".to_string()))?;
    let now = Utc::now();
    let (fresh_until, stale_until) = ttl_freshness(
        service.config.ttl.external_id_seconds,
        service.config.ttl.stale_max_seconds,
        now,
    );
    Ok(FetchedEntry {
        value: Some(value),
        is_negative: false,
        fetched_at: now,
        fresh_until,
        stale_until,
    })
}

async fn upsert_title_write_conn(
    conn: &mut PgConnection,
    write: &TitleWrite,
) -> Result<(), sqlx::Error> {
    let release_date = write
        .release_date
        .as_deref()
        .and_then(|raw| NaiveDate::parse_from_str(raw.get(0..10).unwrap_or(raw), "%Y-%m-%d").ok());
    let genres = serde_json::to_value(write.genres.clone().unwrap_or_default())
        .unwrap_or_else(|_| json!([]));
    let seasons = serde_json::to_value(write.seasons.clone().unwrap_or_default())
        .unwrap_or_else(|_| json!([]));
    let watch_links = serde_json::to_value(write.watch_links.clone().unwrap_or_default())
        .unwrap_or_else(|_| json!([]));
    let ids = &write.ids;
    let imdb = ids.get("imdb").map(String::as_str);
    let tmdb = ids.get("tmdb").map(String::as_str);
    let tvdb = ids.get("tvdb").map(String::as_str);
    let mal = ids.get("mal").map(String::as_str);
    let anilist = ids.get("anilist").map(String::as_str);
    let anidb = ids.get("anidb").map(String::as_str);

    sqlx::query(
        r#"
        INSERT INTO titles
            (type, simkl_id, title, overview, poster_url, fanart_url,
             release_year, release_date, runtime_minutes, genres, rating,
             status, seasons, watch_links,
             imdb_id, tmdb_id, tvdb_id, mal_id, anilist_id, anidb_id,
             simkl_url, metadata_fetched_at)
        VALUES
            ($1, $2, $3, $4, $5, $6,
             $7, $8, $9, $10::jsonb, $11,
             $12, $13::jsonb, $14::jsonb,
             $15, $16, $17, $18, $19, $20,
             $21, $22)
        ON CONFLICT (type, simkl_id) DO UPDATE SET
            title = COALESCE(EXCLUDED.title, titles.title),
            overview = COALESCE(EXCLUDED.overview, titles.overview),
            poster_url = COALESCE(EXCLUDED.poster_url, titles.poster_url),
            fanart_url = COALESCE(EXCLUDED.fanart_url, titles.fanart_url),
            release_year = COALESCE(EXCLUDED.release_year, titles.release_year),
            release_date = COALESCE(EXCLUDED.release_date, titles.release_date),
            runtime_minutes = COALESCE(EXCLUDED.runtime_minutes, titles.runtime_minutes),
            genres = CASE
                WHEN jsonb_typeof(EXCLUDED.genres) = 'array'
                     AND jsonb_array_length(EXCLUDED.genres) > 0
                THEN EXCLUDED.genres
                ELSE titles.genres
            END,
            rating = COALESCE(EXCLUDED.rating, titles.rating),
            status = COALESCE(EXCLUDED.status, titles.status),
            seasons = CASE
                WHEN jsonb_typeof(EXCLUDED.seasons) = 'array'
                     AND jsonb_array_length(EXCLUDED.seasons) > 0
                THEN EXCLUDED.seasons
                ELSE titles.seasons
            END,
            watch_links = CASE
                WHEN jsonb_typeof(EXCLUDED.watch_links) = 'array'
                     AND jsonb_array_length(EXCLUDED.watch_links) > 0
                THEN EXCLUDED.watch_links
                ELSE titles.watch_links
            END,
            imdb_id = COALESCE(EXCLUDED.imdb_id, titles.imdb_id),
            tmdb_id = COALESCE(EXCLUDED.tmdb_id, titles.tmdb_id),
            tvdb_id = COALESCE(EXCLUDED.tvdb_id, titles.tvdb_id),
            mal_id = COALESCE(EXCLUDED.mal_id, titles.mal_id),
            anilist_id = COALESCE(EXCLUDED.anilist_id, titles.anilist_id),
            anidb_id = COALESCE(EXCLUDED.anidb_id, titles.anidb_id),
            simkl_url = COALESCE(EXCLUDED.simkl_url, titles.simkl_url),
            metadata_fetched_at = COALESCE(EXCLUDED.metadata_fetched_at, titles.metadata_fetched_at)
        "#,
    )
    .bind(&write.media_type)
    .bind(write.simkl_id)
    .bind(write.title.as_deref())
    .bind(write.overview.as_deref())
    .bind(write.poster_url.as_deref())
    .bind(write.fanart_url.as_deref())
    .bind(write.release_year)
    .bind(release_date)
    .bind(write.runtime_minutes)
    .bind(genres)
    .bind(write.rating)
    .bind(write.status.as_deref())
    .bind(seasons)
    .bind(watch_links)
    .bind(imdb)
    .bind(tmdb)
    .bind(tvdb)
    .bind(mal)
    .bind(anilist)
    .bind(anidb)
    .bind(write.simkl_url.as_deref())
    .bind(write.metadata_fetched_at)
    .execute(conn)
    .await?;
    Ok(())
}

fn parse_retry_after(headers: &header::HeaderMap) -> Option<u64> {
    headers
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .map(|seconds| seconds.max(1))
}

fn error_code_from_body(body: &str) -> Option<String> {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(error) = value.get("error").and_then(Value::as_str) {
            if !error.is_empty() {
                return Some(error.to_string());
            }
        }
    }
    let lower = body.to_ascii_lowercase();
    for marker in ["user_limit_exceeded", "app_limit_exceeded", "rate_limit"] {
        if lower.contains(marker) {
            return Some(marker.to_string());
        }
    }
    None
}

fn endpoint_label(path: &str) -> String {
    let mut segments: Vec<String> = Vec::new();
    for segment in path.trim_start_matches('/').split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment.chars().all(|ch| ch.is_ascii_digit()) {
            segments.push("{id}".to_string());
        } else {
            segments.push(segment.to_string());
        }
    }
    segments.join("/")
}

fn normalize_slug_segment(raw: &str, field: &str) -> Result<String, SimklError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(SimklError::InvalidInput(format!(
            "{field} must be a short slug"
        )));
    }
    Ok(trimmed)
}

fn normalize_year_segment(raw: &str) -> Result<String, SimklError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed == "all" {
        return Ok(trimmed);
    }
    let valid_year = |text: &str| text.len() == 4 && text.chars().all(|ch| ch.is_ascii_digit());
    if valid_year(&trimmed) {
        return Ok(trimmed);
    }
    if trimmed.len() == 5 && trimmed.ends_with('s') && valid_year(&trimmed[..4]) {
        return Ok(trimmed);
    }
    Err(SimklError::InvalidInput(
        "year must be all, a four-digit year, or a decade like 2010s".to_string(),
    ))
}

fn normalize_browse_sort(raw: Option<&str>) -> Result<&'static str, SimklError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok("popular-this-month");
    };
    match raw {
        "popular-this-month" => Ok("popular-this-month"),
        "popular-this-week" => Ok("popular-this-week"),
        "popular-all-time" => Ok("popular-all-time"),
        "top-rated" | "voted" => Ok("voted"),
        "newest" | "release-date" => Ok("release-date"),
        "rank" => Ok("rank"),
        "watched" => Ok("watched"),
        _ => Err(SimklError::InvalidInput(
            "unsupported browse sort".to_string(),
        )),
    }
}

fn normalize_airing_date(raw: &str) -> Result<String, SimklError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if matches!(trimmed.as_str(), "today" | "tomorrow") {
        return Ok(trimmed);
    }
    let parts: Vec<&str> = trimmed.split('-').collect();
    let valid = parts.len() == 3
        && parts[0].len() == 2
        && parts[1].len() == 2
        && parts[2].len() == 4
        && parts
            .iter()
            .all(|part| part.chars().all(|ch| ch.is_ascii_digit()));
    if valid {
        Ok(trimmed)
    } else {
        Err(SimklError::InvalidInput(
            "date must be today, tomorrow, or DD-MM-YYYY".to_string(),
        ))
    }
}
