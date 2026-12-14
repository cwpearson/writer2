export interface Story {
  id: number;
  title: string;
  trashed: boolean;
  created_at: string;
  updated_at: string;
}

export interface Scene {
  id: number;
  story_id: number;
  summary: string;
  position: number;
  body_delta: string;
  notes_delta: string;
  version: number;
  trashed: boolean;
  created_at: string;
  updated_at: string;
}

export interface StoryGroup {
  label: string;
  stories: Story[];
}

export interface HomePage {
  groups: StoryGroup[];
  trashed: Story[];
}

export interface EditorPage {
  story: Story;
  scene: Scene;
  scenes: Scene[];
  trashed_scenes: Scene[];
  ai_enabled: boolean;
  max_upload_mb: number;
}

export interface Snapshot {
  id: number;
  story_id: number;
  note: string;
  data: string;
  created_at: string;
}

export interface SnapshotsPage {
  story: Story;
  snapshots: Snapshot[];
  first_scene_id: number;
}

export interface TraceEntry {
  kind: string;
  text: string;
}

export interface Run {
  id: string;
  story_id: number;
  chat_id?: number;
  workflow: string;
  status: "queued" | "running" | "succeeded" | "failed";
  log: TraceEntry[];
  content?: string;
  summary?: string;
  error?: string;
  started_at: string;
  finished_at?: string;
}

export interface RunEvent {
  run_id: string;
  kind: "snapshot" | "trace" | "delta" | "done";
  run?: Run;
  entry?: TraceEntry;
  text?: string;
}

export interface ClaimSourcePageView {
  status: string;
  quote: string;
  scene_id: number;
  scene_label: string;
  scene_url: string;
  unavailable: boolean;
}

export interface ClaimPageView {
  id: number;
  kind: string;
  text: string;
  status: string;
  sources: ClaimSourcePageView[];
}

export interface CharacterFieldView {
  field: string;
  label: string;
  claims: ClaimPageView[];
}

export interface CharacterPageView {
  id: number;
  name: string;
  aliases: string[];
  fields: CharacterFieldView[];
  worst_status: string;
  stale_count: number;
}

export interface CharactersPage {
  story: Story;
  first_scene_id: number;
  characters: CharacterPageView[];
  last_run?: Run;
}

export interface PlotSceneView {
  index: number;
  scene_id: number;
  label: string;
  url: string;
  status: string;
  summary: string;
}

export interface PlotPage {
  story: Story;
  first_scene_id: number;
  scenes: PlotSceneView[];
  last_run?: Run;
}

export interface WhatsNextPage {
  story: Story;
  first_scene_id: number;
  prompt: string;
  response: string;
}

export interface ChatSidebarItem {
  id: number;
  title: string;
  active: boolean;
}

export interface ChatMessageView {
  id: number;
  role: string;
  content: string;
  trace?: TraceEntry[];
}

export interface ChatPage {
  story: Story;
  first_scene_id: number;
  chats: ChatSidebarItem[];
  chat_id?: number;
  messages: ChatMessageView[];
  run_id?: string;
}

export interface ChatTranscript {
  id: number;
  title: string;
  messages: ChatMessageView[];
}

export interface Bootstrap {
  ai_enabled: boolean;
  version: string;
  data_dir: string;
}

export interface Settings {
  openrouter_api_key: string;
  openrouter_model: string;
  whats_next_model: string;
  chat_model: string;
  reasoning_effort: string;
  data_collection: string;
  zdr: boolean;
  max_turns: number;
  chat_max_turns: number;
  turns_per_scene: number;
  request_timeout_seconds: number;
}

export interface CreateStoryResponse {
  id: number;
  scene_id: number;
}

export interface SaveSceneResponse {
  version: number;
  updated_at: string;
  word_count: number;
}

export interface SceneSaveInput {
  sceneId: number;
  delta: string;
  notesDelta: string;
}

export interface SavedScene {
  scene_id: number;
  version: number;
  updated_at: string;
  word_count: number;
  summary: string;
}

export interface SaveScenesResponse {
  scenes: SavedScene[];
}

export interface UploadResponse {
  id: number;
  url: string;
}

export interface StartRunResponse {
  run_id: string;
}

export interface ExportDataResponse {
  path: string;
  bytes: number;
}
