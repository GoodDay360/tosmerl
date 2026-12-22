use std::fmt;

use clap::{Parser, Subcommand};

use crate::{
    accounts::{self, AccountsError},
    audit::cli_actor_label,
    config::{self, ConfigError, ServerMode},
    db,
    time::format_timestamp,
};

use self::{openapi::print_document, prompt::prompt_new_user_password};

pub mod openapi;
pub mod prompt;

#[derive(Parser, Debug)]
#[command(
    name = "tosmerl-server",
    version,
    about = "TosMerl backend server",
    long_about = "TosMerl backend server with full and sync-only modes.\n\nModes: full (default) and sync-only. --mode overrides SERVER_MODE; SERVER_MODE overrides the default full.",
    after_help = "Modes: full, sync-only\n--mode <MODE> takes precedence over SERVER_MODE; default is full.\nManagement commands work in both modes and run embedded migrations first."
)]
pub struct Cli {
    /// Server mode: full or sync-only (overrides SERVER_MODE; default full)
    #[arg(long, global = true, value_name = "MODE")]
    pub mode: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Manage users
    User {
        #[command(subcommand)]
        command: UserCommand,
    },
    /// Enable or disable external API access for a user
    #[command(name = "api-access")]
    ApiAccess {
        #[command(subcommand)]
        command: ApiAccessCommand,
    },
    /// Manage API tokens
    Token {
        #[command(subcommand)]
        command: TokenCommand,
    },
    /// Print the OpenAPI 3.1 document (no database or config access)
    Openapi,
}

#[derive(Subcommand, Debug)]
pub enum UserCommand {
    /// Create a passwordless user or set an initial password interactively
    Create { username: String },
    /// List users
    List,
    /// Disable a user and revoke their sessions
    Disable { username: String },
}

#[derive(Subcommand, Debug)]
pub enum ApiAccessCommand {
    /// Enable external API access for a user
    Enable { username: String },
    /// Disable external API access for a user
    Disable { username: String },
}

#[derive(Subcommand, Debug)]
pub enum TokenCommand {
    /// Create an API token (shown exactly once)
    Create {
        username: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        scopes: Option<String>,
        #[arg(long, value_name = "30|90|365", value_parser = ["30", "90", "365"])]
        expires: String,
    },
    /// List API tokens for a user
    List { username: String },
    /// Revoke an API token by id
    Revoke {
        #[arg(value_name = "TOKEN_ID")]
        token_id: String,
    },
}

#[derive(Debug)]
pub enum ManagementError {
    Accounts(AccountsError),
    Prompt(prompt::PromptError),
    Config(ConfigError),
    Database(sqlx::Error),
    Migration(sqlx::migrate::MigrateError),
    Usage(String),
}

