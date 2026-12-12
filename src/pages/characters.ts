import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import type {
  CharacterPageView,
  CharactersPage,
  ClaimPageView,
  ClaimSourcePageView,
} from "../types";
import { createNav, setRunStatus } from "../components/nav";
import {
  connectRun,
  createTraceView,
  isRunActive,
} from "../components/trace";
import type { Route } from "../router";

const STATUS_TEXT: Record<string, string> = {
  ok: "Source is current",
  stale: "Scene changed — quote still found",
  missing: "Scene changed — quote no longer found",
  unavailable: "Source removed",
};

function statusText(status: string): string {
  return STATUS_TEXT[status] ?? status;
}

export async function renderCharacters(
  root: HTMLElement,
  route: Extract<Route, { name: "characters" }>,
  _ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  let pageCleanup: (() => void) | undefined;

  async function load(): Promise<void> {
    if (disposed) return;
    const page = await api.getCharacters(route.storyId);
    if (disposed) return;
    pageCleanup?.();
    pageCleanup = undefined;
    root.replaceChildren();
    pageCleanup = draw(page);
  }

  function draw(page: CharactersPage): () => void {
    let stopped = false;
    let stopRun: (() => void) | undefined;
    let reloadTimer: ReturnType<typeof setTimeout> | undefined;

    const storyId = page.story.id;
    const lastRun = page.last_run;
    const trace = createTraceView({
      initialLog: lastRun?.log,
      initialStatus: lastRun?.status,
      idleText:
        "No runs yet. Generate sketches to see the harness trace.",
    });

    const generate = document.createElement("button");
    generate.id = "refresh-characters";
    generate.type = "button";
    generate.textContent = "Generate / Refresh";

    const runStatusEl = document.createElement("span");
    runStatusEl.id = "run-status";
    runStatusEl.setAttribute("role", "status");

    const backHref = page.first_scene_id
      ? `#/stories/${storyId}/scene/${page.first_scene_id}`
      : "#/";
    const header = createNav({
      title: "Characters",
      back: {
        label: page.first_scene_id ? page.story.title : "Stories",
        href: backHref,
      },
      links: [
        { label: "Plot Summary", href: `#/stories/${storyId}/plot` },
        { label: "What's Next?", href: `#/stories/${storyId}/whats-next` },
        { label: "Chat", href: `#/stories/${storyId}/chat` },
      ],
      actions: [generate, trace.toggle],
      status: runStatusEl,
    });

    const popover = document.createElement("div");
    popover.id = "citation-popover";
    popover.hidden = true;
    let popoverFor: HTMLButtonElement | null = null;

    function hidePopover(): void {
      popover.hidden = true;
      popoverFor = null;
    }

    function showPopover(marker: HTMLButtonElement): void {
      if (popoverFor === marker && !popover.hidden) {
        hidePopover();
        return;
      }
      popover.replaceChildren();
      const status = document.createElement("div");
      status.className = `popover-status status-${marker.dataset.status ?? ""}`;
      status.textContent = statusText(marker.dataset.status ?? "");
      const quote = document.createElement("blockquote");
      quote.textContent = marker.dataset.quote ?? "";
      const source = document.createElement("div");
      source.className = "popover-source";
      const url = marker.dataset.url;
      if (url) {
        const link = document.createElement("a");
        link.href = url;
        link.textContent = marker.dataset.label ?? "";
        source.append(link);
      } else {
        source.textContent = marker.dataset.unavailable
          ? "Source removed"
          : marker.dataset.label ?? "";
      }
      popover.append(status, quote, source);
      const rect = marker.getBoundingClientRect();
      popover.hidden = false;
      popover.style.top = `${window.scrollY + rect.bottom + 6}px`;
      popover.style.left = `${window.scrollX + rect.left}px`;
      popoverFor = marker;
    }

    function sourceMarker(
      source: ClaimSourcePageView,
      index: number,
    ): HTMLElement {
      const sup = document.createElement("sup");
      sup.className = "citation";
      const marker = document.createElement("button");
      marker.type = "button";
      marker.className = `citation-marker status-${source.status}`;
      marker.textContent = String(index + 1);
      marker.dataset.quote = source.quote;
      marker.dataset.label = source.scene_label;
      marker.dataset.status = source.status;
      if (source.scene_url) marker.dataset.url = source.scene_url;
      if (source.unavailable) marker.dataset.unavailable = "true";
      marker.onclick = (event) => {
        event.stopPropagation();
        showPopover(marker);
      };
      sup.append(marker);
      return sup;
    }

    function claimItem(claim: ClaimPageView): HTMLLIElement {
      const item = document.createElement("li");
      item.className = `claim claim-${claim.status}`;
      const text = document.createElement("span");
      text.className = "claim-text";
      text.textContent = claim.text;
      const kind = document.createElement("span");
      kind.className = `kind kind-${claim.kind}`;
      kind.textContent = claim.kind;
      item.append(text, kind);
      claim.sources.forEach((source, index) => {
        item.append(sourceMarker(source, index));
      });
      return item;
    }

    function characterCard(character: CharacterPageView): HTMLElement {
      const details = document.createElement("details");
      details.className = "character";
      details.dataset.id = String(character.id);
      details.open = true;

      const summary = document.createElement("summary");
      const name = document.createElement("span");
      name.className = "character-name";
      name.textContent = character.name;
      summary.append(name);

      if (character.aliases.length > 0) {
        const aliases = document.createElement("span");
        aliases.className = "aliases";
        aliases.textContent = `aka ${character.aliases.join(", ")}`;
        summary.append(aliases);
      }

      const badge = document.createElement("span");
      badge.className = `status-badge status-${character.worst_status}`;
      badge.textContent = character.worst_status;
      summary.append(badge);

      if (character.stale_count > 0) {
        const stale = document.createElement("span");
        stale.className = "stale-count";
        stale.textContent = `${character.stale_count} stale source${
          character.stale_count === 1 ? "" : "s"
        }`;
        summary.append(stale);
      }

      details.append(summary);

      for (const field of character.fields) {
        const section = document.createElement("section");
        section.className = "field";
        const heading = document.createElement("h3");
        heading.textContent = field.label;
        const list = document.createElement("ul");
        for (const claim of field.claims) list.append(claimItem(claim));
        section.append(heading, list);
        details.append(section);
      }

      return details;
    }

    const main = document.createElement("main");
    main.className = "characters";

    const hint = document.createElement("p");
    hint.className = "character-hint";
    hint.textContent =
      "Sketches are derived from your scenes. Every claim cites the exact text it came from; nothing here edits your story.";
    main.append(hint);

    if (page.characters.length === 0) {
      const empty = document.createElement("p");
      empty.textContent =
        "No characters yet. Generate sketches from the current scenes.";
      main.append(empty);
    } else {
      for (const character of page.characters) {
        main.append(characterCard(character));
      }
    }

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
        const response = await api.startCharacters(storyId);
        if (stopped) return;
        stream(response.run_id);
      } catch (error) {
        if (stopped) return;
        setRunStatus(runStatusEl, errorMessage(error));
        generate.disabled = false;
      }
    };

    // Reconnect to a run that was still in flight when the page loaded so the
    // trace keeps streaming instead of freezing on the initial snapshot.
    if (lastRun && isRunActive(lastRun.status)) {
      generate.disabled = true;
      trace.setVisible(true);
      stream(lastRun.id);
    }

    root.append(header, trace.pane, main, popover);

    function onDocumentClick(event: MouseEvent): void {
      if (!popoverFor) return;
      if (event.target instanceof Node && popover.contains(event.target)) {
        return;
      }
      hidePopover();
    }

    function onKeyDown(event: KeyboardEvent): void {
      if (event.key === "Escape") hidePopover();
    }

    function onResize(): void {
      hidePopover();
    }

    document.addEventListener("click", onDocumentClick);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onResize);

    return () => {
      stopped = true;
      stopRun?.();
      stopRun = undefined;
      if (reloadTimer !== undefined) {
        clearTimeout(reloadTimer);
        reloadTimer = undefined;
      }
      hidePopover();
      document.removeEventListener("click", onDocumentClick);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onResize);
    };
  }

  await load();
  return () => {
    disposed = true;
    pageCleanup?.();
    pageCleanup = undefined;
  };
}
