import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import { navigate } from "../router";
import type { HomePage, Story } from "../types";
import { createNav } from "../components/nav";
import { askConfirm, askText, showAlert } from "../components/dialogs";

function formatUpdated(iso: string): string {
  return new Date(iso).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

function storyArticle(story: Story, reload: () => void): HTMLElement {
  const article = document.createElement("article");
  article.dataset.id = String(story.id);
  const link = document.createElement("a");
  link.href = `#/stories/${story.id}`;
  link.textContent = story.title;
  const time = document.createElement("small");
  time.textContent = formatUpdated(story.updated_at);
  const rename = document.createElement("button");
  rename.textContent = "Rename";
  rename.onclick = async () => {
    const title = await askText("New title:", story.title, {
      autocorrect: false,
    });
    if (!title?.trim()) return;
    try {
      await api.renameStory(story.id, title);
      reload();
    } catch (error) {
      void showAlert(errorMessage(error));
    }
  };
  const trash = document.createElement("button");
  trash.className = "danger trash-story";
  trash.title = "Move story to trash";
  trash.textContent = "Trash";
  trash.onclick = async () => {
    if (!(await askConfirm("Move this story to the trash?", "Trash"))) return;
    try {
      await api.trashStory(story.id);
      reload();
    } catch (error) {
      void showAlert(errorMessage(error));
    }
  };
  article.append(link, time, rename, trash);
  return article;
}

export async function renderHome(
  root: HTMLElement,
  _route: unknown,
  _ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  document.title = "Writer";

  async function reload(): Promise<void> {
    if (disposed) return;
    const page = await api.getHome();
    root.replaceChildren(draw(page));
  }

  function draw(page: HomePage): DocumentFragment {
    const fragment = document.createDocumentFragment();
    const main = document.createElement("main");
    main.className = "home";

    const newStory = document.createElement("button");
    newStory.textContent = "New story";
    newStory.onclick = async () => {
      const title = await askText("Story title:", "", {
        autocorrect: false,
      });
      if (!title?.trim()) return;
      try {
        const created = await api.createStory(title);
        navigate(`#/stories/${created.id}/scene/${created.scene_id}`);
      } catch (error) {
        void showAlert(errorMessage(error));
      }
    };

    fragment.append(createNav({ title: "Stories", actions: [newStory] }));

    const stories = document.createElement("section");
    stories.className = "stories";
    for (const group of page.groups) {
      const section = document.createElement("section");
      section.className = "story-group";
      const heading = document.createElement("h2");
      heading.textContent = group.label;
      section.append(heading);
      for (const story of group.stories) {
        section.append(storyArticle(story, () => void reload()));
      }
      stories.append(section);
    }
    if (page.groups.length === 0) {
      const empty = document.createElement("p");
      empty.textContent = "No stories yet. Start one when you’re ready.";
      stories.append(empty);
    }

    if (page.trashed.length > 0) {
      const trash = document.createElement("section");
      trash.className = "trash";
      const trashHeader = document.createElement("header");
      const heading = document.createElement("h2");
      heading.textContent = "Trash";
      const emptyAll = document.createElement("button");
      emptyAll.className = "danger";
      emptyAll.textContent = "Empty all";
      emptyAll.onclick = async () => {
        if (!(await askConfirm("Permanently delete every story in the trash? This cannot be undone.", "Empty trash"))) return;
        try {
          await api.emptyStoryTrash();
          await reload();
        } catch (error) {
          void showAlert(errorMessage(error));
        }
      };
      trashHeader.append(heading, emptyAll);
      const list = document.createElement("ul");
      list.id = "trash-list";
      for (const story of page.trashed) {
        const item = document.createElement("li");
        item.dataset.id = String(story.id);
        const label = document.createElement("span");
        label.textContent = story.title;
        const restore = document.createElement("button");
        restore.textContent = "Restore";
        restore.onclick = async () => {
          if (!(await askConfirm("Restore this story?", "Restore"))) return;
          try {
            await api.restoreStory(story.id);
            await reload();
          } catch (error) {
            void showAlert(errorMessage(error));
          }
        };
        const remove = document.createElement("button");
        remove.className = "danger delete-forever";
        remove.title = "Delete story permanently";
        remove.textContent = "×";
        remove.onclick = async () => {
          if (!(await askConfirm("Delete this story forever? Its scenes and images cannot be recovered.", "Delete forever"))) return;
          try {
            await api.deleteStoryForever(story.id);
            await reload();
          } catch (error) {
            void showAlert(errorMessage(error));
          }
        };
        item.append(label, restore, remove);
        list.append(item);
      }
      trash.append(trashHeader, list);
      stories.append(trash);
    }

    main.append(stories);
    fragment.append(main);
    return fragment;
  }

  await reload();
  return () => {
    disposed = true;
  };
}
