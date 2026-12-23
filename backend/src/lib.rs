pub mod accounts;
pub mod admin;
pub mod audit;
pub mod auth;
pub mod cli;
pub mod client_ip;
pub mod config;
pub mod crypto;
pub mod db;
pub mod error;
pub mod extapi;
pub mod middleware;
pub mod models;
pub mod openapi;
pub mod provider_catalog;
pub mod provider_origins;
pub mod providers;
pub mod rate_limit;
pub mod router;
pub mod routes;
pub mod server;
pub mod services;
pub mod simkl;
pub mod state;
pub mod static_files;
pub mod time;

use clap::Parser;

use crate::cli::{Cli, Command};

pub async fn run() -> i32 {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = match error.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => 0,
                _ => 2,
            };
            let _ = error.print();
            return code;
        }
    };

    // openapi is intentionally offline: no dotenv, no config, no database.
    if matches!(cli.command, Some(Command::Openapi)) {
        cli::print_openapi();
        return 0;
    }

    if let Err(error) = config::load_dotenv() {
        eprintln!("error: {error}");
        return 1;
    }

    let mode = match config::resolve_mode(cli.mode.as_deref()) {
        Ok(mode) => mode,
        Err(error) => {
            eprintln!("error: {error}");
            return 2;
        }
    };

    match cli.command {
        None => server::run_server(mode).await,
        Some(command) => cli::run_management(command, mode).await,
    }
}
