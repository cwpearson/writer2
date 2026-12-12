import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import type { PlotPage } from "../types";
import { createNav, setRunStatus } from "../components/nav";
import {
  connectRun,
  createTraceView,
  isRunActive,
} from "../components/trace";
import type { Route } from "../router";

export async function renderPlot(
  root: HTMLElement,
  route: Extract<Route, { name: "plot" }>,
  _ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  let pageCleanup: (() => void) | undefined;

  async function load(): Promise<void> {
    if (disposed) return;
    const page = await api.getPlot(route.storyId);
    if (disposed) return;
    pageCleanup?.();
    pageCleanup = undefined;
    root.replaceChildren();
    pageCleanup = draw(page);
  }

  function draw(page: PlotPage): () => void {
    let stopped = false;
    let stopRun: (() => void) | undefined;
    let reloadTimer: ReturnType<typeof setTimeout> | undefined;

    const storyId = page.story.id;
    const lastRun = page.last_run;
    const trace = createTraceView({
      initialLog: lastRun?.log,
      initialStatus: lastRun?.status,
      idleText:
        "No runs yet. Generate the plot summary to see the harness trace.",
    });

    const generate = document.createElement("button");
    generate.id = "refresh-plot";
    generate.type = "button";
    generate.textContent = "Generate / Refresh";

    const runStatusEl = document.createElement("span");
    runStatusEl.id = "run-status";
    runStatusEl.setAttribute("role", "status");

    const backHref = page.first_scene_id
      ? `#/stories/${storyId}/scene/${page.first_scene_id}`
      : "#/";
    const header = createNav({
      title: "Plot Summary",
      back: {
        label: page.first_scene_id ? page.story.title : "Stories",
        href: backHref,
      },
      links: [
        { label: "Characters", href: `#/stories/${storyId}/characters` },
        { label: "What's Next?", href: `#/stories/${storyId}/whats-next` },
        { label: "Chat", href: `#/stories/${storyId}/chat` },
      ],
      actions: [generate, trace.toggle],
      status: runStatusEl,
    });

    const main = document.createElement("main");
    main.className = "plot";

    const hint = document.createElement("p");
    hint.className = "plot-hint";
    hint.textContent =
      "Each scene gets one generated summary, listed in story order. Nothing here edits your story.";
    main.append(hint);

    const summary = document.createElement("section");
    summary.className = "plot-summary";

    if (page.scenes.length === 0) {
      const empty = document.createElement("p");
      empty.className = "plot-empty";
      empty.textContent =
        "No scenes yet. Add scenes, then generate the plot summary.";
      summary.append(empty);
    } else {
      for (const scene of page.scenes) {
        const article = document.createElement("article");
        article.className = "summary-scene";

        const head = document.createElement("header");
        head.className = "summary-scene-head";
        const index = document.createElement("span");
        index.className = "summary-scene-index";
        index.textContent = `${scene.index}.`;
        const label = document.createElement("a");
        label.className = "summary-scene-label";
        label.href = scene.url;
        label.textContent = scene.label;
        const badge = document.createElement("span");
        badge.className = `status-badge status-${scene.status}`;
        badge.textContent = scene.status;
        head.append(index, label, badge);

        const text = document.createElement("p");
        text.className = "summary-scene-text";
        if (scene.summary) {
          text.textContent = scene.summary;
        } else {
          text.classList.add("summary-scene-empty");
          text.textContent = "Not summarized yet.";
        }

        article.append(head, text);
        summary.append(article);
      }
    }

    main.append(summary);

    function stream(runId: string): void {
      stopRun?.();
      stopRun = connectRun(storyId, runId, {
        onSnapshot(run) {
          trace.setLog(run.log);
          trace.setStatus(run.status);
          setRunStatus(runStatusEl, run.status);
        },
        onTrace(entry) {
          trace.append(entry);
        },
        onDone(run) {
          trace.setStatus(run.status);
          setRunStatus(runStatusEl, run.status);
          if (run.status === "succeeded") {
            reloadTimer = setTimeout(() => {
              reloadTimer = undefined;
              void load().catch((error) => {
                if (stopped) return;
                setRunStatus(runStatusEl, errorMessage(error));
                generate.disabled = false;
              });
            }, 500);
            return;
          }
          generate.disabled = false;
        },
        onError() {
          setRunStatus(runStatusEl, "Connection lost");
          generate.disabled = false;
        },
      });
    }

    generate.onclick = async () => {
      generate.disabled = true;
      setRunStatus(runStatusEl, "Starting…");
      trace.setVisible(true);
      trace.reset();
      trace.setStatus("queued");
      try {
        const response = await api.startPlot(storyId);
        if (stopped) return;
        stream(response.run_id);
      } catch (error) {
        if (stopped) return;
        setRunStatus(runStatusEl, errorMessage(error));
        generate.disabled = false;
      }
    };

    if (lastRun && isRunActive(lastRun.status)) {
      generate.disabled = true;
      trace.setVisible(true);
      stream(lastRun.id);
    }

    root.append(header, trace.pane, main);

    return () => {
      stopped = true;
      stopRun?.();
      stopRun = undefined;
      if (reloadTimer !== undefined) {
        clearTimeout(reloadTimer);
        reloadTimer = undefined;
      }
    };
  }

  await load();
  return () => {
    disposed = true;
    pageCleanup?.();
    pageCleanup = undefined;
  };
}
