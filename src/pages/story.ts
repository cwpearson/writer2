import { api } from "../api";
import type { AppContext } from "../main";
import type { EditorPage } from "../types";
import { createNav } from "../components/nav";
import { buildScenePane } from "../components/scenePane";
import { StorySession } from "../session";
import {
  attachImageUpload,
  buildToolbar,
  createSceneEditors,
} from "../editor/quill";
import {
  NOTES_VISIBLE_KEY,
  rememberPaneVisible,
  rememberScene,
  rememberTextSize,
  readLastScene,
  readPaneVisible,
  readTextSize,
  SCENES_VISIBLE_KEY,
} from "../editor/prefs";
import { SaveController } from "../editor/saveController";
import type { SaveStatus } from "../editor/saveController";

const SAVE_STATUS_TEXT: Record<SaveStatus, string> = {
  saved: "Saved",
  unsaved: "Unsaved",
  saving: "Saving…",
  failed: "Save failed — retrying…",
};

function buildEditorShell(scenePane: HTMLElement): {
  workspace: HTMLElement;
  toolbarElement: HTMLElement;
  bodyElement: HTMLElement;
  notesElement: HTMLElement;
} {
  const workspace = document.createElement("main");
  workspace.className = "workspace notes-hidden";

  const editor = document.createElement("section");
  editor.className = "editor";
  const toolbarElement = buildToolbar();
  editor.append(toolbarElement);
  const bodyElement = document.createElement("div");
  bodyElement.id = "body-editor";
  editor.append(bodyElement);

  const notesPane = document.createElement("aside");
  notesPane.id = "notes-pane";
  notesPane.className = "notes";
  const notesHeading = document.createElement("h2");
  notesHeading.textContent = "Notes";
  const notesElement = document.createElement("div");
  notesElement.id = "notes-editor";
  notesPane.append(notesHeading, notesElement);

  workspace.append(scenePane, editor, notesPane);
  return { workspace, toolbarElement, bodyElement, notesElement };
}

