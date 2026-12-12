import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import { navigate } from "../router";
import { createNav } from "../components/nav";
import { askConfirm, askText, showAlert } from "../components/dialogs";

export async function renderSnapshots(
  root: HTMLElement,
  route: { name: "snapshots"; storyId: number },
  _ctx: AppContext,
): Promise<() => void> {
  let disposed = false;

  async function load(): Promise<void> {
    if (disposed) return;
    const page = await api.listSnapshots(route.storyId);
    root.replaceChildren(draw(page));
  }

  function draw(page: Awaited<ReturnType<typeof api.listSnapshots>>): HTMLElement {
    document.title = `${page.story.title} — Snapshots — Writer`;
    const main = document.createElement("main");
    main.className = "snapshots";
    const create = document.createElement("button");
    create.textContent = "Snapshot now";
    create.onclick = async () => {
      const note = await askText("Snapshot note (optional):");
      if (note === null) return;
      try {
        await api.createSnapshot(page.story.id, note);
        await load();
      } catch (error) {
        void showAlert(errorMessage(error));
      }
    };
    const backHref = page.first_scene_id
      ? `#/stories/${page.story.id}/scene/${page.first_scene_id}`
      : "#/";
    const header = createNav({
      title: "Snapshots",
      back: { label: page.story.title, href: backHref },
      actions: [create],
    });
    main.append(header);

    const intro = document.createElement("p");
    intro.className = "snapshots-hint";
    intro.textContent =
      "Complete, restorable copies of your writing. AI-derived data is not included.";
    main.append(intro);

    const list = document.createElement("ul");
    list.id = "snapshot-list";
    for (const snapshot of page.snapshots) {
      const item = document.createElement("li");
      const info = document.createElement("div");
      info.className = "snapshot-meta";
      const note = document.createElement("span");
      note.className = "snapshot-note";
      if (snapshot.note) {
        note.textContent = snapshot.note;
      } else {
        const em = document.createElement("em");
        em.textContent = "No note";
        note.append(em);
      }
      const date = document.createElement("small");
      date.textContent = new Date(snapshot.created_at).toLocaleString();
      info.append(note, date);
      const restore = document.createElement("button");
      restore.textContent = "Restore";
      restore.onclick = async () => {
        if (!(await askConfirm("Restore this snapshot? The current state is snapshotted first, then replaced.", "Restore"))) return;
        try {
          const result = await api.restoreSnapshot(page.story.id, snapshot.id);
          navigate(
            result.scene_id
              ? `#/stories/${page.story.id}/scene/${result.scene_id}`
              : `#/stories/${page.story.id}/snapshots`,
          );
        } catch (error) {
          void showAlert(errorMessage(error));
        }
      };
      const remove = document.createElement("button");
      remove.className = "danger";
      remove.textContent = "Delete";
      remove.onclick = async () => {
        if (!(await askConfirm("Delete this snapshot? Its image copies are removed too.", "Delete"))) return;
        try {
          await api.deleteSnapshot(page.story.id, snapshot.id);
          await load();
        } catch (error) {
          void showAlert(errorMessage(error));
        }
      };
      item.append(info, restore, remove);
      list.append(item);
    }
    if (page.snapshots.length === 0) {
      const empty = document.createElement("p");
      empty.textContent = "No snapshots yet. Take one before a big change.";
      main.append(empty);
    } else {
      main.append(list);
    }
    return main;
  }

  await load();
  return () => {
    disposed = true;
  };
}
