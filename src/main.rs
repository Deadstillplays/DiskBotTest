mod ai_translator;
mod atherium_bridge;
mod bot;
mod config;
mod store;

use std::sync::Arc;

use reqwest::Client as HttpClient;
use serenity::all::{Client, GatewayIntents};
use tracing::error;
use tracing_subscriber::EnvFilter;

use crate::bot::Handler;
use crate::config::AppConfig;
use crate::store::BotState;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = match AppConfig::load() {
        Ok(c) => c,
        Err(e) => {
            error!("Configuration error: {}", e);
            std::process::exit(1);
        }
    };

    if !cfg.atherium_engine_path.exists() {
        error!(
            "Atherium backend binary not found at {:?}. Run ./build.sh first!",
            cfg.atherium_engine_path
        );
        std::process::exit(1);
    }

    let state = Arc::new(BotState::new(cfg.data_dir.clone()));
    let http = HttpClient::new();

    let intents = GatewayIntents::GUILDS;
    let handler = Handler {
        config: cfg.clone(),
        state,
        http,
    };

    let mut client = Client::builder(&cfg.discord_token, intents)
        .event_handler(handler)
        .await
        .expect("Failed to create Discord client");

    if let Err(e) = client.start().await {
        error!("Discord client error: {:?}", e);
    }
}
