import Quill from "quill";
import QuillResize from "quill-resize-module";
import { open } from "@tauri-apps/plugin-dialog";

import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import { navigate } from "../router";
import type { EditorPage, Scene } from "../types";
import { createNav } from "../components/nav";
import { askConfirm, showAlert } from "../components/dialogs";

Quill.register("modules/resize", QuillResize);

// Quill's stock image blot only allows http(s)/data URLs. Local media is served
// through a custom Tauri protocol, so extend the blot to permit that scheme.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const StockImage = Quill.import("formats/image") as any;
class LocalImage extends StockImage {
  static sanitize(url: string): string {
    return url.startsWith("writer-media://") ? url : StockImage.sanitize(url);
  }
}
Quill.register("formats/image", LocalImage, true);

const TEXT_SIZE_KEY = "writer.mainEditorFontSize";
const SCENES_VISIBLE_KEY = "writer.showScenes";
const NOTES_VISIBLE_KEY = "writer.showNotes";
const LAST_SCENE_PREFIX = "writer.lastScene.";

function readPaneVisible(key: string, fallback: boolean): boolean {
  const value = localStorage.getItem(key);
  return value === null ? fallback : value === "1";
}

function rememberPaneVisible(key: string, visible: boolean): void {
  try {
    localStorage.setItem(key, visible ? "1" : "0");
  } catch {
    // Pane visibility is a convenience; the editor still works without storage.
  }
}

function readLastScene(storyId: number): number | undefined {
  const value = Number(localStorage.getItem(`${LAST_SCENE_PREFIX}${storyId}`));
  return Number.isInteger(value) && value > 0 ? value : undefined;
}

function rememberScene(storyId: number, sceneId: number): void {
  try {
    localStorage.setItem(`${LAST_SCENE_PREFIX}${storyId}`, String(sceneId));
  } catch {
    // Resuming is a convenience; the editor still works without storage.
  }
}

function sceneLabel(scene: Scene): string {
  return scene.summary.trim() || "Untitled scene";
}

function buildToolbar(): HTMLElement {
  const toolbar = document.createElement("div");
  toolbar.id = "toolbar";
  const formats = document.createElement("span");
  formats.className = "ql-formats";
  for (const button of [
    ["ql-bold", undefined],
    ["ql-italic", undefined],
    ["ql-underline", undefined],
    ["ql-header", "1"],
    ["ql-align", ""],
    ["ql-align", "center"],
    ["ql-align", "right"],
    ["ql-image", undefined],
  ] as const) {
    const el = document.createElement("button");
    el.className = button[0];
    if (button[1] !== undefined) el.setAttribute("value", button[1]);
    formats.append(el);
  }
  toolbar.append(formats);
  return toolbar;
}

function buildEditorShell(): {
  workspace: HTMLElement;
  scenePane: HTMLElement;
  editor: HTMLElement;
  notesPane: HTMLElement;
  bodyElement: HTMLElement;
  notesElement: HTMLElement;
} {
  const workspace = document.createElement("main");
  workspace.className = "workspace notes-hidden";

  const scenePane = document.createElement("aside");
  scenePane.id = "scene-pane";
  const editor = document.createElement("section");
  editor.className = "editor";
  editor.append(buildToolbar());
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
  return { workspace, scenePane, editor, notesPane, bodyElement, notesElement };
}

