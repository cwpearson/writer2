export type Route =
  | { name: "home" }
  | { name: "settings" }
  | { name: "story"; storyId: number; sceneId?: number }
  | { name: "characters"; storyId: number }
  | { name: "plot"; storyId: number }
  | { name: "whatsnext"; storyId: number }
  | { name: "snapshots"; storyId: number }
  | { name: "chat"; storyId: number; chatId?: number };

export function parseRoute(hash = location.hash): Route {
  const path = hash.replace(/^#\/?/, "").replace(/\/$/, "");
  if (path === "" || path === "home") return { name: "home" };
  if (path === "settings") return { name: "settings" };
  const parts = path.split("/");
  if (parts[0] !== "stories" || !parts[1]) return { name: "home" };
  const storyId = Number(parts[1]);
  if (!Number.isFinite(storyId) || storyId <= 0) return { name: "home" };
  switch (parts[2]) {
    case undefined:
      return { name: "story", storyId };
    case "scene":
      return {
        name: "story",
        storyId,
        sceneId: parts[3] ? Number(parts[3]) : undefined,
      };
    case "characters":
      return { name: "characters", storyId };
    case "plot":
      return { name: "plot", storyId };
    case "whats-next":
      return { name: "whatsnext", storyId };
    case "snapshots":
      return { name: "snapshots", storyId };
    case "chat":
      return {
        name: "chat",
        storyId,
        chatId: parts[3] ? Number(parts[3]) : undefined,
      };
    default:
      return { name: "story", storyId };
  }
}

export function storyPath(storyId: number, sceneId?: number): string {
  return sceneId
    ? `#/stories/${storyId}/scene/${sceneId}`
    : `#/stories/${storyId}`;
}

export function navigate(path: string): void {
  if (location.hash === path) {
    window.dispatchEvent(new Event("hashchange"));
  } else {
    location.hash = path;
  }
}

export function currentRoute(): Route {
  return parseRoute();
}
