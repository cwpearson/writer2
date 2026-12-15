use serde::{Deserialize, Serialize};

pub const EMPTY_DELTA: &str = r#"{"ops":[{"insert":"\n"}]}"#;

pub const DEFAULT_OPENROUTER_MODEL: &str = "deepseek/deepseek-v4.1-flash";
pub const DEFAULT_WHATS_NEXT_MODEL: &str = "z-ai/glm-5.2";
pub const DEFAULT_CHAT_MODEL: &str = "z-ai/glm-5.2";
pub const DEFAULT_REASONING_EFFORT: &str = "low";
pub const DEFAULT_DATA_COLLECTION: &str = "deny";

pub const STATUS_OK: &str = "ok";
pub const STATUS_STALE: &str = "stale";
pub const STATUS_MISSING: &str = "missing";
pub const STATUS_UNAVAILABLE: &str = "unavailable";
pub const STATUS_UNSOURCED: &str = "unsourced";

pub const CLAIM_FIELDS: [&str; 9] = [
    "role",
    "goal",
    "physical_description",
    "personality",
    "occupation",
    "habits",
    "background",
    "internal_conflict",
    "external_conflict",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Story {
    pub id: i64,
    pub title: String,
    pub trashed: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub id: i64,
    pub story_id: i64,
    pub summary: String,
    pub position: i64,
    pub body_delta: String,
    pub notes_delta: String,
    pub version: i64,
    pub trashed: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Media {
    pub id: i64,
    pub scene_id: i64,
    pub filename: String,
    pub content_type: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: i64,
    pub story_id: i64,
    pub note: String,
    pub data: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Character {
    pub id: i64,
    pub story_id: i64,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterAlias {
    pub id: i64,
    pub character_id: i64,
    pub alias: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterClaim {
    pub id: i64,
    pub character_id: i64,
    pub field: String,
    pub kind: String,
    pub text: String,
    pub position: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimSource {
    pub id: i64,
    pub claim_id: i64,
    pub scene_id: i64,
    pub scene_version: i64,
    pub quote: String,
    pub start_offset: i64,
    pub end_offset: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSummary {
    pub id: i64,
    pub story_id: i64,
    pub scene_id: i64,
    pub summary: String,
    pub scene_version: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: i64,
    pub story_id: i64,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: i64,
    pub chat_id: i64,
    pub position: i64,
    pub role: String,
    pub content: String,
    pub trace: String,
    pub created_at: String,
}

// --- page DTOs -------------------------------------------------------------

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub openrouter_api_key: String,
    pub openrouter_model: String,
    pub whats_next_model: String,
    pub chat_model: String,
    pub reasoning_effort: String,
    pub data_collection: String,
    pub zdr: bool,
    pub max_turns: i64,
    pub chat_max_turns: i64,
    pub turns_per_scene: i64,
    pub request_timeout_seconds: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            openrouter_api_key: String::new(),
            openrouter_model: DEFAULT_OPENROUTER_MODEL.into(),
            whats_next_model: DEFAULT_WHATS_NEXT_MODEL.into(),
            chat_model: DEFAULT_CHAT_MODEL.into(),
            reasoning_effort: DEFAULT_REASONING_EFFORT.into(),
            data_collection: DEFAULT_DATA_COLLECTION.into(),
            zdr: true,
            max_turns: 16,
            chat_max_turns: 16,
            turns_per_scene: 20,
            request_timeout_seconds: 300,
        }
    }
}

impl Settings {
    pub fn ai_enabled(&self) -> bool {
        !self.openrouter_api_key.trim().is_empty()
    }
}

#[derive(Debug, Serialize)]
pub struct CreateStoryResponse {
    pub id: i64,
    pub scene_id: i64,
}

#[derive(Debug, Serialize)]
pub struct SaveSceneResponse {
    pub version: i64,
    pub updated_at: String,
    pub word_count: i64,
}

#[derive(Debug, Serialize)]
pub struct CreateSceneResponse {
    pub id: i64,
}

#[derive(Debug, Serialize)]
pub struct TrashSceneResponse {
    pub replacement_id: i64,
}

#[derive(Debug, Serialize)]
pub struct UploadResponse {
    pub id: i64,
    pub url: String,
}

#[derive(Debug, Serialize)]
pub struct RestoreSnapshotResponse {
    pub ok: bool,
    pub scene_id: i64,
}

#[derive(Debug, Serialize)]
pub struct StartRunResponse {
    pub run_id: String,
}

#[derive(Debug, Serialize)]
pub struct ExportDataResponse {
    pub path: String,
    pub bytes: u64,
}
