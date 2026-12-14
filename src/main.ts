import "./app.css";
import "./text-size-slider.css";
import "quill/dist/quill.snow.css";
import "quill-resize-module/dist/resize.css";

import { listen } from "@tauri-apps/api/event";

import { api, errorMessage } from "./api";
import { flushBeforeLeave } from "./lifecycle";
import { parseRoute, type Route } from "./router";
import type { Bootstrap } from "./types";
import { askConfirm, showAlert } from "./components/dialogs";
import { renderHome } from "./pages/home";
import { renderStory } from "./pages/story";
import { renderSettings } from "./pages/settings";
import { renderCharacters } from "./pages/characters";
import { renderPlot } from "./pages/plot";
import { renderWhatsNext } from "./pages/whatsnext";
import { renderChat } from "./pages/chat";
import { renderSnapshots } from "./pages/snapshots";

export interface AppContext {
  bootstrap: Bootstrap;
  refreshBootstrap: () => Promise<void>;
}

type Renderer = (
  root: HTMLElement,
  route: Route,
  ctx: AppContext,
) => Promise<() => void>;

const app = document.querySelector<HTMLDivElement>("#app")!;
let cleanup: (() => void | Promise<void>) | undefined;
let bootstrap: Bootstrap;
let lastRenderedHash = location.hash;
let renderChain: Promise<void> = Promise.resolve();
let renderQueued = false;
let quitting = false;

async function render(): Promise<void> {
  const targetHash = location.hash;
  const route = parseRoute(targetHash);
  // Finish pending writes before the current page is torn down. If they fail,
  // keep the editor mounted and put the address back so nothing is lost.
  try {
    await flushBeforeLeave();
  } catch (error) {
    if (location.hash !== lastRenderedHash) {
      history.replaceState(null, "", lastRenderedHash || "#/");
    }
    void showAlert(
      `Your changes could not be saved.\n\n${errorMessage(error)}`,
    );
    return;
  }
  await cleanup?.();
  cleanup = undefined;
  app.replaceChildren();
  lastRenderedHash = targetHash;
  const ctx: AppContext = {
    bootstrap,
    refreshBootstrap: async () => {
      bootstrap = await api.bootstrap();
      ctx.bootstrap = bootstrap;
    },
  };
  let renderer: Renderer;
  switch (route.name) {
    case "home":
      renderer = renderHome;
      break;
    case "settings":
      renderer = renderSettings;
      break;
    case "story":
      renderer = renderStory as Renderer;
      break;
    case "characters":
      renderer = renderCharacters as Renderer;
      break;
    case "plot":
      renderer = renderPlot as Renderer;
      break;
    case "whatsnext":
      renderer = renderWhatsNext as Renderer;
      break;
    case "snapshots":
      renderer = renderSnapshots as Renderer;
      break;
    case "chat":
      renderer = renderChat as Renderer;
      break;
  }
  try {
    cleanup = await renderer(app, route, ctx);
    lastRenderedHash = location.hash;
  } catch (error) {
    const message = errorMessage(error);
    if (message === "not found") {
      location.hash = "#/";
      return;
    }
    app.replaceChildren();
    const container = document.createElement("main");
    container.className = "home";
    const heading = document.createElement("h1");
    heading.textContent = "Something went wrong";
    const text = document.createElement("p");
    text.className = "error";
    text.textContent = message;
    const back = document.createElement("a");
    back.href = "#/";
    back.textContent = "← Stories";
    container.append(heading, text, back);
    app.append(container);
  }
}

function scheduleRender(): void {
  if (renderQueued) return;
  renderQueued = true;
  renderChain = renderChain
    .then(async () => {
      renderQueued = false;
      await render();
    })
    .catch((error) => {
      renderQueued = false;
      void showAlert(errorMessage(error));
    });
}

async function handleQuit(): Promise<void> {
  if (quitting) return;
  quitting = true;
  try {
    await flushBeforeLeave();
    await api.quitApp();
  } catch (error) {
    const quitAnyway = await askConfirm(
      `Your changes could not be saved.\n\n${errorMessage(error)}\n\nQuit without saving?`,
      "Quit",
    );
    if (quitAnyway) {
      try {
        await api.quitApp();
      } catch (quitError) {
        void showAlert(errorMessage(quitError));
      }
      return;
    }
    try {
      await api.cancelQuit();
    } catch {
      // Ignore: the backend re-arms the quit guard on the next attempt.
    }
  } finally {
    quitting = false;
  }
}

async function start(): Promise<void> {
  bootstrap = await api.bootstrap();
  await listen("quit-requested", () => {
    void handleQuit();
  });
  window.addEventListener("hashchange", scheduleRender);
  await render();
}

void start();
