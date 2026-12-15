use serde::{Deserialize, Serialize};

use super::rows::{Scene, Snapshot, Story};

#[derive(Debug, Serialize)]
pub struct StoryGroup {
    pub label: String,
    pub stories: Vec<Story>,
}

#[derive(Debug, Serialize)]
pub struct HomePage {
    pub groups: Vec<StoryGroup>,
    pub trashed: Vec<Story>,
}

#[derive(Debug, Serialize)]
pub struct StoryEditorPage {
    pub story: Story,
    pub scene: Scene,
    pub scenes: Vec<Scene>,
    pub trashed_scenes: Vec<Scene>,
    pub ai_enabled: bool,
    pub max_upload_mb: i64,
}

#[derive(Debug, Serialize)]
pub struct SnapshotsPage {
    pub story: Story,
    pub snapshots: Vec<Snapshot>,
    pub first_scene_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEntry {
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CharacterPageView {
    pub id: i64,
    pub name: String,
    pub aliases: Vec<String>,
    pub fields: Vec<CharacterFieldView>,
    pub worst_status: String,
    pub stale_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CharacterFieldView {
    pub field: String,
    pub label: String,
    pub claims: Vec<ClaimPageView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClaimPageView {
    pub id: i64,
    pub kind: String,
    pub text: String,
    pub status: String,
    pub sources: Vec<ClaimSourcePageView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClaimSourcePageView {
    pub status: String,
    pub quote: String,
    pub scene_id: i64,
    pub scene_label: String,
    pub scene_url: String,
    pub unavailable: bool,
}

#[derive(Debug, Serialize)]
pub struct CharactersPage {
    pub story: Story,
    pub first_scene_id: i64,
    pub characters: Vec<CharacterPageView>,
    pub last_run: Option<Run>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlotSceneView {
    pub index: i64,
    pub scene_id: i64,
    pub label: String,
    pub url: String,
    pub status: String,
    pub summary: String,
}

#[derive(Debug, Serialize)]
pub struct PlotPage {
    pub story: Story,
    pub first_scene_id: i64,
    pub scenes: Vec<PlotSceneView>,
    pub last_run: Option<Run>,
}

#[derive(Debug, Serialize)]
pub struct WhatsNextPage {
    pub story: Story,
    pub first_scene_id: i64,
    pub prompt: String,
    pub response: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatSidebarItem {
    pub id: i64,
    pub title: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessageView {
    pub id: i64,
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trace: Vec<TraceEntry>,
}

#[derive(Debug, Serialize)]
pub struct ChatPage {
    pub story: Story,
    pub first_scene_id: i64,
    pub chats: Vec<ChatSidebarItem>,
    pub chat_id: Option<i64>,
    pub messages: Vec<ChatMessageView>,
    pub run_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ChatTranscript {
    pub id: i64,
    pub title: String,
    pub messages: Vec<ChatMessageView>,
}

#[derive(Debug, Serialize, Clone)]
pub struct Run {
    pub id: String,
    pub story_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<i64>,
    pub workflow: String,
    pub status: String,
    pub log: Vec<TraceEntry>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub content: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Bootstrap {
    pub ai_enabled: bool,
    pub version: String,
    pub data_dir: String,
}