impl fmt::Display for ManagementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Accounts(error) => write!(f, "{error}"),
            Self::Prompt(error) => write!(f, "{error}"),
            Self::Config(error) => write!(f, "{error}"),
            Self::Database(error) => write!(f, "database error: {error}"),
            Self::Migration(error) => write!(f, "database migration failed: {error}"),
            Self::Usage(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ManagementError {}

impl From<AccountsError> for ManagementError {
    fn from(value: AccountsError) -> Self {
        Self::Accounts(value)
    }
}

impl From<prompt::PromptError> for ManagementError {
    fn from(value: prompt::PromptError) -> Self {
        Self::Prompt(value)
    }
}

impl From<ConfigError> for ManagementError {
    fn from(value: ConfigError) -> Self {
        Self::Config(value)
    }
}

impl From<sqlx::Error> for ManagementError {
    fn from(value: sqlx::Error) -> Self {
        Self::Database(value)
    }
}

impl From<sqlx::migrate::MigrateError> for ManagementError {
    fn from(value: sqlx::migrate::MigrateError) -> Self {
        Self::Migration(value)
    }
}

pub fn print_openapi() {
    print_document();
}

pub async fn run_management(command: Command, mode: ServerMode) -> i32 {
    if matches!(command, Command::Openapi) {
        print_openapi();
        return 0;
    }

    match run_management_inner(command, mode).await {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}

async fn run_management_inner(command: Command, mode: ServerMode) -> Result<(), ManagementError> {
    let management = config::load_management_config(mode)?;
    let pool = db::connect(&management.database)
        .await
        .map_err(ManagementError::Database)?;
    if let Err(error) = db::migrate(&pool).await {
        let _ = pool.close().await;
        return Err(ManagementError::Migration(error));
    }

    let actor_label = cli_actor_label();
    let result = match command {
        Command::Openapi => Ok(()),
        Command::User { command } => match command {
            UserCommand::Create { username } => {
                let password = prompt_new_user_password()?;
                let created =
                    accounts::create_user(&pool, &actor_label, &username, password.as_deref())
                        .await?;
                println!("id={}", created.id);
                println!("username={}", created.username);
                println!("password_set={}", created.password_set);
                Ok(())
            }
            UserCommand::List => {
                let rows = accounts::list_users(&pool, &actor_label).await?;
                println!("id\tusername\trole\tactive\tdisabled_at\tpassword_set\tapi_access\tcreated_at\tlast_login_at");
                for row in rows {
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        row.id,
                        row.username,
                        row.role,
                        row.disabled_at.is_none(),
                        row.disabled_at
                            .map(format_timestamp)
                            .unwrap_or_else(|| "-".to_string()),
                        row.password_set,
                        row.api_access_enabled,
                        format_timestamp(row.created_at),
                        row.last_login_at
                            .map(format_timestamp)
                            .unwrap_or_else(|| "-".to_string()),
                    );
                }
                Ok(())
            }
            UserCommand::Disable { username } => {
                accounts::disable_user(&pool, &actor_label, &username).await?;
                println!("disabled username={username}");
                Ok(())
            }
        },
        Command::ApiAccess { command } => {
            let (username, enabled) = match command {
                ApiAccessCommand::Enable { username } => (username, true),
                ApiAccessCommand::Disable { username } => (username, false),
            };
            accounts::set_api_access(&pool, &actor_label, &username, enabled).await?;
            println!(
                "{} api_access username={}",
                if enabled { "enabled" } else { "disabled" },
                username
            );
            Ok(())
        }
        Command::Token { command } => match command {
            TokenCommand::Create {
                username,
                name,
                scopes,
                expires,
            } => {
                let expires_days: u16 = expires.parse().map_err(|_| {
                    ManagementError::Usage("--expires must be 30, 90, or 365".to_string())
                })?;
                let created = accounts::create_token(
                    &pool,
                    &actor_label,
                    &username,
                    &name,
                    scopes.as_deref(),
                    expires_days,
                    management.public_api_enabled,
                )
                .await?;
                println!("id={}", created.meta.id);
                println!("name={}", created.meta.name);
                println!("prefix={}", created.meta.prefix);
                println!("scopes={}", created.meta.scopes.join(","));
                println!("expires_at={}", format_timestamp(created.meta.expires_at));
                println!("token={}", created.token);
                println!(
                    "warning: This token is shown once. Store it now; it cannot be recovered."
                );
                Ok(())
            }
            TokenCommand::List { username } => {
                let tokens = accounts::list_tokens(&pool, &actor_label, &username).await?;
                println!("id\tname\tprefix\tscopes\tcreated_at\texpires_at\tlast_used_at\tstatus\trequest_count");
                for token in tokens {
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        token.id,
                        token.name,
                        token.prefix,
                        token.scopes.join(","),
                        format_timestamp(token.created_at),
                        format_timestamp(token.expires_at),
                        token
                            .last_used_at
                            .map(format_timestamp)
                            .unwrap_or_else(|| "-".to_string()),
                        token.status,
                        token.request_count,
                    );
                }
                Ok(())
            }
            TokenCommand::Revoke { token_id } => {
                accounts::revoke_token(&pool, &actor_label, &token_id).await?;
                println!("revoked token_id={token_id}");
                Ok(())
            }
        },
    };

    let _ = pool.close().await;
    result
}
