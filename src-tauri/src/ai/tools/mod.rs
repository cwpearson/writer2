use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::models::Scene;
use crate::state::AppState;
use crate::store::scenes::{SCENE_COLUMNS, row_to_scene};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub mod character;
pub mod chat;
pub mod plot;
pub mod story;

use super::protocol::{ToolDef, ToolSchema};

/// Binds every tool handler to a single story. The AI harness can only read and
/// write within `story_id`, and never learns about trashed scenes.
pub struct ToolCtx {
    pub db: Arc<Mutex<Connection>>,
    pub media_dir: Arc<PathBuf>,
    pub story_id: i64,
    pub since: Option<DateTime<Utc>>,
    pub snapshotted: bool,
}

impl ToolCtx {
    pub fn from_state(state: &AppState, story_id: i64, since: Option<DateTime<Utc>>) -> Self {
        Self {
            db: state.db.clone(),
            media_dir: Arc::new(state.paths.media_dir.clone()),
            story_id,
            since,
            snapshotted: false,
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap()
    }

    #[cfg(test)]
    pub fn test_ctx() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        Self {
            db: Arc::new(Mutex::new(conn)),
            media_dir: Arc::new(std::env::temp_dir().join("writer2-ai-tests")),
            story_id: 1,
            since: None,
            snapshotted: false,
        }
    }
}

pub type ToolHandler = fn(&mut ToolCtx, &str) -> Result<Value, String>;

#[derive(Clone)]
pub struct Tool {
    pub def: ToolDef,
    pub run: ToolHandler,
}

pub fn make_tool(name: &str, description: &str, parameters: Value, handler: ToolHandler) -> Tool {
    Tool {
        def: ToolDef {
            kind: "function".into(),
            function: ToolSchema {
                name: name.to_string(),
                description: description.to_string(),
                parameters,
            },
        },
        run: handler,
    }
}

pub fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
}

pub fn decode_args<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    serde_json::from_str(raw).map_err(|err| format!("invalid arguments: {err}"))
}

/// Parses an RFC3339 timestamp stored in the database.
pub fn parse_time(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

/// Loads an active (not trashed) scene that belongs to the tool context's story.
pub fn load_active_scene(conn: &Connection, story_id: i64, scene_id: i64) -> Result<Scene, String> {
    conn.query_row(
        &format!(
            "SELECT {SCENE_COLUMNS} FROM scenes WHERE id=?1 AND story_id=?2 AND trashed=0 LIMIT 1"
        ),
        (scene_id, story_id),
        row_to_scene,
    )
    .optional()
    .map_err(|err| err.to_string())?
    .ok_or_else(|| format!("scene {scene_id} is not available"))
}

// --- tool sets -------------------------------------------------------------

/// Story reading, read-only character tools and scene-summary tools.
pub fn plot_harness_tools() -> Vec<Tool> {
    let mut tools = story::story_tools();
    tools.extend(character::character_read_tools());
    tools.extend(plot::plot_read_tools());
    tools.extend(plot::plot_write_tools());
    tools
}

/// Story reading and the full read/write character tool set.
pub fn character_harness_tools() -> Vec<Tool> {
    let mut tools = story::story_tools();
    tools.extend(character::character_read_tools());
    tools.extend(character::character_write_tools());
    tools
}

/// Story reading, read-only character/plot tools, and the scene editor.
pub fn chat_tools() -> Vec<Tool> {
    let mut tools = story::story_tools();
    tools.extend(character::character_read_tools());
    tools.extend(plot::plot_read_tools());
    tools.push(chat::edit_scene_tool());
    tools
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn names(tools: &[Tool]) -> HashSet<String> {
        tools
            .iter()
            .map(|tool| tool.def.function.name.clone())
            .collect()
    }

    #[test]
    fn plot_harness_is_read_only_for_characters() {
        let names = names(&plot_harness_tools());
        for want in [
            "story_overview",
            "read_scene",
            "list_characters",
            "read_character",
            "read_claim",
            "list_plot_summaries",
            "read_plot_summary",
            "save_scene_summary",
        ] {
            assert!(names.contains(want), "missing {want}");
        }
        for forbidden in [
            "create_character",
            "rename_character",
            "remove_character",
            "merge_characters",
            "add_character_claim",
            "edit_character_claim",
            "set_character_field",
            "revalidate_claim",
        ] {
            assert!(!names.contains(forbidden), "unexpected {forbidden}");
        }
    }

    #[test]
    fn chat_exposes_only_the_scene_editor_for_writes() {
        let names = names(&chat_tools());
        assert!(names.contains("edit_scene"));
        assert!(!names.contains("save_scene_summary"));
        assert!(!names.contains("create_character"));
    }
}
