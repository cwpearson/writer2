use crate::models::Run;
use crate::state::AppState;

pub mod chat;
pub mod client;
pub mod harness;
pub mod prompts;
pub mod protocol;
pub mod runtime;
pub mod tools;
pub mod transport;
pub mod workflows;

pub fn launch_characters(state: &AppState, story_id: i64) -> Run {
    workflows::launch_characters(state, story_id)
}

pub fn launch_plot(state: &AppState, story_id: i64) -> Run {
    workflows::launch_plot(state, story_id)
}

pub fn launch_whatsnext(state: &AppState, story_id: i64) -> Run {
    workflows::launch_whatsnext(state, story_id)
}

pub fn send_chat_message(
    state: &AppState,
    story_id: i64,
    chat_id: i64,
    content: &str,
) -> Result<Run, String> {
    chat::send_chat_message(state, story_id, chat_id, content)
}

pub fn edit_chat_message(
    state: &AppState,
    story_id: i64,
    chat_id: i64,
    message_id: i64,
    content: &str,
) -> Result<Run, String> {
    chat::edit_chat_message(state, story_id, chat_id, message_id, content)
}
