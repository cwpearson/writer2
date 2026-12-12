import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import type { WhatsNextPage } from "../types";
import { createNav, setRunStatus } from "../components/nav";
import type { Route } from "../router";

export async function renderWhatsNext(
  root: HTMLElement,
  route: Extract<Route, { name: "whatsnext" }>,
  _ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  let pageCleanup: (() => void) | undefined;

  async function load(): Promise<void> {
    if (disposed) return;
    const page = await api.getWhatsNext(route.storyId);
    if (disposed) return;
    pageCleanup?.();
    pageCleanup = undefined;
    root.replaceChildren();
    pageCleanup = draw(page);
  }

  function draw(page: WhatsNextPage): () => void {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const storyId = page.story.id;
    const generate = document.createElement("button");
    generate.id = "refresh-whats-next";
    generate.type = "button";
    generate.textContent = "Generate Suggestions";

    const runStatusEl = document.createElement("span");
    runStatusEl.id = "run-status";
    runStatusEl.setAttribute("role", "status");

    const backHref = page.first_scene_id
      ? `#/stories/${storyId}/scene/${page.first_scene_id}`
      : "#/";
    const header = createNav({
      title: "What's Next?",
      back: {
        label: page.first_scene_id ? page.story.title : "Stories",
        href: backHref,
      },
      links: [
        { label: "Characters", href: `#/stories/${storyId}/characters` },
        { label: "Plot Summary", href: `#/stories/${storyId}/plot` },
        { label: "Chat", href: `#/stories/${storyId}/chat` },
      ],
      actions: [generate],
      status: runStatusEl,
    });

    const main = document.createElement("main");
    main.className = "whats-next";

    const hint = document.createElement("p");
    hint.className = "whats-next-hint";
    hint.textContent =
      "Two suggestions for where the story could go next, drawn from your characters and plot summaries. Nothing here edits your story.";
    main.append(hint);

    if (page.prompt) {
      const prompt = document.createElement("details");
      prompt.className = "whats-next-prompt";
      const summary = document.createElement("summary");
      summary.textContent = "Prompt sent to the model";
      const pre = document.createElement("pre");
      pre.textContent = page.prompt;
      prompt.append(summary, pre);
      main.append(prompt);
    }

    if (!page.response) {
      const empty = document.createElement("p");
      empty.className = "whats-next-empty";
      empty.textContent =
        "No suggestions yet. Generate two directions from the current characters and plot summaries.";
      main.append(empty);
    }

    if (page.response) {
      const response = document.createElement("pre");
      response.className = "whats-next-response";
      response.textContent = page.response;
      main.append(response);
    }

    function poll(runId: string): void {
      const tick = async (): Promise<void> => {
        if (stopped) return;
        try {
          const run = await api.getRun(storyId, runId);
          if (stopped) return;
          setRunStatus(runStatusEl, run.status);
          if (run.status === "succeeded") {
            timer = setTimeout(() => {
              timer = undefined;
              void load().catch((error) => {
                if (stopped) return;
                setRunStatus(runStatusEl, errorMessage(error));
                generate.disabled = false;
              });
            }, 500);
            return;
          }
          if (run.status === "failed") {
            setRunStatus(runStatusEl, run.error || "failed");
            generate.disabled = false;
            return;
          }
          timer = setTimeout(() => {
            timer = undefined;
            void tick();
          }, 1500);
        } catch (error) {
          if (stopped) return;
          setRunStatus(runStatusEl, errorMessage(error));
          generate.disabled = false;
        }
      };
      void tick();
    }

    generate.onclick = async () => {
      generate.disabled = true;
      setRunStatus(runStatusEl, "Starting…");
      try {
        const response = await api.startWhatsNext(storyId);
        if (stopped) return;
        poll(response.run_id);
      } catch (error) {
        if (stopped) return;
        setRunStatus(runStatusEl, errorMessage(error));
        generate.disabled = false;
      }
    };

    root.append(header, main);

    return () => {
      stopped = true;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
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
