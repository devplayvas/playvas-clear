// Whether a newer version is published: asked of the application at most
// once a day, and only while the setting is on. The answer is kept so that
// the title bar can show it from the start of the next run.
import { backend } from "./api";

export type Newer = { version: string; tag: string };

const SETTING = "playvas-clear.update-check";
const KEPT = "playvas-clear.update";
/** Sent when the setting changes, for the title bar to follow. */
export const UPDATE_CHANGED = "playvas-clear.update-changed";
const DAY = 24 * 60 * 60 * 1000;

type Kept = { for: string; checked: number; newer: Newer | null };

export function checking(): boolean {
  try {
    return localStorage.getItem(SETTING) !== "off";
  } catch {
    return true;
  }
}

export function setChecking(on: boolean) {
  try {
    localStorage.setItem(SETTING, on ? "on" : "off");
  } catch {
    // Storage may be unavailable; the choice then lasts for this run only.
  }
  window.dispatchEvent(new Event(UPDATE_CHANGED));
}

function isNewer(value: unknown): value is Newer {
  const found = value as Newer | null;
  return typeof found?.version === "string" && typeof found?.tag === "string";
}

function kept(): Kept | null {
  try {
    const value = JSON.parse(localStorage.getItem(KEPT) ?? "null") as Kept | null;
    if (typeof value?.for !== "string" || typeof value.checked !== "number") return null;
    return { for: value.for, checked: value.checked, newer: isNewer(value.newer) ? value.newer : null };
  } catch {
    return null;
  }
}

function keep(value: Kept) {
  try {
    localStorage.setItem(KEPT, JSON.stringify(value));
  } catch {
    // Asked again next time.
  }
}

let asking: Promise<Newer | null> | null = null;

/**
 * A newer version than `current`, or null. Asks the application when the
 * last answer is a day old, was given to another version of this program,
 * or lies in the future; otherwise the last answer is used. A failure is
 * kept like an answer, so that it is tried again the next day.
 */
export function newerVersion(current: string, now = Date.now()): Promise<Newer | null> {
  if (!checking()) return Promise.resolve(null);
  const last = kept();
  const same = last?.for === current;
  if (last && same && last.checked <= now && now - last.checked < DAY) return Promise.resolve(last.newer);
  asking ??= backend
    .then((api) => api.updateCheck())
    .then(
      (newer) => {
        const found = isNewer(newer) ? newer : null;
        keep({ for: current, checked: now, newer: found });
        return found;
      },
      (error: unknown) => {
        if (error === "lab") return null;
        const previous = same ? (last?.newer ?? null) : null;
        keep({ for: current, checked: now, newer: previous });
        return previous;
      },
    )
    .finally(() => {
      asking = null;
    });
  return asking;
}

/**
 * Asks right now, whatever the last answer and the setting say. The answer
 * is kept and the title bar told, as for an answer asked for on its own.
 */
export function checkNow(current: string): Promise<Newer | null | "failed"> {
  return backend
    .then((api) => api.updateCheck())
    .then(
      (newer) => {
        const found = isNewer(newer) ? newer : null;
        keep({ for: current, checked: Date.now(), newer: found });
        window.dispatchEvent(new Event(UPDATE_CHANGED));
        return found;
      },
      () => "failed" as const,
    );
}