export async function renderStory(
  root: HTMLElement,
  route: { name: "story"; storyId: number; sceneId?: number },
  ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  let controller: SaveController | undefined;

  async function load(): Promise<void> {
    if (disposed) return;
    const previous = controller;
    if (previous) {
      previous.stopTimers();
      await previous.flushAll();
      if (disposed) return;
      previous.dispose();
      controller = undefined;
    }
    const page = await api.getStoryEditor(
      route.storyId,
      route.sceneId ?? readLastScene(route.storyId),
    );
    if (disposed) return;
    rememberScene(page.story.id, page.scene.id);
    const canonical = `#/stories/${page.story.id}/scene/${page.scene.id}`;
    if (location.hash !== canonical) history.replaceState(null, "", canonical);
    const session = new StorySession(page.story.id, page.scenes);
    root.replaceChildren();
    root.append(draw(page, session));
  }

  function draw(page: EditorPage, session: StorySession): DocumentFragment {
    const fragment = document.createDocumentFragment();
    const { story } = page;
    document.title = `${story.title} — Writer`;

    const toggleScenes = document.createElement("button");
    toggleScenes.type = "button";
    const toggleNotes = document.createElement("button");
    toggleNotes.type = "button";
    const paneControls = document.createElement("div");
    paneControls.className = "pane-controls";
    paneControls.setAttribute("aria-label", "Editor panes");
    paneControls.append(toggleScenes, toggleNotes);

    const links = [];
    if (ctx.bootstrap.ai_enabled) {
      links.push(
        { label: "Characters", href: `#/stories/${story.id}/characters` },
        { label: "Plot Summary", href: `#/stories/${story.id}/plot` },
        { label: "What's Next?", href: `#/stories/${story.id}/whats-next` },
        { label: "Chat", href: `#/stories/${story.id}/chat` },
      );
    }
    links.push({ label: "Snapshots", href: `#/stories/${story.id}/snapshots` });
    const header = createNav({
      title: story.title,
      back: { label: "Stories", href: "#/" },
      links,
      actions: [paneControls],
    });
    fragment.append(header);

    const scenePane = buildScenePane(page, {
      reload: load,
      flush: async () => {
        await controller?.flushAll();
      },
    });
    const { workspace, toolbarElement, bodyElement, notesElement } =
      buildEditorShell(scenePane);
    const activeSceneLink = scenePane.querySelector<HTMLAnchorElement>(
      `#scene-list li[data-id="${page.scene.id}"] a`,
    );
    fragment.append(workspace);

    const toggle = (
      button: HTMLButtonElement,
      hiddenClass: string,
      storageKey: string,
      initiallyVisible: boolean,
      hideLabel: string,
      showLabel: string,
    ) => {
      const apply = (visible: boolean) => {
        workspace.classList.toggle(hiddenClass, !visible);
        button.setAttribute("aria-expanded", String(visible));
        button.textContent = visible ? hideLabel : showLabel;
      };
      apply(initiallyVisible);
      button.onclick = () => {
        const visible = workspace.classList.contains(hiddenClass);
        apply(visible);
        rememberPaneVisible(storageKey, visible);
      };
    };
    toggle(
      toggleScenes,
      "scenes-hidden",
      SCENES_VISIBLE_KEY,
      readPaneVisible(SCENES_VISIBLE_KEY, true),
      "Hide scenes",
      "Show scenes",
    );
    toggle(
      toggleNotes,
      "notes-hidden",
      NOTES_VISIBLE_KEY,
      readPaneVisible(NOTES_VISIBLE_KEY, false),
      "Hide notes",
      "Show notes",
    );

    const contents = session.contents(page.scene.id);
    const { body, notes } = createSceneEditors(
      bodyElement,
      notesElement,
      toolbarElement,
      contents?.body ?? JSON.parse(page.scene.body_delta),
      contents?.notes ?? JSON.parse(page.scene.notes_delta),
    );

    const mainEditor = bodyElement.querySelector<HTMLElement>(".ql-editor");
    requestAnimationFrame(() => {
      if (mainEditor) mainEditor.scrollTop = mainEditor.scrollHeight;
    });

    const state = document.createElement("span");
    state.textContent = SAVE_STATUS_TEXT.saved;
    const words = document.createElement("span");
    const edited = document.createElement("span");
    const lastEdit = session.updatedAt(page.scene.id);
    edited.textContent = lastEdit
      ? `Last edit: ${new Date(lastEdit).toLocaleString()}`
      : "Last edit: —";
    const sizeControl = document.createElement("label");
    sizeControl.className = "text-size-control";
    sizeControl.htmlFor = "editor-text-size";
    sizeControl.append("Text size ");
    const sizeInput = document.createElement("input");
    sizeInput.id = "editor-text-size";
    sizeInput.type = "range";
    sizeInput.min = "50";
    sizeInput.max = "200";
    sizeInput.value = String(readTextSize());
    const sizeOutput = document.createElement("output");
    sizeOutput.htmlFor = "editor-text-size";
    sizeControl.append(sizeInput, sizeOutput);
    const applySize = (value: number) => {
      document.documentElement.style.setProperty(
        "--main-editor-font-size",
        `${value}%`,
      );
      sizeOutput.value = `${value}%`;
      sizeOutput.textContent = `${value}%`;
    };
    applySize(Number(sizeInput.value));
    sizeInput.addEventListener("input", () => {
      const value = Number(sizeInput.value);
      applySize(value);
      rememberTextSize(value);
    });

    const footer = document.createElement("footer");
    footer.append(words, edited, state, sizeControl);
    fragment.append(footer);

    const countWords = () =>
      body
        .getText()
        .trim()
        .split(/\s+/)
        .filter(Boolean).length;
    const updateStats = () => {
      const count = countWords();
      words.textContent = `${count} word${count === 1 ? "" : "s"}`;
    };
    updateStats();

    const updateSceneLabel = () => {
      if (!activeSceneLink) return;
      activeSceneLink.textContent =
        session.summary(page.scene.id).trim() || "Untitled scene";
    };
    const refreshStatus = () => {
      state.textContent = SAVE_STATUS_TEXT[
        session.isDirty(page.scene.id) ? "unsaved" : "saved"
      ];
      const at = session.updatedAt(page.scene.id);
      if (at) edited.textContent = `Last edit: ${new Date(at).toLocaleString()}`;
      updateSceneLabel();
    };

    const saveController = new SaveController(session, {
      sceneId: page.scene.id,
      onStatus: (status) => {
        state.textContent = SAVE_STATUS_TEXT[status];
      },
      onChanged: updateStats,
      onRefreshed: refreshStatus,
    });
    controller = saveController;

    const changed = () => {
      saveController.changed(body.getContents(), notes.getContents());
    };
    body.on("text-change", changed);
    notes.on("text-change", changed);

    attachImageUpload(body, story.id, page.scene.id);

    return fragment;
  }

  await load();
  return () => {
    disposed = true;
    controller?.dispose();
    controller = undefined;
  };
}
