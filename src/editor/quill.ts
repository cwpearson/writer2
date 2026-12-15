import Quill from "quill";
import QuillResize from "quill-resize-module";
import { open } from "@tauri-apps/plugin-dialog";

import { api, errorMessage } from "../api";
import { showAlert } from "../components/dialogs";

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

export function buildToolbar(): HTMLElement {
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

export interface SceneEditors {
  body: Quill;
  notes: Quill;
}

export function createSceneEditors(
  bodyElement: HTMLElement,
  notesElement: HTMLElement,
  toolbarElement: HTMLElement,
  bodyContents: unknown,
  notesContents: unknown,
): SceneEditors {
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
  body.setContents(bodyContents as never);
  notes.setContents(notesContents as never);
  notes.clipboard.addMatcher(Node.ELEMENT_NODE, (_node, delta) => {
    const text = delta.ops
      .map((op: { insert?: unknown }) =>
        typeof op.insert === "string" ? op.insert : "",
      )
      .join("");
    return new Delta().insert(text) as never;
  });
  return { body, notes };
}

const IMAGE_EXTENSION =
  /\.(png|jpe?g|gif|webp|svg|bmp|avif|heic|heif|tiff?)$/i;

function isImageFile(file: File): boolean {
  if (file.type.startsWith("image/")) return true;
  if (file.type && file.type !== "application/octet-stream") return false;
  return IMAGE_EXTENSION.test(file.name) || !file.name;
}

async function uploadImageFiles(
  body: Quill,
  storyId: number,
  sceneId: number,
  at: number,
  length: number,
  files: File[],
): Promise<void> {
  let index = at;
  let pendingSelection = length;
  let inserted = false;
  for (const file of files) {
    if (!isImageFile(file)) continue;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const uploaded = await api.uploadSceneImageData(
        storyId,
        sceneId,
        bytes,
        file.type,
      );
      if (pendingSelection > 0) {
        body.deleteText(index, pendingSelection, "user");
        pendingSelection = 0;
      }
      body.insertEmbed(index, "image", uploaded.url, "user");
      index += 1;
      inserted = true;
    } catch (error) {
      void showAlert(errorMessage(error));
    }
  }
  if (inserted) body.setSelection(index);
}

export function attachImageUpload(
  body: Quill,
  storyId: number,
  sceneId: number,
): void {
  // Replace Quill's default paste handling, which only accepts PNG/JPEG and
  // embeds them inline as base64 data URLs. Upload pasted images to local
  // media instead so HEIC/TIFF from the macOS pasteboard are converted and
  // the scene delta stays small.
  const onPaste = (event: ClipboardEvent) => {
    const data = event.clipboardData;
    if (!data || data.files.length === 0) return;
    const files = Array.from(data.files).filter(isImageFile);
    if (files.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    event.stopImmediatePropagation();
    const range = body.getSelection(true);
    const at = range?.index ?? Math.max(0, body.getLength() - 1);
    const length = range?.length ?? 0;
    void uploadImageFiles(body, storyId, sceneId, at, length, files);
  };
  // Capture on the container so this runs before Quill's paste listener on
  // the inner editor root.
  body.container.addEventListener("paste", onPaste, true);

  const uploader = body.getModule("uploader") as
    | {
        upload: (
          range: { index: number; length: number },
          files: FileList | File[],
        ) => void;
      }
    | undefined;
  if (uploader) {
    uploader.upload = (range, files) => {
      void uploadImageFiles(
        body,
        storyId,
        sceneId,
        range.index,
        range.length,
        Array.from(files),
      );
    };
  }

  (
    body.getModule("toolbar") as {
      addHandler: (name: string, fn: () => void) => void;
    }
  ).addHandler("image", () => {
    void (async () => {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [
          {
            name: "Images",
            extensions: [
              "png",
              "jpg",
              "jpeg",
              "gif",
              "webp",
              "svg",
              "bmp",
              "avif",
              "heic",
              "heif",
              "tif",
              "tiff",
            ],
          },
        ],
      });
      if (!selected || Array.isArray(selected)) return;
      try {
        const uploaded = await api.uploadSceneImage(storyId, sceneId, selected);
        const at = body.getSelection(true)?.index ?? body.getLength();
        body.insertEmbed(at, "image", uploaded.url, "user");
        body.setSelection(at + 1);
      } catch (error) {
        void showAlert(errorMessage(error));
      }
    })();
  });
}
