export interface NavLink {
  label: string;
  href: string;
}

export interface NavOptions {
  title: string;
  back?: NavLink;
  links?: NavLink[];
  actions?: HTMLElement[];
  status?: HTMLElement;
}

export function createNav(options: NavOptions): HTMLElement {
  const header = document.createElement("header");
  header.className = "nav";
  if (options.back) {
    const back = document.createElement("a");
    back.href = options.back.href;
    back.textContent = `← ${options.back.label}`;
    header.append(back);
  }
  const title = document.createElement("h1");
  title.textContent = options.title;
  header.append(title);
  for (const link of options.links ?? []) {
    const anchor = document.createElement("a");
    anchor.href = link.href;
    anchor.textContent = link.label;
    header.append(anchor);
  }
  for (const action of options.actions ?? []) header.append(action);
  if (options.status) header.append(options.status);
  const settings = document.createElement("a");
  settings.href = "#/settings";
  settings.textContent = "Settings";
  header.append(settings);
  return header;
}

export function setRunStatus(element: HTMLElement, text: string): void {
  element.textContent = text;
}

export function sceneHref(storyId: number, sceneId?: number): string {
  return sceneId
    ? `#/stories/${storyId}/scene/${sceneId}`
    : `#/stories/${storyId}`;
}
