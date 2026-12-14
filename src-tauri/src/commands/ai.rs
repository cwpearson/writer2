use rusqlite::{Connection, OptionalExtension, params};
use tauri::State;

use crate::db;
use crate::delta::{delta_text, first_n, scene_label};
use crate::models::*;
use crate::runs::{RunRegistry, WORKFLOW_CHARACTERS, WORKFLOW_PLOT, WORKFLOW_WHATS_NEXT};
use crate::state::AppState;
use crate::status::{active_scenes, load_story, scene_summary_status};

fn require_ai(state: &AppState) -> Result<(), String> {
    if state.ai_enabled() {
        Ok(())
    } else {
        Err("not found".into())
    }
}

#[tauri::command]
pub fn get_characters_page(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<CharactersPage, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let (characters, first_scene_id) = crate::characters::characters_page_view(&conn, story_id)?;
    let last_run = state.runs.latest(story_id, WORKFLOW_CHARACTERS);
    Ok(CharactersPage {
        story,
        first_scene_id,
        characters,
        last_run,
    })
}

#[tauri::command]
pub fn get_plot_page(state: State<'_, AppState>, story_id: i64) -> Result<PlotPage, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let scenes = active_scenes(&conn, story_id).map_err(|err| err.to_string())?;
    let mut summaries = std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, story_id, scene_id, summary, scene_version, created_at, updated_at
                 FROM scene_summaries WHERE story_id=?1",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([story_id], |row| {
                Ok(SceneSummary {
                    id: row.get(0)?,
                    story_id: row.get(1)?,
                    scene_id: row.get(2)?,
                    summary: row.get(3)?,
                    scene_version: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|err| err.to_string())?;
        for row in rows.filter_map(Result::ok) {
            summaries.insert(row.scene_id, row);
        }
    }
    let first_scene_id = scenes.first().map(|scene| scene.id).unwrap_or(0);
    let mut views = Vec::new();
    for (index, scene) in scenes.iter().enumerate() {
        let summary = summaries.get(&scene.id);
        views.push(PlotSceneView {
            index: index as i64 + 1,
            scene_id: scene.id,
            label: scene_label(scene),
            url: format!("#/stories/{}/scene/{}", story_id, scene.id),
            status: scene_summary_status(scene, summary),
            summary: summary.map(|row| row.summary.clone()).unwrap_or_default(),
        });
    }
    let last_run = state.runs.latest(story_id, WORKFLOW_PLOT);
    Ok(PlotPage {
        story,
        first_scene_id,
        scenes: views,
        last_run,
    })
}

#[tauri::command]
pub fn get_whatsnext_page(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<WhatsNextPage, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let first_scene_id = active_scenes(&conn, story_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .next()
        .map(|scene| scene.id)
        .unwrap_or(0);
    let (prompt, response) = conn
        .query_row(
            "SELECT prompt, response FROM whats_next_states WHERE story_id=?1",
            [story_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|err| err.to_string())?
        .unwrap_or_default();
    Ok(WhatsNextPage {
        story,
        first_scene_id,
        prompt,
        response,
    })
}

#[tauri::command]
pub fn get_run(state: State<'_, AppState>, story_id: i64, run_id: String) -> Result<Run, String> {
    state
        .runs
        .get(&run_id)
        .filter(|run| run.story_id == story_id)
        .ok_or_else(|| "not found".into())
}

#[tauri::command]
pub fn start_characters_run(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    {
        let conn = state.db.lock().unwrap();
        let story = load_story(&conn, story_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        if story.trashed {
            return Err("not found".into());
        }
    }
    let run = crate::ai::launch_characters(state.inner(), story_id);
    Ok(StartRunResponse { run_id: run.id })
}

#[tauri::command]
pub fn start_plot_run(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    {
        let conn = state.db.lock().unwrap();
        let story = load_story(&conn, story_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        if story.trashed {
            return Err("not found".into());
        }
    }
    let run = crate::ai::launch_plot(state.inner(), story_id);
    Ok(StartRunResponse { run_id: run.id })
}

#[tauri::command]
pub fn start_whatsnext_run(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    {
        let conn = state.db.lock().unwrap();
        let story = load_story(&conn, story_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        if story.trashed {
            return Err("not found".into());
        }
    }
    let run = crate::ai::launch_whatsnext(state.inner(), story_id);
    Ok(StartRunResponse { run_id: run.id })
}

// Re-export helpers used by the AI module.
pub(crate) use self::internal::{chat_messages, load_chat};

mod internal {
    use super::*;

    pub fn load_chat(conn: &Connection, story_id: i64, chat_id: i64) -> Result<Chat, String> {
        conn.query_row(
            "SELECT id, story_id, title, created_at, updated_at FROM chats WHERE id=?1 AND story_id=?2",
            params![chat_id, story_id],
            |row| {
                Ok(Chat {
                    id: row.get(0)?,
                    story_id: row.get(1)?,
                    title: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())
    }

    pub fn chat_messages(conn: &Connection, chat_id: i64) -> Result<Vec<ChatMessage>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, chat_id, position, role, content, trace, created_at
                 FROM chat_messages WHERE chat_id=?1 ORDER BY position, id",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([chat_id], |row| {
                Ok(ChatMessage {
                    id: row.get(0)?,
                    chat_id: row.get(1)?,
                    position: row.get(2)?,
                    role: row.get(3)?,
                    content: row.get(4)?,
                    trace: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })
            .map_err(|err| err.to_string())?;
        Ok(rows.filter_map(Result::ok).collect())
    }
}

pub(crate) fn trace_for_message(row: &ChatMessage) -> Vec<TraceEntry> {
    if row.trace.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str(&row.trace).unwrap_or_default()
}

pub(crate) fn chat_message_view(row: ChatMessage) -> ChatMessageView {
    let trace = trace_for_message(&row);
    ChatMessageView {
        id: row.id,
        role: row.role,
        content: row.content,
        trace,
    }
}

// Keep the unused imports that are part of the public module surface.
#[allow(dead_code)]
fn _keep(conn: &Connection, story: &Story, story_id: i64) {
    let _ = db::now();
    let _: Option<Chat> = None;
    let _ = first_n(&story.title, 10) + &delta_text(&story.title);
    let _: Option<RunRegistry> = None;
    let _ = WORKFLOW_WHATS_NEXT;
    let _ = Run {
        id: String::new(),
        story_id,
        chat_id: None,
        workflow: String::new(),
        status: String::new(),
        log: Vec::new(),
        content: String::new(),
        summary: String::new(),
        error: String::new(),
        started_at: String::new(),
        finished_at: None,
    };
    let _ = load_story(conn, story_id);
}
