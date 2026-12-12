use std::fs;
use std::path::{Path, PathBuf};

use crate::models::Settings;

pub struct Paths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub media_dir: PathBuf,
    pub config_path: PathBuf,
}

impl Paths {
    pub fn resolve(app_data_dir: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&app_data_dir)?;
        let media_dir = app_data_dir.join("media");
        fs::create_dir_all(&media_dir)?;
        Ok(Self {
            db_path: app_data_dir.join("writer.db"),
            config_path: app_data_dir.join("config.json"),
            data_dir: app_data_dir,
            media_dir,
        })
    }
}

pub fn load_settings(path: &Path) -> Settings {
    let mut settings = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Settings>(&raw).ok())
        .unwrap_or_default();
    apply_env(&mut settings);
    settings
}

fn apply_env(settings: &mut Settings) {
    if let Ok(value) = std::env::var("OPENROUTER_API_KEY") {
        if !value.trim().is_empty() {
            settings.openrouter_api_key = value;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_MODEL") {
        if !value.trim().is_empty() {
            settings.openrouter_model = value;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_WHATS_NEXT_MODEL") {
        if !value.trim().is_empty() {
            settings.whats_next_model = value;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_CHAT_MODEL") {
        if !value.trim().is_empty() {
            settings.chat_model = value;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_REASONING_EFFORT") {
        if !value.trim().is_empty() {
            settings.reasoning_effort = value;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_DATA_COLLECTION") {
        if !value.trim().is_empty() {
            settings.data_collection = value;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_ZDR") {
        if let Ok(parsed) = value.parse::<bool>() {
            settings.zdr = parsed;
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_MAX_TURNS") {
        if let Ok(parsed) = value.parse::<i64>() {
            if parsed > 0 {
                settings.max_turns = parsed;
            }
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_CHAT_MAX_TURNS") {
        if let Ok(parsed) = value.parse::<i64>() {
            if parsed > 0 {
                settings.chat_max_turns = parsed;
            }
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_TURNS_PER_SCENE") {
        if let Ok(parsed) = value.parse::<i64>() {
            if parsed > 0 {
                settings.turns_per_scene = parsed;
            }
        }
    }
    if let Ok(value) = std::env::var("WRITER_AI_TIMEOUT_SECONDS") {
        if let Ok(parsed) = value.parse::<i64>() {
            if parsed > 0 {
                settings.request_timeout_seconds = parsed;
            }
        }
    }
}

pub fn save_settings(path: &Path, settings: &Settings) -> std::io::Result<()> {
    let encoded = serde_json::to_vec_pretty(settings)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, encoded)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(tmp, path)
}
