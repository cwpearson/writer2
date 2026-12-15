import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Bootstrap,
  CharactersPage,
  ChatPage,
  ChatTranscript,
  CreateStoryResponse,
  EditorPage,
  ExportDataResponse,
  HomePage,
  PlotPage,
  Run,
  RunEvent,
  SaveSceneResponse,
  SaveScenesResponse,
  SceneSaveInput,
  Settings,
  Snapshot,
  SnapshotsPage,
  StartRunResponse,
  UploadResponse,
  WhatsNextPage,
} from "./types";

function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(command, args);
}

export const api = {
  bootstrap: () => call<Bootstrap>("get_bootstrap"),
  getHome: () => call<HomePage>("get_home"),
  createStory: (title: string) =>
    call<CreateStoryResponse>("create_story", { title }),
  renameStory: (storyId: number, title: string) =>
    call<void>("rename_story", { storyId, title }),
  trashStory: (storyId: number) => call<void>("trash_story", { storyId }),
  restoreStory: (storyId: number) => call<void>("restore_story", { storyId }),
  deleteStoryForever: (storyId: number) =>
    call<void>("delete_story_forever", { storyId }),
  emptyStoryTrash: () => call<void>("empty_story_trash"),

  getStoryEditor: (storyId: number, sceneId?: number) =>
    call<EditorPage>("get_story_editor", { storyId, sceneId: sceneId ?? null }),
  createScene: (storyId: number) =>
    call<{ id: number }>("create_scene", { storyId }),
  reorderScenes: (storyId: number, sceneIds: number[]) =>
    call<void>("reorder_scenes", { storyId, sceneIds }),
  saveScene: (
    storyId: number,
    sceneId: number,
    delta: unknown,
    notesDelta: unknown,
  ) =>
    call<SaveSceneResponse>("save_scene", {
      storyId,
      sceneId,
      delta: JSON.stringify(delta),
      notesDelta: JSON.stringify(notesDelta),
    }),
  saveScenes: (storyId: number, scenes: SceneSaveInput[]) =>
    call<SaveScenesResponse>("save_scenes", { storyId, scenes }),
  trashScene: (storyId: number, sceneId: number) =>
    call<{ replacement_id: number }>("trash_scene", { storyId, sceneId }),
  restoreScene: (storyId: number, sceneId: number) =>
    call<void>("restore_scene", { storyId, sceneId }),
  deleteSceneForever: (storyId: number, sceneId: number) =>
    call<void>("delete_scene_forever", { storyId, sceneId }),
  emptyTrash: (storyId: number) => call<void>("empty_trash", { storyId }),

  uploadSceneImage: (storyId: number, sceneId: number, sourcePath: string) =>
    call<UploadResponse>("upload_scene_image", {
      storyId,
      sceneId,
      sourcePath,
    }),
  uploadSceneImageData: (
    storyId: number,
    sceneId: number,
    bytes: Uint8Array,
    contentType: string,
  ) =>
    invoke<UploadResponse>("upload_scene_image_data", bytes, {
      headers: {
        "x-story-id": String(storyId),
        "x-scene-id": String(sceneId),
        "x-content-type": contentType,
      },
    }),

  listSnapshots: (storyId: number) =>
    call<SnapshotsPage>("list_snapshots", { storyId }),
  createSnapshot: (storyId: number, note: string) =>
    call<Snapshot>("create_snapshot", { storyId, note }),
  restoreSnapshot: (storyId: number, snapshotId: number) =>
    call<{ ok: boolean; scene_id: number }>("restore_snapshot", {
      storyId,
      snapshotId,
    }),
  deleteSnapshot: (storyId: number, snapshotId: number) =>
    call<void>("delete_snapshot", { storyId, snapshotId }),

  getCharacters: (storyId: number) =>
    call<CharactersPage>("get_characters_page", { storyId }),
  getPlot: (storyId: number) => call<PlotPage>("get_plot_page", { storyId }),
  getWhatsNext: (storyId: number) =>
    call<WhatsNextPage>("get_whatsnext_page", { storyId }),
  startCharacters: (storyId: number) =>
    call<StartRunResponse>("start_characters_run", { storyId }),
  startPlot: (storyId: number) =>
    call<StartRunResponse>("start_plot_run", { storyId }),
  startWhatsNext: (storyId: number) =>
    call<StartRunResponse>("start_whatsnext_run", { storyId }),
  getRun: (storyId: number, runId: string) =>
    call<Run>("get_run", { storyId, runId }),

  getChatPage: (storyId: number, chatId?: number) =>
    call<ChatPage>("get_chat_page", { storyId, chatId: chatId ?? null }),
  getChatTranscript: (storyId: number, chatId: number) =>
    call<ChatTranscript>("get_chat_transcript", { storyId, chatId }),
  createChat: (storyId: number) => call<number>("create_chat", { storyId }),
  deleteChat: (storyId: number, chatId: number) =>
    call<void>("delete_chat", { storyId, chatId }),
  sendChatMessage: (storyId: number, chatId: number, content: string) =>
    call<StartRunResponse>("send_chat_message", { storyId, chatId, content }),
  editChatMessage: (
    storyId: number,
    chatId: number,
    messageId: number,
    content: string,
  ) =>
    call<StartRunResponse>("edit_chat_message", {
      storyId,
      chatId,
      messageId,
      content,
    }),

  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) =>
    call<Settings>("save_settings", { settings }),
  revealDataFolder: () => call<void>("reveal_data_folder"),
  exportData: (destination: string) =>
    call<ExportDataResponse>("export_data", { destination }),
  importData: (source: string) => call<void>("import_data", { source }),

  quitApp: () => call<void>("quit_app"),
  cancelQuit: () => call<void>("cancel_quit"),
};

export async function listenRuns(
  handler: (event: RunEvent) => void,
): Promise<UnlistenFn> {
  return listen<RunEvent>("ai-run", (event) => handler(event.payload));
}

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
