import "./app.css";
import "./text-size-slider.css";
import "quill/dist/quill.snow.css";
import "quill-resize-module/dist/resize.css";

import { api, errorMessage } from "./api";
import { parseRoute, type Route } from "./router";
import type { Bootstrap } from "./types";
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
let cleanup: (() => void) | undefined;
let bootstrap: Bootstrap;

async function render(): Promise<void> {
  cleanup?.();
  cleanup = undefined;
  app.replaceChildren();
  const route = parseRoute();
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

async function start(): Promise<void> {
  bootstrap = await api.bootstrap();
  window.addEventListener("hashchange", () => void render());
  await render();
}

void start();
