import { registerFlush } from "../lifecycle";
import type { StorySession } from "../session";

export type SaveStatus = "saved" | "unsaved" | "saving" | "failed";

export interface SaveControllerOptions {
  sceneId: number;
  debounceMs?: number;
  periodicFlushMs?: number;
  onStatus?: (status: SaveStatus) => void;
  onChanged?: () => void;
  onRefreshed?: () => void;
}

/**
 * Wraps a StorySession with the editor's save policy: debounce after edits,
 * retry after failures, a periodic flush for steady typists, and lifecycle
 * flushes when the page hides or the route changes.
 */
export class SaveController {
  readonly session: StorySession;
  #sceneId: number;
  #debounceMs: number;
  #options: SaveControllerOptions;
  #disposed = false;
  #saving = false;
  #saveTimer: ReturnType<typeof setTimeout> | undefined;
  #flushTimer: ReturnType<typeof setInterval> | undefined;

  constructor(session: StorySession, options: SaveControllerOptions) {
    this.session = session;
    this.#sceneId = options.sceneId;
    this.#debounceMs = options.debounceMs ?? 850;
    this.#options = options;
    registerFlush(this.flushAll);
    // A slow but steady typist never pauses long enough for the debounce;
    // flush periodically so at most a few seconds of typing is at risk.
    this.#flushTimer = setInterval(() => {
      if (!this.#disposed && this.session.isDirty()) {
        void this.flushAll()
          .then(() => this.#reportSettled())
          .catch(() => {});
      }
    }, options.periodicFlushMs ?? 10_000);
    document.addEventListener("visibilitychange", this.#onVisibilityChange);
  }

  #onVisibilityChange = (): void => {
    if (document.visibilityState === "hidden") {
      void this.flushAll().catch(() => {});
    }
  };

  /**
   * A late keystroke can land while a save is in flight. Retry a few times so
   * navigation never drops content the writer just typed.
   */
  flushAll = async (): Promise<void> => {
    for (let attempt = 0; attempt < 3; attempt++) {
      await this.session.flush();
      if (!this.session.isDirty()) return;
    }
    if (this.session.isDirty()) throw new Error("changes are still pending");
  };

  changed(body: unknown, notes: unknown): boolean {
    if (this.#disposed) return false;
    if (!this.session.markDirty(this.#sceneId, body, notes)) return false;
    this.#options.onStatus?.("unsaved");
    this.#options.onChanged?.();
    this.#scheduleSave();
    return true;
  }

  #scheduleSave(): void {
    clearTimeout(this.#saveTimer);
    this.#saveTimer = setTimeout(() => void this.#save(), this.#debounceMs);
  }

  #reportSettled(): void {
    if (this.#disposed) return;
    const dirty = this.session.isDirty(this.#sceneId);
    this.#options.onStatus?.(dirty ? "unsaved" : "saved");
    this.#options.onRefreshed?.();
  }

  async #save(): Promise<void> {
    if (this.#disposed || this.#saving) return;
    clearTimeout(this.#saveTimer);
    if (!this.session.isDirty(this.#sceneId)) {
      this.#reportSettled();
      return;
    }
    this.#saving = true;
    this.#options.onStatus?.("saving");
    try {
      await this.session.flush();
      this.#reportSettled();
    } catch {
      this.#options.onStatus?.("failed");
      if (!this.#disposed) {
        clearTimeout(this.#saveTimer);
        this.#saveTimer = setTimeout(
          () => void this.#save(),
          this.#debounceMs,
        );
      }
      return;
    } finally {
      this.#saving = false;
    }
    if (this.session.isDirty(this.#sceneId) && !this.#disposed) {
      this.#scheduleSave();
    }
  }

  stopTimers(): void {
    clearTimeout(this.#saveTimer);
    this.#saveTimer = undefined;
    clearInterval(this.#flushTimer);
    this.#flushTimer = undefined;
  }

  dispose(): void {
    if (this.#disposed) return;
    this.#disposed = true;
    this.stopTimers();
    document.removeEventListener("visibilitychange", this.#onVisibilityChange);
    registerFlush(undefined);
  }
}
