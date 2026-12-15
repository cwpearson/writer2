use std::time::{Duration, Instant};

use super::client::{OpenRouterClient, reasoning_config};
use super::harness::{HarnessCallbacks, HarnessOptions, run_harness_messages};
use super::prompts::CHAT_SYSTEM_PROMPT;
use super::protocol::ChatMessage;
use super::tools::{ToolCtx, chat_tools};
use crate::delta::first_n;
use crate::models::{Chat, ChatMessage as StoredChatMessage, Run, Settings, TraceEntry};
use crate::runs::{RUN_FAILED, RUN_RUNNING, RUN_SUCCEEDED, WORKFLOW_CHAT};
use crate::state::AppState;
use crate::store::chat::{
    append_message, append_user_message, chat_messages, edit_user_message, find_chat, load_chat,
    message_position,
};

const DEFAULT_CHAT_MODEL: &str = "z-ai/glm-5.2";
const MAX_RUN_DURATION: Duration = Duration::from_secs(4 * 60 * 60);

fn chat_model(settings: &Settings) -> String {
    if settings.chat_model.trim().is_empty() {
        DEFAULT_CHAT_MODEL.to_string()
    } else {
        settings.chat_model.clone()
    }
}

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
    let mut run = state.runs.create_chat(story_id, chat_id, WORKFLOW_CHAT);
    run.chat_id = Some(chat_id);
    let worker_state = state.clone();
    let run_id = run.id.clone();
    if let Err(err) = std::thread::Builder::new()
        .name("ai-chat".into())
        .spawn(move || execute_chat_run(&worker_state, chat_id, &run_id))
    {
        state.runs.finish(
            &run.id,
            RUN_FAILED,
            "",
            &format!("could not start AI worker: {err}"),
        );
    }
    run
}

// ---------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------

fn execute_chat_run(state: &AppState, chat_id: i64, run_id: &str) {
    state.runs.set_status(run_id, RUN_RUNNING);
    let (chat, rows) = {
        let conn = state.db.lock().unwrap();
        let chat: Chat = match find_chat(&conn, chat_id) {
            Ok(Some(chat)) => chat,
            Ok(None) => {
                state.runs.finish(run_id, RUN_FAILED, "", "not found");
                return;
            }
            Err(err) => {
                state.runs.finish(run_id, RUN_FAILED, "", &err);
                return;
            }
        };
        let rows = match chat_messages(&conn, chat_id) {
            Ok(rows) => rows,
            Err(err) => {
                state.runs.finish(run_id, RUN_FAILED, "", &err);
                return;
            }
        };
        (chat, rows)
    };

    let settings = state.settings();
    let max_turns = if settings.chat_max_turns < 1 {
        16
    } else {
        settings.chat_max_turns
    };
    let budget = Duration::from_secs(
        (settings.request_timeout_seconds.max(1) as u64).saturating_mul(max_turns as u64),
    )
    .min(MAX_RUN_DURATION);
    let deadline = Instant::now() + budget;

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
        let result = run_harness_messages(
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
                model: chat_model(&settings),
                reasoning: reasoning_config("low"),
                deadline: Some(deadline),
            },
        );
        match result {
            Ok(text) => text,
            Err(error) => {
                state.runs.finish(run_id, RUN_FAILED, "", &error);
                return;
            }
        }
    };

    let final_text = final_text.trim().to_string();
    if final_text.is_empty() {
        state
            .runs
            .finish(run_id, RUN_FAILED, "", "the model returned an empty reply");
        return;
    }
    if let Err(error) = append_chat_message(state, chat_id, "assistant", &final_text, &activity) {
        state.runs.finish(run_id, RUN_FAILED, "", &error);
        return;
    }
    state
        .runs
        .finish(run_id, RUN_SUCCEEDED, &first_n(&final_text, 120), "");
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

    #[test]
    fn chat_model_falls_back() {
        let settings = Settings {
            chat_model: String::new(),
            ..Settings::default()
        };
        assert_eq!(chat_model(&settings), DEFAULT_CHAT_MODEL);
    }
}
