type Flush = () => Promise<void>;

let activeFlush: Flush | undefined;

/**
 * Registers the mounted page's save flush. Route changes and app quit await it
 * before tearing the page down. Pass undefined when the page is disposed.
 */
export function registerFlush(flush: Flush | undefined): void {
  activeFlush = flush;
}

/** Flushes pending edits for the mounted page, if it has any. */
export async function flushBeforeLeave(): Promise<void> {
  if (activeFlush) await activeFlush();
}