function buildScenePane(
  page: EditorPage,
  reload: () => Promise<void>,
): HTMLElement {
  const pane = document.createElement("aside");
  pane.id = "scene-pane";
  const addScene = document.createElement("button");
  addScene.id = "add-scene";
  addScene.textContent = "Add scene";
  addScene.onclick = async () => {
    try {
      const created = await api.createScene(page.story.id);
      navigate(`#/stories/${page.story.id}/scene/${created.id}`);
    } catch (error) {
      void showAlert(errorMessage(error));
    }
  };
  const list = document.createElement("ol");
  list.id = "scene-list";
  for (const scene of page.scenes) {
    const item = document.createElement("li");
    item.draggable = true;
    item.dataset.id = String(scene.id);
    const link = document.createElement("a");
    link.href = `#/stories/${page.story.id}/scene/${scene.id}`;
    link.textContent = sceneLabel(scene);
    const trash = document.createElement("button");
    trash.className = "danger trash-scene";
    trash.title = "Move scene to trash";
    trash.textContent = "×";
    trash.onclick = async (event) => {
      event.preventDefault();
      event.stopPropagation();
      if (!(await askConfirm("Move this scene to the trash?", "Trash"))) return;
      try {
        await api.trashScene(page.story.id, scene.id);
        await reload();
      } catch (error) {
        void showAlert(errorMessage(error));
      }
    };
    item.append(link, trash);
    list.append(item);
  }
  list.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest("a, button")) return;
    const item = target.closest("li");
    const anchor = item?.querySelector("a");
    if (anchor) location.hash = anchor.getAttribute("href") ?? "";
  });
  let dragged: HTMLElement | null = null;
  list.addEventListener("dragstart", (event) => {
    dragged = (event.target as HTMLElement).closest("li");
  });
  list.addEventListener("dragover", (event) => {
    event.preventDefault();
    const target = (event.target as HTMLElement).closest("li");
    if (target && dragged && target !== dragged) list.insertBefore(dragged, target);
  });
  list.addEventListener("dragend", async () => {
    const ids = [...list.children].map((item) =>
      Number((item as HTMLElement).dataset.id),
    );
    try {
      await api.reorderScenes(page.story.id, ids);
    } catch (error) {
      void showAlert(errorMessage(error));
    }
  });
  pane.append(addScene, list);

  if (page.trashed_scenes.length > 0) {
    const trash = document.createElement("section");
    trash.className = "trash";
    const header = document.createElement("header");
    const heading = document.createElement("h2");
    heading.textContent = "Trash";
    const emptyAll = document.createElement("button");
    emptyAll.className = "danger";
    emptyAll.textContent = "Empty all";
    emptyAll.onclick = async () => {
      if (!(await askConfirm("Permanently delete every scene in the trash? This cannot be undone.", "Empty trash"))) return;
      try {
        await api.emptyTrash(page.story.id);
        await reload();
      } catch (error) {
        void showAlert(errorMessage(error));
      }
    };
    header.append(heading, emptyAll);
    const trashList = document.createElement("ul");
    for (const scene of page.trashed_scenes) {
      const item = document.createElement("li");
      item.dataset.id = String(scene.id);
      const label = document.createElement("span");
      label.textContent = sceneLabel(scene);
      const restore = document.createElement("button");
      restore.textContent = "Restore";
      restore.onclick = async () => {
        if (!(await askConfirm("Restore this scene?", "Restore"))) return;
        try {
          await api.restoreScene(page.story.id, scene.id);
          await reload();
        } catch (error) {
          void showAlert(errorMessage(error));
        }
      };
      const remove = document.createElement("button");
      remove.className = "danger delete-forever";
      remove.title = "Delete scene permanently";
      remove.textContent = "×";
      remove.onclick = async () => {
        if (!(await askConfirm("Delete this scene forever? Its text and images cannot be recovered.", "Delete forever"))) return;
        try {
          await api.deleteSceneForever(page.story.id, scene.id);
          await reload();
        } catch (error) {
          void showAlert(errorMessage(error));
        }
      };
      item.append(label, restore, remove);
      trashList.append(item);
    }
    trash.append(header, trashList);
    pane.append(trash);
  }
  return pane;
}

