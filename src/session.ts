import { api } from "./api";
import type { SavedScene, Scene } from "./types";

interface SceneDraft {
  body: string;
  notes: string;
  dirty: boolean;
  version: number;
  updated_at: string;
  summary: string;
}

export interface SceneContents {
  body: unknown;
  notes: unknown;
}

/**
 * In-memory save state for a story. Each scene keeps a dirty flag so a flush
 * only writes scenes the writer actually changed, and all writes for a story
 * go out together. The DB is only touched through `flush`.
 */
export class StorySession {
  readonly storyId: number;
  #drafts = new Map<number, SceneDraft>();
  #chain: Promise<void> = Promise.resolve();
  #onSaved?: (scenes: SavedScene[]) => void;

  constructor(
    storyId: number,
    scenes: Scene[],
    onSaved?: (scenes: SavedScene[]) => void,
  ) {
    this.storyId = storyId;
    this.#onSaved = onSaved;
    for (const scene of scenes) {
      this.#drafts.set(scene.id, {
        body: scene.body_delta,
        notes: scene.notes_delta,
        dirty: false,
        version: scene.version,
        updated_at: scene.updated_at,
        summary: scene.summary,
      });
    }
  }

  contents(sceneId: number): SceneContents | undefined {
    const draft = this.#drafts.get(sceneId);
    if (!draft) return undefined;
    return { body: JSON.parse(draft.body), notes: JSON.parse(draft.notes) };
  }

  /** Records editor contents. Returns true when they differ from the draft. */
  markDirty(sceneId: number, body: unknown, notes: unknown): boolean {
    const draft = this.#drafts.get(sceneId);
    if (!draft) return false;
    const nextBody = JSON.stringify(body);
    const nextNotes = JSON.stringify(notes);
    if (nextBody === draft.body && nextNotes === draft.notes) return false;
    draft.body = nextBody;
    draft.notes = nextNotes;
    draft.dirty = true;
    return true;
  }

  isDirty(sceneId?: number): boolean {
    if (sceneId !== undefined) return this.#drafts.get(sceneId)?.dirty ?? false;
    for (const draft of this.#drafts.values()) {
      if (draft.dirty) return true;
    }
    return false;
  }

  updatedAt(sceneId: number): string {
    return this.#drafts.get(sceneId)?.updated_at ?? "";
  }

  summary(sceneId: number): string {
    return this.#drafts.get(sceneId)?.summary ?? "";
  }

  /** Writes all dirty scenes. Concurrent calls are serialized. */
  flush(): Promise<void> {
    const run = this.#chain.then(() => this.#flushOnce());
    // Keep the chain alive even when a save rejects so later flushes still run.
    this.#chain = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }

  async #flushOnce(): Promise<void> {
    const dirty = [...this.#drafts.entries()].filter(([, draft]) => draft.dirty);
    if (dirty.length === 0) return;

    const sent = new Map(
      dirty.map(([sceneId, draft]) => [
        sceneId,
        { body: draft.body, notes: draft.notes },
      ]),
    );
    const response = await api.saveScenes(
      this.storyId,
      dirty.map(([sceneId, draft]) => ({
        sceneId,
        delta: draft.body,
        notesDelta: draft.notes,
      })),
    );

    for (const saved of response.scenes) {
      const draft = this.#drafts.get(saved.scene_id);
      const snapshot = sent.get(saved.scene_id);
      if (!draft || !snapshot) continue;
      // Only clear the flag if the editor has not changed since the request.
      if (draft.body === snapshot.body && draft.notes === snapshot.notes) {
        draft.dirty = false;
      }
      draft.version = saved.version;
      draft.updated_at = saved.updated_at;
      draft.summary = saved.summary;
    }
    this.#onSaved?.(response.scenes);
  }
}
