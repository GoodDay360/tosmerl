use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::{
    config::Config, crypto::hash_password, rate_limit::LoginRateLimiter, simkl::SimklService,
};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub pool: PgPool,
    pub started_at: DateTime<Utc>,
    pub login_limiter: Option<Arc<LoginRateLimiter>>,
    pub dummy_password_hash: Arc<String>,
    pub simkl: Option<Arc<SimklService>>,
    pub login_backdrop_cache: Arc<Mutex<Option<(Instant, Vec<(String, String)>)>>>,
}

impl AppState {
    pub fn new(config: Config, pool: PgPool) -> Result<Self, String> {
        let login_limiter = config
            .login_limits
            .map(|limits| Arc::new(LoginRateLimiter::new(limits)));
        let dummy_password_hash = if config.mode.is_full() {
            Arc::new(
                hash_password("tosmerl-dummy-password-not-a-login")
                    .map_err(|error| format!("could not initialize password hasher: {error}"))?,
            )
        } else {
            Arc::new(String::new())
        };
        let simkl = match &config.simkl {
            Some(simkl_config) => Some(
                SimklService::new(pool.clone(), simkl_config.clone())
                    .map_err(|error| format!("could not initialize Simkl client: {error}"))?,
            ),
            None => None,
        };
        Ok(Self {
            config: Arc::new(config),
            pool,
            started_at: Utc::now(),
            login_limiter,
            dummy_password_hash,
            simkl,
            login_backdrop_cache: Arc::new(Mutex::new(None)),
        })
    }
}
