import { api, errorMessage, listenRuns } from "../api";
import type { Run, RunEvent, TraceEntry } from "../types";

export function isRunActive(status: string): boolean {
  return status === "queued" || status === "running";
}

// traceEntryElement mirrors the server-rendered <li> used by the trace lists
// on the Characters and Plot pages and by the Chat activity panel.
export function traceEntryElement(entry: TraceEntry): HTMLLIElement {
  const item = document.createElement("li");
  item.className = `trace-${entry.kind}`;
  const kind = document.createElement("span");
  kind.className = "trace-kind";
  kind.textContent = entry.kind;
  const text = document.createElement("span");
  text.className = "trace-text";
  text.textContent = entry.text;
  item.append(kind, text);
  return item;
}

export interface TraceViewOptions {
  /** Log rendered immediately from a server-provided last run. */
  initialLog?: TraceEntry[];
  /** Status of the last run, or undefined when no run exists yet. */
  initialStatus?: string;
  /** Message shown when the page has never run a workflow. */
  idleText: string;
  /** Message shown when a live run has not emitted any entries yet. */
  emptyText?: string;
}

export interface TraceView {
  pane: HTMLElement;
  toggle: HTMLButtonElement;
  setVisible(visible: boolean): void;
  reset(): void;
  setLog(entries: TraceEntry[]): void;
  append(entry: TraceEntry): void;
  setStatus(status: string): void;
}

export function createTraceView(options: TraceViewOptions): TraceView {
  const pane = document.createElement("aside");
  pane.id = "trace-pane";
  pane.hidden = true;

  const header = document.createElement("header");
  const heading = document.createElement("h2");
  heading.textContent = "Harness trace";
  const statusEl = document.createElement("span");
  statusEl.id = "trace-status";
  const initialStatus = options.initialStatus ?? "idle";
  statusEl.className = `status-badge status-${initialStatus}`;
  statusEl.textContent = initialStatus;
  header.append(heading, statusEl);

  const list = document.createElement("ol");
  list.id = "trace-list";
  pane.append(header, list);

  const toggle = document.createElement("button");
  toggle.id = "toggle-trace";
  toggle.type = "button";
  toggle.setAttribute("aria-controls", "trace-pane");
  toggle.setAttribute("aria-expanded", "false");
  toggle.textContent = "Show trace";

  let log: TraceEntry[] = [];
  let signature: string | null = null;
  const emptyText = options.emptyText ?? "Waiting for the model…";

  function isPinned(): boolean {
    return list.scrollHeight - list.scrollTop - list.clientHeight < 24;
  }

  function render(): void {
    const next = JSON.stringify(log);
    if (next === signature) return;
    signature = next;
    // Rebuilding resets scrollTop, so preserve the reader's position unless
    // they were already at the bottom, in which case keep following.
    const pinned = isPinned();
    const previousTop = list.scrollTop;
    list.replaceChildren();
    if (!log.length) {
      const empty = document.createElement("li");
      empty.className = "trace-empty";
      empty.textContent = emptyText;
      list.append(empty);
    } else {
      for (const entry of log) list.append(traceEntryElement(entry));
    }
    list.scrollTop = pinned ? list.scrollHeight : previousTop;
  }

  function setVisible(visible: boolean): void {
    pane.hidden = !visible;
    toggle.textContent = visible ? "Hide trace" : "Show trace";
    toggle.setAttribute("aria-expanded", String(visible));
    if (visible) {
      requestAnimationFrame(() => {
        list.scrollTop = list.scrollHeight;
      });
    }
  }

  function setStatus(status: string): void {
    statusEl.textContent = status;
    statusEl.className = `status-badge status-${status}`;
  }

  toggle.onclick = () => setVisible(!pane.hidden);

  // Render the server-provided initial state without wiping it: an idle page
  // shows its own hint, while a page with a last run shows that run's log
  // (even when the log is empty).
  if (options.initialLog && options.initialLog.length > 0) {
    log = options.initialLog;
    render();
  } else if (options.initialStatus === undefined) {
    const empty = document.createElement("li");
    empty.className = "trace-empty";
    empty.textContent = options.idleText;
    list.append(empty);
  }

  return {
    pane,
    toggle,
    setVisible,
    reset() {
      log = [];
      signature = null;
      render();
    },
    setLog(entries: TraceEntry[]) {
      log = entries;
      signature = null;
      render();
    },
    append(entry: TraceEntry) {
      log.push(entry);
      render();
    },
    setStatus,
  };
}

export interface RunStreamHandlers {
  onSnapshot?: (run: Run) => void;
  onTrace?: (entry: TraceEntry) => void;
  onDelta?: (text: string) => void;
  onDone?: (run: Run) => void;
  onError?: (error: unknown) => void;
}

// connectRun subscribes to "ai-run" events for one run and returns a stop
// function. Tauri events are not buffered, so it also seeds state from the run
// registry once after subscribing to cover runs that advanced before the
// listener was attached.
export function connectRun(
  storyId: number,
  runId: string,
  handlers: RunStreamHandlers,
): () => void {
  let stopped = false;
  let finished = false;
  let unlisten: (() => void) | undefined;

  function finish(run: Run): void {
    if (stopped || finished) return;
    finished = true;
    handlers.onSnapshot?.(run);
    handlers.onDone?.(run);
    unlisten?.();
    unlisten = undefined;
  }

  function handle(event: RunEvent): void {
    if (stopped || event.run_id !== runId) return;
    switch (event.kind) {
      case "snapshot":
        if (event.run) handlers.onSnapshot?.(event.run);
        break;
      case "trace":
        if (event.entry) handlers.onTrace?.(event.entry);
        break;
      case "delta":
        if (event.text !== undefined) handlers.onDelta?.(event.text);
        break;
      case "done":
        if (event.run) {
          finish(event.run);
        } else {
          void api
            .getRun(storyId, runId)
            .then(finish)
            .catch((error) => {
              if (!stopped && !finished) handlers.onError?.(error);
            });
        }
        break;
    }
  }

  void listenRuns(handle)
    .then((stop) => {
      if (stopped || finished) {
        stop();
      } else {
        unlisten = stop;
      }
    })
    .catch((error) => {
      if (!stopped) handlers.onError?.(error);
    });

  void api
    .getRun(storyId, runId)
    .then((run) => {
      if (stopped || finished) return;
      handlers.onSnapshot?.(run);
      if (!isRunActive(run.status)) finish(run);
    })
    .catch((error) => {
      // A run may not be registered yet (or may have been discarded); that is
      // not a streaming failure, so leave the listener attached.
      if (errorMessage(error) === "not found") return;
      if (!stopped && !finished) handlers.onError?.(error);
    });

  return () => {
    stopped = true;
    unlisten?.();
    unlisten = undefined;
  };
}
