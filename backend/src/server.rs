use std::{fmt, future::IntoFuture, net::SocketAddr, time::Duration};

use sqlx::PgPool;
use tokio::net::TcpListener;

use crate::{
    config::{self, ConfigError, ServerMode},
    db::{self, BootstrapError},
    router::build_router,
    state::AppState,
};

#[derive(Debug)]
pub enum ServerError {
    Config(ConfigError),
    Database(sqlx::Error),
    Migration(sqlx::migrate::MigrateError),
    Bootstrap(BootstrapError),
    State(String),
    Bind(std::io::Error),
    Serve(std::io::Error),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "{error}"),
            Self::Database(error) => write!(f, "database connection failed: {error}"),
            Self::Migration(error) => write!(f, "database migrations failed: {error}"),
            Self::Bootstrap(error) => write!(f, "{error}"),
            Self::State(error) => write!(f, "server state initialization failed: {error}"),
            Self::Bind(error) => write!(f, "could not bind server listener: {error}"),
            Self::Serve(error) => write!(f, "server error: {error}"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<ConfigError> for ServerError {
    fn from(value: ConfigError) -> Self {
        Self::Config(value)
    }
}

fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stdout)
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .try_init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut stream) = signal(SignalKind::terminate()) {
            let _ = stream.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

async fn close_pool(pool: PgPool) {
    let _ = tokio::time::timeout(Duration::from_secs(5), pool.close()).await;
}

pub async fn serve(mode: ServerMode) -> Result<(), ServerError> {
    let config = config::load_config(mode).map_err(ServerError::Config)?;
    init_tracing();

    let pool = db::connect(&config.database)
        .await
        .map_err(ServerError::Database)?;
    if let Err(error) = db::migrate(&pool).await {
        close_pool(pool).await;
        return Err(ServerError::Migration(error));
    }

    if config.mode.is_full() {
        if let Err(error) = db::ensure_bootstrap_admin(&pool, &config).await {
            close_pool(pool).await;
            return Err(ServerError::Bootstrap(error));
        }
    }

    let state = match AppState::new(config, pool) {
        Ok(state) => state,
        Err(error) => return Err(ServerError::State(error)),
    };
    let app = build_router(state.clone());

    let listener = TcpListener::bind((state.config.server_host.as_str(), state.config.server_port))
        .await
        .map_err(ServerError::Bind)?;
    let actual_addr = listener.local_addr().map_err(ServerError::Bind)?;
    let cleanup_handle = crate::extapi::idempotency::spawn_cleanup_worker(state.pool.clone());
    let auto_sync_handle = if state.config.mode.is_full() {
        Some(crate::provider_catalog::spawn_auto_sync_worker(
            state.pool.clone(),
            state.config.provider_data_url.clone(),
        ))
    } else {
        None
    };

    let public_api = if state.config.public_api_enabled {
        "enabled"
    } else {
        "disabled"
    };
    let simkl = if state.config.simkl.is_some() {
        "enabled"
    } else {
        "disabled"
    };
    println!(
        "INFO tosmerl_server: version={} mode={} listen=http://{} public_api={} frontend={} simkl={}",
        env!("CARGO_PKG_VERSION"),
        state.config.mode.as_str(),
        actual_addr,
        public_api,
        state.config.frontend_kind(),
        simkl
    );

    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = shutdown_rx.changed().await;
    })
    .into_future();
    tokio::pin!(server);

    let serve_result = tokio::select! {
        result = &mut server => Some(result),
        _ = shutdown_signal() => {
            let _ = shutdown_tx.send(true);
            match tokio::time::timeout(Duration::from_secs(15), &mut server).await {
                Ok(result) => Some(result),
                Err(_) => {
                    tracing::warn!("graceful shutdown timed out after 15 seconds");
                    None
                }
            }
        }
    };

    cleanup_handle.abort();
    let _ = cleanup_handle.await;
    if let Some(handle) = auto_sync_handle {
        handle.abort();
        let _ = handle.await;
    }
    close_pool(state.pool.clone()).await;
    if let Some(Err(error)) = serve_result {
        return Err(ServerError::Serve(error));
    }
    Ok(())
}

pub async fn run_server(mode: ServerMode) -> i32 {
    match serve(mode).await {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}
