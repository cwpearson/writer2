import { open, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, errorMessage } from "../api";
import type { AppContext } from "../main";
import { createNav } from "../components/nav";
import type { Settings } from "../types";
import { askConfirm, showAlert } from "../components/dialogs";

function exportFilename(): string {
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  return `writer2-${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}-export.zip`;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value >= 10 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

function field(
  labelText: string,
  input: HTMLInputElement | HTMLSelectElement,
  hint?: string,
): HTMLElement {
  const wrap = document.createElement("label");
  wrap.className = "settings-field";
  const label = document.createElement("span");
  label.textContent = labelText;
  wrap.append(label, input);
  if (hint) {
    const help = document.createElement("small");
    help.textContent = hint;
    wrap.append(help);
  }
  return wrap;
}

export async function renderSettings(
  root: HTMLElement,
  _route: unknown,
  ctx: AppContext,
): Promise<() => void> {
  document.title = "Settings — Writer";
  const settings = await api.getSettings();
  const main = document.createElement("main");
  main.className = "home settings";
  main.append(
    createNav({
      title: "Settings",
      back: { label: "Stories", href: "#/" },
    }),
  );

  const form = document.createElement("form");
  form.className = "settings-form";

  const key = document.createElement("input");
  key.type = "text";
  key.autocomplete = "off";
  key.spellcheck = false;
  key.value = settings.openrouter_api_key;
  key.placeholder = "sk-or-…";

  const model = document.createElement("input");
  model.value = settings.openrouter_model;
  const whatsNextModel = document.createElement("input");
  whatsNextModel.value = settings.whats_next_model;
  const chatModel = document.createElement("input");
  chatModel.value = settings.chat_model;

  const reasoning = document.createElement("select");
  for (const value of ["off", "low", "medium", "high", "default"]) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent = value;
    reasoning.append(option);
  }
  reasoning.value = settings.reasoning_effort || "low";

  const dataCollection = document.createElement("select");
  for (const value of ["deny", "allow"]) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent = value;
    dataCollection.append(option);
  }
  dataCollection.value = settings.data_collection || "deny";

  const zdr = document.createElement("input");
  zdr.type = "checkbox";
  zdr.checked = settings.zdr;

  const maxTurns = document.createElement("input");
  maxTurns.type = "number";
  maxTurns.min = "1";
  maxTurns.value = String(settings.max_turns);
  const chatTurns = document.createElement("input");
  chatTurns.type = "number";
  chatTurns.min = "1";
  chatTurns.value = String(settings.chat_max_turns);
  const turnsPerScene = document.createElement("input");
  turnsPerScene.type = "number";
  turnsPerScene.min = "1";
  turnsPerScene.value = String(settings.turns_per_scene);
  const timeout = document.createElement("input");
  timeout.type = "number";
  timeout.min = "1";
  timeout.value = String(settings.request_timeout_seconds);

  form.append(
    field("OpenRouter API key", key, "AI features appear when a key is set. Stored locally in config.json."),
    field("Harness model", model),
    field("What's Next model", whatsNextModel),
    field("Chat model", chatModel),
    field("Reasoning effort", reasoning),
    field("Data collection", dataCollection),
    field("Require zero data retention", zdr),
    field("Minimum harness turns", maxTurns),
    field("Chat turn budget", chatTurns),
    field("Turns per scene", turnsPerScene),
    field("Request timeout (seconds)", timeout),
  );

  const actions = document.createElement("div");
  actions.className = "settings-actions";
  const save = document.createElement("button");
  save.type = "submit";
  save.textContent = "Save settings";
  const reveal = document.createElement("button");
  reveal.type = "button";
  reveal.className = "secondary";
  reveal.textContent = "Reveal data folder";
  reveal.onclick = async () => {
    try {
      await api.revealDataFolder();
    } catch (error) {
      void showAlert(errorMessage(error));
    }
  };
  const status = document.createElement("span");
  status.setAttribute("role", "status");

  const exportData = document.createElement("button");
  exportData.type = "button";
  exportData.className = "secondary";
  exportData.textContent = "Export data…";
  exportData.title =
    "Save a zip containing writer.db, media, and config.json (including your API key)";
  exportData.onclick = async () => {
    exportData.disabled = true;
    try {
      const selected = await saveDialog({
        defaultPath: exportFilename(),
        filters: [{ name: "Zip archive", extensions: ["zip"] }],
      });
      if (!selected) {
        status.textContent = "";
        return;
      }
      const destination = selected.toLowerCase().endsWith(".zip")
        ? selected
        : `${selected}.zip`;
      status.textContent = "Exporting…";
      const result = await api.exportData(destination);
      status.textContent = `Export saved (${formatBytes(result.bytes)})`;
    } catch (error) {
      const message = errorMessage(error);
      status.textContent = message;
      void showAlert(message);
    } finally {
      exportData.disabled = false;
    }
  };

  const importData = document.createElement("button");
  importData.type = "button";
  importData.className = "secondary";
  importData.textContent = "Import data…";
  importData.title = "Replace all local data with a previous export";
  importData.onclick = async () => {
    importData.disabled = true;
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Zip archive", extensions: ["zip"] }],
      });
      if (typeof selected !== "string") {
        status.textContent = "";
        return;
      }
      const confirmed = await askConfirm(
        "Importing will replace all stories, media, snapshots, AI data, and settings (including your API key). This cannot be undone.\n\nContinue?",
        "Import",
        "Import data",
      );
      if (!confirmed) {
        status.textContent = "";
        return;
      }
      status.textContent = "Importing…";
      await api.importData(selected);
      await showAlert("Import complete. Writer will reload with the imported data.");
      window.location.reload();
    } catch (error) {
      const message = errorMessage(error);
      status.textContent = message;
      void showAlert(message);
    } finally {
      importData.disabled = false;
    }
  };

  actions.append(save, reveal, exportData, importData, status);
  form.append(actions);

  const info = document.createElement("p");
  info.className = "settings-info";
  info.textContent = `Data folder: ${ctx.bootstrap.data_dir} · Version ${ctx.bootstrap.version}`;
  form.append(info);

  form.onsubmit = async (event) => {
    event.preventDefault();
    const next: Settings = {
      openrouter_api_key: key.value,
      openrouter_model: model.value,
      whats_next_model: whatsNextModel.value,
      chat_model: chatModel.value,
      reasoning_effort: reasoning.value,
      data_collection: dataCollection.value,
      zdr: zdr.checked,
      max_turns: Number(maxTurns.value),
      chat_max_turns: Number(chatTurns.value),
      turns_per_scene: Number(turnsPerScene.value),
      request_timeout_seconds: Number(timeout.value),
    };
    save.disabled = true;
    status.textContent = "Saving…";
    try {
      await api.saveSettings(next);
      await ctx.refreshBootstrap();
      status.textContent = "Saved";
    } catch (error) {
      status.textContent = errorMessage(error);
    } finally {
      save.disabled = false;
    }
  };

  main.append(form);
  root.append(main);
  return () => {};
}
