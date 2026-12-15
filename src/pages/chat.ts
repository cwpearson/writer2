import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import type { ChatPage } from "../types";
import { createNav, setRunStatus } from "../components/nav";
import { navigate } from "../router";
import type { Route } from "../router";
import { askConfirm } from "../components/dialogs";
import { ChatTranscriptController } from "../chat/transcriptController";

export async function renderChat(
  root: HTMLElement,
  route: Extract<Route, { name: "chat" }>,
  _ctx: AppContext,
): Promise<() => void> {
  let disposed = false;
  let busy = false;

  const storyId = route.storyId;
  const page: ChatPage = await api.getChatPage(storyId, route.chatId);
  let activeChatID: number | null = page.chat_id ?? null;

  const runStatusEl = document.createElement("span");
  runStatusEl.id = "run-status";
  runStatusEl.setAttribute("role", "status");

  const newChat = document.createElement("button");
  newChat.id = "new-chat";
  newChat.type = "button";
  newChat.textContent = "New chat";

  const backHref = page.first_scene_id
    ? `#/stories/${storyId}/scene/${page.first_scene_id}`
    : "#/";
  const header = createNav({
    title: "Chat",
    back: {
      label: page.first_scene_id ? page.story.title : "Stories",
      href: backHref,
    },
    links: [
      { label: "Characters", href: `#/stories/${storyId}/characters` },
      { label: "Plot Summary", href: `#/stories/${storyId}/plot` },
      { label: "What's Next?", href: `#/stories/${storyId}/whats-next` },
    ],
    actions: [newChat],
    status: runStatusEl,
  });

  const sidebar = document.createElement("aside");
  sidebar.className = "chat-sidebar";
  const chatList = document.createElement("ul");
  chatList.id = "chat-list";

  function sidebarItem(
    id: number,
    title: string,
    active: boolean,
  ): HTMLLIElement {
    const item = document.createElement("li");
    item.className = active ? "chat-item active" : "chat-item";
    item.dataset.id = String(id);
    const link = document.createElement("a");
    link.href = `#/stories/${storyId}/chat/${id}`;
    link.textContent = title;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "chat-delete danger";
    remove.dataset.id = String(id);
    remove.title = "Delete chat";
    remove.textContent = "\u00d7";
    item.append(link, remove);
    return item;
  }

  for (const chat of page.chats) {
    chatList.append(sidebarItem(chat.id, chat.title, chat.active));
  }
  sidebar.append(chatList);
  if (page.chats.length === 0) {
    const empty = document.createElement("p");
    empty.className = "chat-sidebar-empty";
    empty.textContent = "No chats yet.";
    sidebar.append(empty);
  }

  const main = document.createElement("main");
  main.className = "chat-main";
  const hint = document.createElement("p");
  hint.className = "chat-hint";
  hint.textContent =
    "Ask about the story or request an edit. The assistant can read scenes, characters and plot summaries, and can edit scene prose in place. Every edit is snapshotted first.";
  main.append(hint);

  const transcript = document.createElement("ol");
  transcript.id = "chat-transcript";
  transcript.className = "chat-transcript";

  const form = document.createElement("form");
  form.id = "chat-form";
  form.className = "chat-composer";
  const input = document.createElement("textarea");
  input.id = "chat-input";
  input.rows = 3;
  input.placeholder = "Ask about the story or request an edit…";
  const sendBtn = document.createElement("button");
  sendBtn.id = "chat-send";
  sendBtn.type = "submit";
  sendBtn.textContent = "Send";
  form.append(input, sendBtn);

  main.append(transcript, form);
  const layout = document.createElement("div");
  layout.className = "chat-layout";
  layout.append(sidebar, main);
  root.replaceChildren(header, layout);

  function setBusy(value: boolean): void {
    busy = value;
    sendBtn.disabled = value;
    input.disabled = value;
  }

  function scrollToBottom(): void {
    window.scrollTo(0, document.body.scrollHeight);
  }

  function updateSidebar(id: number, title: string): void {
    const link = chatList.querySelector<HTMLAnchorElement>(
      `.chat-item[data-id="${id}"] a`,
    );
    if (link) link.textContent = title;
  }

  function addSidebarItem(id: number, title: string): void {
    sidebar.querySelector(".chat-sidebar-empty")?.remove();
    chatList.prepend(sidebarItem(id, title, true));
    for (const item of chatList.querySelectorAll<HTMLElement>(".chat-item")) {
      item.classList.toggle("active", Number(item.dataset.id) === id);
    }
  }

  const chatTranscript = new ChatTranscriptController({
    storyId,
    transcript,
    runStatusEl,
    getActiveChatId: () => activeChatID,
    isBusy: () => busy,
    setBusy,
    onChatRefreshed: (chat) => updateSidebar(chat.id, chat.title),
  });

  async function ensureChat(): Promise<number> {
    if (activeChatID) return activeChatID;
    const id = await api.createChat(storyId);
    activeChatID = id;
    history.replaceState(null, "", `#/stories/${storyId}/chat/${id}`);
    addSidebarItem(id, "New chat");
    return id;
  }

  async function submit(): Promise<void> {
    if (busy) return;
    const content = input.value.trim();
    if (!content) return;
    setBusy(true);
    setRunStatus(runStatusEl, "Sending…");
    try {
      const chatID = await ensureChat();
      if (disposed) return;
      chatTranscript.appendMessage({ id: 0, role: "user", content });
      input.value = "";
      input.style.height = "auto";
      scrollToBottom();
      const response = await api.sendChatMessage(storyId, chatID, content);
      if (disposed) return;
      chatTranscript.startRun(chatID, response.run_id);
    } catch (error) {
      if (disposed) return;
      setRunStatus(runStatusEl, errorMessage(error));
      setBusy(false);
    }
  }

  form.onsubmit = (event) => {
    event.preventDefault();
    void submit();
  };

  input.addEventListener("input", () => {
    input.style.height = "auto";
    input.style.height = `${input.scrollHeight}px`;
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      form.requestSubmit();
    }
  });

  async function handleSidebarClick(event: MouseEvent): Promise<void> {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const button = target.closest<HTMLButtonElement>(".chat-delete");
    if (!button) return;
    event.preventDefault();
    const id = Number(button.dataset.id);
    if (!id || !(await askConfirm("Delete this chat?", "Delete"))) return;
    try {
      await api.deleteChat(storyId, id);
      if (disposed) return;
      chatList.querySelector(`.chat-item[data-id="${id}"]`)?.remove();
      if (activeChatID === id) {
        navigate(`#/stories/${storyId}/chat`);
      }
    } catch {
      if (disposed) return;
      setRunStatus(runStatusEl, "Could not delete chat");
    }
  }

  chatList.addEventListener("click", (event) => {
    void handleSidebarClick(event);
  });

  newChat.onclick = async () => {
    newChat.disabled = true;
    try {
      const id = await api.createChat(storyId);
      if (disposed) return;
      navigate(`#/stories/${storyId}/chat/${id}`);
    } catch (error) {
      if (disposed) return;
      setRunStatus(runStatusEl, errorMessage(error));
      newChat.disabled = false;
    }
  };

  chatTranscript.renderMessages(page.messages, false);

  // Reconnect to an in-flight reply if the page loaded mid-run.
  if (page.run_id && activeChatID) {
    setBusy(true);
    chatTranscript.startRun(activeChatID, page.run_id);
  }

  return () => {
    disposed = true;
    chatTranscript.dispose();
  };
}
