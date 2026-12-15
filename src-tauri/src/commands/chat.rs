use tauri::State;

use crate::models::*;
use crate::runs::WORKFLOW_CHAT;
use crate::state::AppState;
use crate::status::{active_scenes, load_story};
use crate::store::chat as chat_store;

fn require_ai(state: &AppState) -> Result<(), String> {
    if state.ai_enabled() {
        Ok(())
    } else {
        Err("not found".into())
    }
}

fn trace_for_message(row: &ChatMessage) -> Vec<TraceEntry> {
    if row.trace.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str(&row.trace).unwrap_or_default()
}

fn chat_message_view(row: ChatMessage) -> ChatMessageView {
    let trace = trace_for_message(&row);
    ChatMessageView {
        id: row.id,
        role: row.role,
        content: row.content,
        trace,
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

    let chats = chat_store::list_chats(&conn, story_id)?;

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
        messages = chat_store::chat_messages(&conn, chat.id)?
            .into_iter()
            .map(chat_message_view)
            .collect();
        if let Some(run) = state.runs.latest_for_chat(chat.id)
            && (run.status == crate::runs::RUN_QUEUED || run.status == crate::runs::RUN_RUNNING)
        {
            run_id = Some(run.id);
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
    let chat = chat_store::load_chat(&conn, story_id, chat_id)?;
    let messages = chat_store::chat_messages(&conn, chat_id)?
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
    chat_store::create_chat(&conn, story_id)
}

#[tauri::command]
pub fn delete_chat(state: State<'_, AppState>, story_id: i64, chat_id: i64) -> Result<(), String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    chat_store::delete_chat(&conn, story_id, chat_id)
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
