use std::env;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub discord_token: String,
    pub atherium_engine_path: PathBuf,
    pub data_dir: PathBuf,
}

impl AppConfig {
    pub fn load() -> Result<Self, String> {
        let _ = dotenvy::dotenv();

        let discord_token = env::var("DISCORD_TOKEN")
            .map_err(|_| "DISCORD_TOKEN is not set in environment or .env".to_string())?;
        if discord_token.trim().is_empty() {
            return Err("DISCORD_TOKEN is empty".to_string());
        }

        let atherium_engine_path = PathBuf::from(
            env::var("ATHERIUM_ENGINE_PATH")
                .unwrap_or_else(|_| "./backend/fight_engine".to_string()),
        );
        let data_dir =
            PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string()));

        Ok(Self {
            discord_token,
            atherium_engine_path,
            data_dir,
        })
    }
}
