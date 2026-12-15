import { api, errorMessage } from "../api";
import type { ChatMessageView, ChatTranscript } from "../types";
import { setRunStatus } from "../components/nav";
import { connectRun } from "../components/trace";
import {
  chatMessageElement,
  createLiveAssistant,
} from "../components/chatMessage";
import type { MessageLike } from "../components/chatMessage";

export interface ChatTranscriptOptions {
  storyId: number;
  transcript: HTMLOListElement;
  runStatusEl: HTMLElement;
  getActiveChatId: () => number | null;
  isBusy: () => boolean;
  setBusy: (busy: boolean) => void;
  onChatRefreshed: (chat: ChatTranscript) => void;
}

/**
 * Owns the chat transcript DOM, live assistant streaming, transcript refreshes,
 * and inline user-message editing.
 */
export class ChatTranscriptController {
  #options: ChatTranscriptOptions;
  #transcript: HTMLOListElement;
  #disposed = false;
  #stopRun: (() => void) | undefined;

  constructor(options: ChatTranscriptOptions) {
    this.#options = options;
    this.#transcript = options.transcript;
    this.#transcript.addEventListener("click", this.#onTranscriptClick);
  }

  #scrollToBottom(): void {
    window.scrollTo(0, document.body.scrollHeight);
  }

  renderMessages(messages: ChatMessageView[], scroll = true): void {
    this.#transcript.replaceChildren(...messages.map(chatMessageElement));
    if (scroll) this.#scrollToBottom();
  }

  appendMessage(message: MessageLike): void {
    this.#transcript.append(chatMessageElement(message));
    this.#scrollToBottom();
  }

  async #refresh(chatID: number): Promise<void> {
    try {
      const data = await api.getChatTranscript(
        this.#options.storyId,
        chatID,
      );
      if (this.#disposed) return;
      this.renderMessages(data.messages);
      this.#options.onChatRefreshed(data);
    } catch {
      // Keep the optimistic/live view in place if the refresh fails.
    }
  }

  // stream renders a run's assistant reply as it arrives, then refreshes the
  // transcript from the server so the persisted message is shown verbatim.
  startRun(chatID: number, runID: string): void {
    this.#stopRun?.();
    const live = createLiveAssistant();
    this.#transcript.append(live.element);
    this.#scrollToBottom();
    const { runStatusEl } = this.#options;
    setRunStatus(runStatusEl, "Thinking…");
    this.#stopRun = connectRun(this.#options.storyId, runID, {
      onSnapshot: (run) => {
        if (run.content) live.setContent(run.content);
        live.setLog(run.log);
        setRunStatus(runStatusEl, run.status);
      },
      onDelta: (text) => {
        live.appendContent(text);
        this.#scrollToBottom();
      },
      onTrace: (entry) => {
        live.appendTrace(entry);
        this.#scrollToBottom();
      },
      onDone: (run) => {
        setRunStatus(
          runStatusEl,
          run.status === "failed" ? run.error || "failed" : "done",
        );
        void this.#refresh(chatID).finally(() => {
          if (!this.#disposed) this.#options.setBusy(false);
        });
      },
      onError: () => {
        setRunStatus(runStatusEl, "Connection lost");
        void this.#refresh(chatID).finally(() => {
          if (!this.#disposed) this.#options.setBusy(false);
        });
      },
    });
  }

  #removeAfter(node: Element): void {
    let next = node.nextElementSibling;
    while (next) {
      const following = next.nextElementSibling;
      next.remove();
      next = following;
    }
  }

  #beginEdit(li: HTMLElement): void {
    const id = Number(li.dataset.id);
    if (!id) return;
    const text = li.querySelector<HTMLElement>(".chat-text")?.textContent ?? "";
    li.replaceChildren();
    const textarea = document.createElement("textarea");
    textarea.className = "chat-edit-input";
    textarea.value = text;
    const actions = document.createElement("div");
    actions.className = "chat-edit-actions";
    const save = document.createElement("button");
    save.type = "button";
    save.textContent = "Save & resend";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "secondary";
    cancel.textContent = "Cancel";
    actions.append(save, cancel);
    li.append(textarea, actions);
    textarea.focus();
    cancel.onclick = () => {
      const activeChatID = this.#options.getActiveChatId();
      if (activeChatID) void this.#refresh(activeChatID);
    };
    save.onclick = async () => {
      const content = textarea.value.trim();
      const chatID = this.#options.getActiveChatId();
      if (!content || !chatID || this.#options.isBusy()) return;
      this.#options.setBusy(true);
      setRunStatus(this.#options.runStatusEl, "Updating…");
      try {
        const response = await api.editChatMessage(
          this.#options.storyId,
          chatID,
          id,
          content,
        );
        if (this.#disposed) return;
        this.#removeAfter(li);
        this.startRun(chatID, response.run_id);
      } catch (error) {
        if (this.#disposed) return;
        setRunStatus(this.#options.runStatusEl, errorMessage(error));
        this.#options.setBusy(false);
      }
    };
  }

  #onTranscriptClick = (event: MouseEvent): void => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const button = target.closest<HTMLButtonElement>(".chat-edit");
    if (!button || this.#options.isBusy()) return;
    const li = button.closest<HTMLElement>(".chat-msg");
    if (li) this.#beginEdit(li);
  };

  dispose(): void {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#stopRun?.();
    this.#stopRun = undefined;
    this.#transcript.removeEventListener("click", this.#onTranscriptClick);
  }
}
