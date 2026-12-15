use std::time::Instant;

use super::client::{OpenRouterClient, reasoning_config};
use super::harness::{HarnessCallbacks, HarnessOptions, run_harness_messages};
use super::prompts::CHAT_SYSTEM_PROMPT;
use super::protocol::ChatMessage;
use super::runtime::{RunLifecycle, model_or_default, run_budget, spawn_ai_run};
use super::tools::{ToolCtx, chat_tools};
use crate::delta::first_n;
use crate::models::{Chat, ChatMessage as StoredChatMessage, DEFAULT_CHAT_MODEL, Run, TraceEntry};
use crate::runs::WORKFLOW_CHAT;
use crate::state::AppState;
use crate::store::chat::{
    append_message, append_user_message, chat_messages, edit_user_message, find_chat, load_chat,
    message_position,
};

// ---------------------------------------------------------------------------
// Message mutations
// ---------------------------------------------------------------------------

/// Appends a user turn and starts a reply run. Only one run may be in flight
/// per chat.
pub fn send_chat_message(
    state: &AppState,
    story_id: i64,
    chat_id: i64,
    content: &str,
) -> Result<Run, String> {
    let content = content.trim().to_string();
    if content.is_empty() {
        return Err("message is required".into());
    }
    let chat: Chat = {
        let conn = state.db.lock().unwrap();
        load_chat(&conn, story_id, chat_id)?
    };
    if state.runs.active_for_chat(chat_id) {
        return Err("a reply is already in progress".into());
    }
    {
        let conn = state.db.lock().unwrap();
        append_user_message(&conn, &chat, &content)?;
    }
    Ok(launch_chat_run(state, chat.story_id, chat_id))
}

/// Replaces the text of a user turn, discards every later turn, and starts a
/// fresh reply run against the truncated history.
pub fn edit_chat_message(
    state: &AppState,
    story_id: i64,
    chat_id: i64,
    message_id: i64,
    content: &str,
) -> Result<Run, String> {
    let content = content.trim().to_string();
    if content.is_empty() {
        return Err("message is required".into());
    }
    let chat: Chat = {
        let conn = state.db.lock().unwrap();
        load_chat(&conn, story_id, chat_id)?
    };
    let position: i64 = {
        let conn = state.db.lock().unwrap();
        message_position(&conn, chat_id, message_id)?
    };
    if state.runs.active_for_chat(chat_id) {
        return Err("a reply is already in progress".into());
    }
    {
        let conn = state.db.lock().unwrap();
        edit_user_message(&conn, chat_id, message_id, position, &content)?;
    }
    Ok(launch_chat_run(state, chat.story_id, chat_id))
}

fn launch_chat_run(state: &AppState, story_id: i64, chat_id: i64) -> Run {
    spawn_ai_run(
        state,
        story_id,
        WORKFLOW_CHAT,
        "ai-chat",
        Some(chat_id),
        move |state, run_id| execute_chat_run(state, chat_id, run_id),
    )
}

// ---------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------

fn execute_chat_run(state: &AppState, chat_id: i64, run_id: &str) {
    let lifecycle = RunLifecycle::start(state, run_id);
    let result = run_chat(state, chat_id, run_id);
    lifecycle.finish(result);
}

fn run_chat(state: &AppState, chat_id: i64, run_id: &str) -> Result<String, String> {
    let (chat, rows) = {
        let conn = state.db.lock().unwrap();
        let chat: Chat = find_chat(&conn, chat_id)?.ok_or_else(|| "not found".to_string())?;
        let rows = chat_messages(&conn, chat_id)?;
        (chat, rows)
    };

    let settings = state.settings();
    let max_turns = if settings.chat_max_turns < 1 {
        16
    } else {
        settings.chat_max_turns
    };
    let deadline = Instant::now() + run_budget(&settings, max_turns);

    let messages = {
        let mut messages = vec![ChatMessage::system(CHAT_SYSTEM_PROMPT)];
        messages.extend(chat_messages_from_rows(rows));
        messages
    };
    let mut activity: Vec<TraceEntry> = Vec::new();
    let client = OpenRouterClient::new(state.http.clone(), &settings);
    let final_text = {
        let mut trace = |kind: &str, text: &str| {
            activity.push(TraceEntry {
                kind: kind.to_string(),
                text: text.to_string(),
            });
            state.runs.append(run_id, kind, text);
        };
        let mut delta = |text: &str| state.runs.append_content(run_id, text);
        let mut ctx = ToolCtx::from_state(state, chat.story_id, None);
        run_harness_messages(
            &client,
            &mut ctx,
            messages,
            chat_tools(),
            max_turns,
            HarnessCallbacks {
                on_trace: &mut trace,
                on_delta: Some(&mut delta),
            },
            HarnessOptions {
                model: model_or_default(&settings.chat_model, DEFAULT_CHAT_MODEL),
                reasoning: reasoning_config("low"),
                deadline: Some(deadline),
            },
        )?
    };

    let final_text = final_text.trim().to_string();
    if final_text.is_empty() {
        return Err("the model returned an empty reply".into());
    }
    append_chat_message(state, chat_id, "assistant", &final_text, &activity)?;
    Ok(first_n(&final_text, 120))
}

fn chat_messages_from_rows(rows: Vec<StoredChatMessage>) -> Vec<ChatMessage> {
    rows.into_iter()
        .filter(|row| row.role == "user" || row.role == "assistant")
        .map(|row| ChatMessage {
            role: row.role,
            content: row.content,
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        })
        .collect()
}

fn append_chat_message(
    state: &AppState,
    chat_id: i64,
    role: &str,
    content: &str,
    activity: &[TraceEntry],
) -> Result<(), String> {
    let encoded = if activity.is_empty() {
        String::new()
    } else {
        serde_json::to_string(activity).unwrap_or_default()
    };
    let conn = state.db.lock().unwrap();
    append_message(&conn, chat_id, role, content, &encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_user_and_assistant_turns_are_replayed() {
        let rows = vec![
            StoredChatMessage {
                id: 1,
                chat_id: 1,
                position: 1,
                role: "user".into(),
                content: "hi".into(),
                trace: String::new(),
                created_at: String::new(),
            },
            StoredChatMessage {
                id: 2,
                chat_id: 1,
                position: 2,
                role: "tool".into(),
                content: "ignored".into(),
                trace: String::new(),
                created_at: String::new(),
            },
            StoredChatMessage {
                id: 3,
                chat_id: 1,
                position: 3,
                role: "assistant".into(),
                content: "hello".into(),
                trace: String::new(),
                created_at: String::new(),
            },
        ];
        let messages = chat_messages_from_rows(rows);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[1].content, "hello");
    }
}