export async function renderStory(
  root: HTMLElement,
  route: { name: "story"; storyId: number; sceneId?: number },
  ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  async function load(): Promise<void> {
    if (disposed) return;
    clearTimeout(saveTimer);
    const page = await api.getStoryEditor(
      route.storyId,
      route.sceneId ?? readLastScene(route.storyId),
    );
    if (disposed) return;
    rememberScene(page.story.id, page.scene.id);
    const canonical = `#/stories/${page.story.id}/scene/${page.scene.id}`;
    if (location.hash !== canonical) history.replaceState(null, "", canonical);
    root.replaceChildren();
    root.append(draw(page));
  }

  function draw(page: EditorPage): DocumentFragment {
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

    const { workspace } = buildEditorShell();
    workspace.querySelector("#scene-pane")!.replaceWith(
      buildScenePane(page, load),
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

    const bodyElement = workspace.querySelector<HTMLElement>("#body-editor")!;
    const notesElement = workspace.querySelector<HTMLElement>("#notes-editor")!;
    const toolbarElement = workspace.querySelector<HTMLElement>("#toolbar")!;
    // Pass the element, not a selector: the workspace is still detached while
    // the page is being built, so document.querySelector would miss it.
    const body = new Quill(bodyElement, {
      theme: "snow",
      modules: { toolbar: toolbarElement, resize: {} },
    });
    const notes = new Quill(notesElement, {
      theme: "snow",
      modules: { toolbar: false },
    });
    const Delta = Quill.import("delta") as new () => {
      insert(text: string): unknown;
    };
    body.setContents(JSON.parse(page.scene.body_delta));
    notes.setContents(JSON.parse(page.scene.notes_delta));
    notes.clipboard.addMatcher(Node.ELEMENT_NODE, (_node, delta) => {
      const text = delta.ops
        .map((op: { insert?: unknown }) =>
          typeof op.insert === "string" ? op.insert : "",
        )
        .join("");
      return new Delta().insert(text) as never;
    });

    const mainEditor = bodyElement.querySelector<HTMLElement>(".ql-editor");
    requestAnimationFrame(() => {
      if (mainEditor) mainEditor.scrollTop = mainEditor.scrollHeight;
    });

    const state = document.createElement("span");
    state.textContent = "Saved";
    const words = document.createElement("span");
    const edited = document.createElement("span");
    edited.textContent = "Last edit: —";
    const sizeControl = document.createElement("label");
    sizeControl.className = "text-size-control";
    sizeControl.htmlFor = "editor-text-size";
    sizeControl.append("Text size ");
    const sizeInput = document.createElement("input");
    sizeInput.id = "editor-text-size";
    sizeInput.type = "range";
    sizeInput.min = "50";
    sizeInput.max = "200";
    const savedSize = Number(localStorage.getItem(TEXT_SIZE_KEY));
    sizeInput.value = String(
      Number.isInteger(savedSize) && savedSize >= 50 && savedSize <= 200
        ? savedSize
        : 120,
    );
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
      applySize(Number(sizeInput.value));
      localStorage.setItem(TEXT_SIZE_KEY, sizeInput.value);
    });

    const footer = document.createElement("footer");
    footer.append(words, edited, state, sizeControl);
    fragment.append(footer);

    let dirty = false;
    let saving = false;
    let editSeq = 0;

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

    const save = async () => {
      if (saving || !dirty || disposed) return;
      saving = true;
      clearTimeout(saveTimer);
      const seq = editSeq;
      state.textContent = "Saving…";
      let retry = false;
      try {
        const data = await api.saveScene(
          story.id,
          page.scene.id,
          body.getContents(),
          notes.getContents(),
        );
        if (seq === editSeq) dirty = false;
        state.textContent = dirty ? "Unsaved" : "Saved";
        edited.textContent = `Last edit: ${new Date(data.updated_at).toLocaleString()}`;
      } catch {
        retry = true;
        state.textContent = "Save failed — retrying…";
      } finally {
        saving = false;
      }
      if ((dirty || retry) && !disposed) {
        clearTimeout(saveTimer);
        saveTimer = setTimeout(() => void save(), 850);
      }
    };

    const changed = () => {
      dirty = true;
      editSeq++;
      state.textContent = "Unsaved";
      updateStats();
      clearTimeout(saveTimer);
      saveTimer = setTimeout(() => void save(), 850);
    };
    body.on("text-change", changed);
    notes.on("text-change", changed);

    (body.getModule("toolbar") as { addHandler: (name: string, fn: () => void) => void }).addHandler("image", () => {
      void (async () => {
        const selected = await open({
          multiple: false,
          directory: false,
          filters: [
            {
              name: "Images",
              extensions: ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"],
            },
          ],
        });
        if (!selected || Array.isArray(selected)) return;
        try {
          const uploaded = await api.uploadSceneImage(
            story.id,
            page.scene.id,
            selected,
          );
          const at = body.getSelection(true)?.index ?? body.getLength();
          body.insertEmbed(at, "image", uploaded.url, "user");
          body.setSelection(at + 1);
        } catch (error) {
          void showAlert(errorMessage(error));
        }
      })();
    });

    return fragment;
  }

  await load();
  return () => {
    disposed = true;
    clearTimeout(saveTimer);
  };
}
