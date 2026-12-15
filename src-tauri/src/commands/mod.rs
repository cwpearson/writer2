pub mod ai;
pub mod chat;
pub mod data;
pub mod media;
pub mod scenes;
pub mod settings;
pub mod snapshots;
pub mod stories;

use crate::state::AppState;

pub use crate::store::stories::require_active_story;

pub fn require_ai(state: &AppState) -> Result<(), String> {
    if state.ai_enabled() {
        Ok(())
    } else {
        Err("not found".into())
    }
}
