import { api, errorMessage } from "../api";
import type { EditorPage, Scene } from "../types";
import { navigate } from "../router";
import { askConfirm, showAlert } from "./dialogs";

export interface ScenePaneActions {
  reload: () => Promise<void>;
  flush: () => Promise<void>;
}

function sceneLabel(scene: Scene): string {
  return scene.summary.trim() || "Untitled scene";
}

export function buildScenePane(
  page: EditorPage,
  actions: ScenePaneActions,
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
        // Keep unsaved text in the trashed scene rather than saving after the
        // scene is no longer writable.
        await actions.flush();
        await api.trashScene(page.story.id, scene.id);
        await actions.reload();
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
        await actions.reload();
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
          await actions.reload();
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
          await actions.reload();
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
