const TEXT_SIZE_KEY = "writer.mainEditorFontSize";
export const SCENES_VISIBLE_KEY = "writer.showScenes";
export const NOTES_VISIBLE_KEY = "writer.showNotes";
const LAST_SCENE_PREFIX = "writer.lastScene.";

export function readPaneVisible(key: string, fallback: boolean): boolean {
  const value = localStorage.getItem(key);
  return value === null ? fallback : value === "1";
}

export function rememberPaneVisible(key: string, visible: boolean): void {
  try {
    localStorage.setItem(key, visible ? "1" : "0");
  } catch {
    // Pane visibility is a convenience; the editor still works without storage.
  }
}

export function readTextSize(): number {
  const savedSize = Number(localStorage.getItem(TEXT_SIZE_KEY));
  return Number.isInteger(savedSize) && savedSize >= 50 && savedSize <= 200
    ? savedSize
    : 120;
}

export function rememberTextSize(value: number): void {
  try {
    localStorage.setItem(TEXT_SIZE_KEY, String(value));
  } catch {
    // Text size is a convenience; the editor still works without storage.
  }
}

export function readLastScene(storyId: number): number | undefined {
  const value = Number(localStorage.getItem(`${LAST_SCENE_PREFIX}${storyId}`));
  return Number.isInteger(value) && value > 0 ? value : undefined;
}

export function rememberScene(storyId: number, sceneId: number): void {
  try {
    localStorage.setItem(`${LAST_SCENE_PREFIX}${storyId}`, String(sceneId));
  } catch {
    // Resuming is a convenience; the editor still works without storage.
  }
}
