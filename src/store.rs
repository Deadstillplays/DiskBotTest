use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tokio::sync::RwLock;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserAiConfig {
    pub host: String,
    pub token: String,
}

#[derive(Clone, Debug)]
pub struct FightSession {
    #[allow(dead_code)]
    pub channel_id: u64,
    pub challenger_id: u64,
    pub opponent_id: u64,
    pub ai_owner_id: u64,
    pub challenger_hp_milli: i64,
    pub opponent_hp_milli: i64,
    pub turn: u32,
    pub current_turn_user_id: u64,
    pub history: Vec<String>,
}

impl FightSession {
    pub fn new(channel_id: u64, challenger_id: u64, opponent_id: u64) -> Self {
        Self {
            channel_id,
            challenger_id,
            opponent_id,
            ai_owner_id: challenger_id,
            challenger_hp_milli: 100_000,
            opponent_hp_milli: 100_000,
            turn: 1,
            current_turn_user_id: challenger_id,
            history: Vec::new(),
        }
    }

    pub fn defender_id(&self) -> u64 {
        if self.current_turn_user_id == self.challenger_id {
            self.opponent_id
        } else {
            self.challenger_id
        }
    }

    pub fn attacker_hp_milli(&self) -> i64 {
        if self.current_turn_user_id == self.challenger_id {
            self.challenger_hp_milli
        } else {
            self.opponent_hp_milli
        }
    }

    pub fn defender_hp_milli(&self) -> i64 {
        if self.current_turn_user_id == self.challenger_id {
            self.opponent_hp_milli
        } else {
            self.challenger_hp_milli
        }
    }
}

pub struct BotState {
    tokens_path: PathBuf,
    pub user_tokens: RwLock<HashMap<u64, UserAiConfig>>,
    pub fights: RwLock<HashMap<u64, FightSession>>,
}

impl BotState {
    pub fn new(data_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&data_dir);
        let tokens_path = data_dir.join("user_tokens.json");
        let loaded = fs::read_to_string(&tokens_path)
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<u64, UserAiConfig>>(&s).ok())
            .unwrap_or_default();

        Self {
            tokens_path,
            user_tokens: RwLock::new(loaded),
            fights: RwLock::new(HashMap::new()),
        }
    }

    pub async fn set_user_token(&self, user_id: u64, host: String, token: String) -> Result<(), String> {
        let mut map = self.user_tokens.write().await;
        map.insert(
            user_id,
            UserAiConfig {
                host: host.trim().to_lowercase(),
                token: token.trim().to_string(),
            },
        );
        let json = serde_json::to_string_pretty(&*map).map_err(|e| e.to_string())?;
        fs::write(&self.tokens_path, json).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn get_user_token(&self, user_id: u64) -> Option<UserAiConfig> {
        let map = self.user_tokens.read().await;
        map.get(&user_id).cloned()
    }
}
