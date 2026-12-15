import type { TraceEntry } from "../types";
import { traceEntryElement } from "./trace";

export interface MessageLike {
  id: number;
  role: string;
  content: string;
  trace?: TraceEntry[];
}

export function chatMessageElement(message: MessageLike): HTMLLIElement {
  const li = document.createElement("li");
  li.className = `chat-msg chat-${message.role}`;
  if (message.id) li.dataset.id = String(message.id);
  const role = document.createElement("div");
  role.className = "chat-role";
  role.textContent = message.role === "user" ? "You" : "Assistant";
  const text = document.createElement("div");
  text.className = "chat-text";
  text.textContent = message.content;
  li.append(role, text);
  if (message.role === "user") {
    const edit = document.createElement("button");
    edit.type = "button";
    edit.className = "chat-edit secondary";
    edit.textContent = "Edit";
    edit.dataset.id = message.id ? String(message.id) : "";
    li.append(edit);
  } else if (message.trace && message.trace.length > 0) {
    const tools = document.createElement("details");
    tools.className = "chat-tools";
    const summary = document.createElement("summary");
    summary.textContent = "Activity";
    const list = document.createElement("ol");
    list.className = "chat-trace";
    for (const entry of message.trace) {
      list.append(traceEntryElement(entry));
    }
    tools.append(summary, list);
    li.append(tools);
  }
  return li;
}

export interface LiveAssistantView {
  element: HTMLLIElement;
  setContent(content: string): void;
  appendContent(text: string): void;
  setLog(entries: TraceEntry[]): void;
  appendTrace(entry: TraceEntry): void;
}

export function createLiveAssistant(): LiveAssistantView {
  const li = document.createElement("li");
  li.className = "chat-msg chat-assistant chat-live";
  const role = document.createElement("div");
  role.className = "chat-role";
  role.textContent = "Assistant";
  const text = document.createElement("div");
  text.className = "chat-text";
  const tools = document.createElement("details");
  tools.className = "chat-tools";
  tools.hidden = true;
  const summary = document.createElement("summary");
  summary.textContent = "Activity";
  const list = document.createElement("ol");
  list.className = "chat-trace";
  tools.append(summary, list);
  li.append(role, text, tools);
  return {
    element: li,
    setContent(content) {
      if (content) text.textContent = content;
    },
    appendContent(delta) {
      text.textContent += delta;
    },
    setLog(entries) {
      list.replaceChildren(...entries.map(traceEntryElement));
      tools.hidden = entries.length === 0;
    },
    appendTrace(entry) {
      list.append(traceEntryElement(entry));
      tools.hidden = false;
    },
  };
}
