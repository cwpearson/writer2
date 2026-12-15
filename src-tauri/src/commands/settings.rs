use tauri::State;

use crate::models::{
    Bootstrap, DEFAULT_CHAT_MODEL, DEFAULT_DATA_COLLECTION, DEFAULT_OPENROUTER_MODEL,
    DEFAULT_REASONING_EFFORT, DEFAULT_WHATS_NEXT_MODEL, Settings,
};
use crate::state::AppState;

#[tauri::command]
pub fn get_bootstrap(state: State<'_, AppState>) -> Bootstrap {
    Bootstrap {
        ai_enabled: state.ai_enabled(),
        version: crate::version::display(),
        data_dir: state.paths.data_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<Settings, String> {
    if settings.max_turns < 1 {
        return Err("Max turns must be a positive integer".into());
    }
    if settings.chat_max_turns < 1 {
        return Err("Chat max turns must be a positive integer".into());
    }
    if settings.turns_per_scene < 1 {
        return Err("Turns per scene must be a positive integer".into());
    }
    if settings.request_timeout_seconds < 1 {
        return Err("Request timeout must be a positive integer".into());
    }
    let mut next = settings;
    next.openrouter_api_key = next.openrouter_api_key.trim().to_string();
    next.openrouter_model = default_if_empty(&next.openrouter_model, DEFAULT_OPENROUTER_MODEL);
    next.whats_next_model = default_if_empty(&next.whats_next_model, DEFAULT_WHATS_NEXT_MODEL);
    next.chat_model = default_if_empty(&next.chat_model, DEFAULT_CHAT_MODEL);
    next.reasoning_effort = default_if_empty(&next.reasoning_effort, DEFAULT_REASONING_EFFORT);
    next.data_collection = default_if_empty(&next.data_collection, DEFAULT_DATA_COLLECTION);
    state.save_settings(next.clone())?;
    Ok(next)
}

fn default_if_empty(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

#[tauri::command]
pub fn reveal_data_folder(state: State<'_, AppState>) -> Result<(), String> {
    let path = state.paths.data_dir.to_string_lossy().to_string();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(&path).spawn();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(&path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(&path).spawn();
    result.map(|_| ()).map_err(|err| err.to_string())
}
