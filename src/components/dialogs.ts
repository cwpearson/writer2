function overlay(): HTMLDivElement {
  const backdrop = document.createElement("div");
  backdrop.className = "dialog-backdrop";
  backdrop.setAttribute("role", "presentation");
  return backdrop;
}

function dialogCard(title: string): HTMLDivElement {
  const card = document.createElement("div");
  card.className = "dialog";
  card.setAttribute("role", "dialog");
  card.setAttribute("aria-modal", "true");
  const heading = document.createElement("h2");
  heading.textContent = title;
  card.append(heading);
  return card;
}

function mount(backdrop: HTMLDivElement, card: HTMLDivElement): () => void {
  backdrop.append(card);
  document.body.append(backdrop);
  const previous = document.activeElement as HTMLElement | null;
  requestAnimationFrame(() => {
    card
      .querySelector<HTMLElement>(
        "input, textarea, button.primary, button:not(.secondary)",
      )
      ?.focus();
  });
  return () => {
    backdrop.remove();
    previous?.focus?.();
  };
}

function button(
  label: string,
  className: string,
  onClick: () => void,
): HTMLButtonElement {
  const element = document.createElement("button");
  element.type = "button";
  element.textContent = label;
  element.className = className;
  element.onclick = onClick;
  return element;
}

export function showAlert(message: string, title = "Writer"): Promise<void> {
  return new Promise((resolve) => {
    const backdrop = overlay();
    const card = dialogCard(title);
    const text = document.createElement("p");
    text.className = "dialog-message";
    text.textContent = message;
    const actions = document.createElement("div");
    actions.className = "dialog-actions";
    let done = false;
    let cleanup = () => {};
    const finish = () => {
      if (done) return;
      done = true;
      document.removeEventListener("keydown", onKey);
      cleanup();
      resolve();
    };
    actions.append(button("OK", "primary", finish));
    card.append(text, actions);
    cleanup = mount(backdrop, card);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" || event.key === "Enter") {
        event.preventDefault();
        finish();
      }
    };
    document.addEventListener("keydown", onKey);
  });
}

export function askConfirm(
  message: string,
  confirmLabel = "Continue",
  title = "Writer",
): Promise<boolean> {
  return new Promise((resolve) => {
    const backdrop = overlay();
    const card = dialogCard(title);
    const text = document.createElement("p");
    text.className = "dialog-message";
    text.textContent = message;
    const actions = document.createElement("div");
    actions.className = "dialog-actions";
    let done = false;
    let cleanup = () => {};
    const finish = (value: boolean) => {
      if (done) return;
      done = true;
      document.removeEventListener("keydown", onKey);
      cleanup();
      resolve(value);
    };
    const cancel = button("Cancel", "secondary", () => finish(false));
    const accept = button(confirmLabel, "primary", () => finish(true));
    actions.append(cancel, accept);
    card.append(text, actions);
    cleanup = mount(backdrop, card);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        finish(false);
      } else if (event.key === "Enter") {
        event.preventDefault();
        finish(true);
      }
    };
    document.addEventListener("keydown", onKey);
  });
}

export function askText(
  message: string,
  initialValue = "",
  options: {
    title?: string;
    placeholder?: string;
    confirmLabel?: string;
    autocorrect?: boolean;
  } = {},
): Promise<string | null> {
  return new Promise((resolve) => {
    const backdrop = overlay();
    const card = dialogCard(options.title ?? "Writer");
    const label = document.createElement("p");
    label.className = "dialog-message";
    label.textContent = message;
    const input = document.createElement("input");
    input.className = "dialog-input";
    input.type = "text";
    input.value = initialValue;
    if (options.autocorrect === false) {
      input.setAttribute("autocorrect", "off");
      input.setAttribute("autocapitalize", "off");
      input.spellcheck = false;
    }
    if (options.placeholder) input.placeholder = options.placeholder;
    const actions = document.createElement("div");
    actions.className = "dialog-actions";
    let done = false;
    let cleanup = () => {};
    const finish = (value: string | null) => {
      if (done) return;
      done = true;
      document.removeEventListener("keydown", onKey);
      cleanup();
      resolve(value);
    };
    const cancel = button("Cancel", "secondary", () => finish(null));
    const accept = button(options.confirmLabel ?? "OK", "primary", () =>
      finish(input.value),
    );
    actions.append(cancel, accept);
    card.append(label, input, actions);
    cleanup = mount(backdrop, card);
    input.focus();
    input.select();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        finish(null);
      } else if (event.key === "Enter") {
        event.preventDefault();
        finish(input.value);
      }
    };
    document.addEventListener("keydown", onKey);
  });
}
