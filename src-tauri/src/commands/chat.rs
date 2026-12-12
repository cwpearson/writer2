use rusqlite::params;
use tauri::State;

use crate::commands::ai::{chat_message_view, chat_messages, load_chat, trace_for_message};
use crate::db;
use crate::models::*;
use crate::runs::WORKFLOW_CHAT;
use crate::state::AppState;
use crate::status::{active_scenes, load_story};

fn require_ai(state: &AppState) -> Result<(), String> {
    if state.ai_enabled() {
        Ok(())
    } else {
        Err("not found".into())
    }
}

#[tauri::command]
pub fn get_chat_page(
    state: State<'_, AppState>,
    story_id: i64,
    chat_id: Option<i64>,
) -> Result<ChatPage, String> {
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

    let mut stmt = conn
        .prepare(
            "SELECT id, story_id, title, created_at, updated_at FROM chats
             WHERE story_id=?1 ORDER BY updated_at DESC, id DESC",
        )
        .map_err(|err| err.to_string())?;
    let chats: Vec<Chat> = stmt
        .query_map([story_id], |row| {
            Ok(Chat {
                id: row.get(0)?,
                story_id: row.get(1)?,
                title: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    let selected = if let Some(id) = chat_id {
        Some(
            chats
                .iter()
                .find(|chat| chat.id == id)
                .cloned()
                .ok_or_else(|| "not found".to_string())?,
        )
    } else {
        chats.first().cloned()
    };

    let sidebar = chats
        .iter()
        .map(|chat| ChatSidebarItem {
            id: chat.id,
            title: if chat.title.trim().is_empty() {
                "New chat".into()
            } else {
                chat.title.clone()
            },
            active: selected.as_ref().map(|item| item.id) == Some(chat.id),
        })
        .collect();

    let mut messages = Vec::new();
    let mut run_id = None;
    if let Some(chat) = &selected {
        messages = chat_messages(&conn, chat.id)?
            .into_iter()
            .map(chat_message_view)
            .collect();
        if let Some(run) = state.runs.latest_for_chat(chat.id) {
            if run.status == crate::runs::RUN_QUEUED || run.status == crate::runs::RUN_RUNNING {
                run_id = Some(run.id);
            }
        }
    }

    Ok(ChatPage {
        story,
        first_scene_id,
        chats: sidebar,
        chat_id: selected.map(|chat| chat.id),
        messages,
        run_id,
    })
}

#[tauri::command]
pub fn get_chat_transcript(
    state: State<'_, AppState>,
    story_id: i64,
    chat_id: i64,
) -> Result<ChatTranscript, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let chat = load_chat(&conn, story_id, chat_id)?;
    let messages = chat_messages(&conn, chat_id)?
        .into_iter()
        .map(chat_message_view)
        .collect();
    Ok(ChatTranscript {
        id: chat.id,
        title: if chat.title.trim().is_empty() {
            "New chat".into()
        } else {
            chat.title
        },
        messages,
    })
}

#[tauri::command]
pub fn create_chat(state: State<'_, AppState>, story_id: i64) -> Result<i64, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let now = db::now();
    conn.execute(
        "INSERT INTO chats (story_id, title, created_at, updated_at) VALUES (?1, '', ?2, ?2)",
        params![story_id, now],
    )
    .map_err(|err| err.to_string())?;
    Ok(conn.last_insert_rowid())
}

#[tauri::command]
pub fn delete_chat(state: State<'_, AppState>, story_id: i64, chat_id: i64) -> Result<(), String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let changed = conn
        .execute(
            "DELETE FROM chats WHERE id=?1 AND story_id=?2",
            params![chat_id, story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    Ok(())
}

#[tauri::command]
pub fn send_chat_message(
    state: State<'_, AppState>,
    story_id: i64,
    chat_id: i64,
    content: String,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    if state.runs.active_for_chat(chat_id) {
        return Err("a reply is already in progress".into());
    }
    let run = crate::ai::send_chat_message(state.inner(), story_id, chat_id, &content)?;
    Ok(StartRunResponse { run_id: run.id })
}

#[tauri::command]
pub fn edit_chat_message(
    state: State<'_, AppState>,
    story_id: i64,
    chat_id: i64,
    message_id: i64,
    content: String,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    if state.runs.active_for_chat(chat_id) {
        return Err("a reply is already in progress".into());
    }
    let run = crate::ai::edit_chat_message(state.inner(), story_id, chat_id, message_id, &content)?;
    Ok(StartRunResponse { run_id: run.id })
}

#[allow(dead_code)]
fn _keep(conn: &rusqlite::Connection, row: &ChatMessage) {
    let _ = trace_for_message(row);
    let _ = WORKFLOW_CHAT;
    let _ = load_story(conn, 0);
}
