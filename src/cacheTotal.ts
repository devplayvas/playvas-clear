/** The bytes the last scan of the cache cleanup found, shared with the optimization screen. */
let total: number | null = null;
const CHANGED = "playvas-clear.cache-total";

export function cacheTotal(): number | null {
  return total;
}

export function setCacheTotal(bytes: number): void {
  total = bytes;
  window.dispatchEvent(new Event(CHANGED));
}

/** Calls `handler` whenever a new total is known; returns the function that stops it. */
export function onCacheTotal(handler: () => void): () => void {
  window.addEventListener(CHANGED, handler);
  return () => window.removeEventListener(CHANGED, handler);
}
