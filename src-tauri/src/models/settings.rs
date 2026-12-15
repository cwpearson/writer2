use serde::{Deserialize, Serialize};

use super::constants::{
    DEFAULT_CHAT_MODEL, DEFAULT_DATA_COLLECTION, DEFAULT_OPENROUTER_MODEL,
    DEFAULT_REASONING_EFFORT, DEFAULT_WHATS_NEXT_MODEL,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub openrouter_api_key: String,
    pub openrouter_model: String,
    pub whats_next_model: String,
    pub chat_model: String,
    pub reasoning_effort: String,
    pub data_collection: String,
    pub zdr: bool,
    pub max_turns: i64,
    pub chat_max_turns: i64,
    pub turns_per_scene: i64,
    pub request_timeout_seconds: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            openrouter_api_key: String::new(),
            openrouter_model: DEFAULT_OPENROUTER_MODEL.into(),
            whats_next_model: DEFAULT_WHATS_NEXT_MODEL.into(),
            chat_model: DEFAULT_CHAT_MODEL.into(),
            reasoning_effort: DEFAULT_REASONING_EFFORT.into(),
            data_collection: DEFAULT_DATA_COLLECTION.into(),
            zdr: true,
            max_turns: 16,
            chat_max_turns: 16,
            turns_per_scene: 20,
            request_timeout_seconds: 300,
        }
    }
}

impl Settings {
    pub fn ai_enabled(&self) -> bool {
        !self.openrouter_api_key.trim().is_empty()
    }
}
