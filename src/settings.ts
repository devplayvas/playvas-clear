// User preferences kept in the browser storage of the application window.

export type Language = "system" | "ko" | "en";
export type Theme = "system" | "light" | "dark";
/** The look of the application: colours, density and the shape of the menu. */
export type Style = "ocean" | "graphite";

const LANGUAGE = "playvas-clear.language";
const THEME = "playvas-clear.theme";
const STYLE = "playvas-clear.style";

function read<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const value = localStorage.getItem(key);
    return allowed.includes(value as T) ? (value as T) : fallback;
  } catch {
    return fallback;
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage may be unavailable; the choice then lasts for this run only.
  }
}

export function language(): Language {
  return read(LANGUAGE, ["system", "ko", "en"] as const, "system");
}

export function setLanguage(value: Language) {
  write(LANGUAGE, value);
}

export function theme(): Theme {
  return read(THEME, ["system", "light", "dark"] as const, "system");
}

export function setTheme(value: Theme) {
  write(THEME, value);
  applyTheme();
}

export function style(): Style {
  return read(STYLE, ["ocean", "graphite"] as const, "ocean");
}

export function setStyle(value: Style) {
  write(STYLE, value);
  applyTheme();
}

let watching = false;

/**
 * Applies the chosen look. The style sheet only ever sees a style and
 * "light" or "dark": with "system" the choice of the operating system is
 * resolved here and followed when it changes.
 */
export function applyTheme() {
  const system = window.matchMedia("(prefers-color-scheme: dark)");
  if (!watching) {
    watching = true;
    system.addEventListener("change", applyTheme);
  }
  const value = theme();
  const root = document.documentElement;
  root.dataset.mode = value === "system" ? (system.matches ? "dark" : "light") : value;
  root.dataset.style = style();
}

const QUICK = "playvas-clear.quick";
const FAVORITES = "playvas-clear.favorites";
/** At most this many favorite folders. */
export const FAVORITE_LIMIT = 30;
/** The first favorites are reached with the keys 1 to this. */
export const FAVORITE_KEYS = 9;

function paths(raw: string | null): string[] | null {
  if (raw === null) return null;
  try {
    const value: unknown = JSON.parse(raw);
    return Array.isArray(value) ? [...new Set(value.filter((path): path is string => typeof path === "string"))] : null;
  } catch {
    return null;
  }
}

function stored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** The favorite folders in their order, or null before they were first set. */
export function favoriteFolders(): string[] | null {
  return paths(stored(FAVORITES))?.slice(0, FAVORITE_LIMIT) ?? null;
}

export function setFavoriteFolders(list: string[]) {
  try {
    localStorage.setItem(FAVORITES, JSON.stringify([...new Set(list)].slice(0, FAVORITE_LIMIT)));
    // The quick move folders of version 0.3 now live among the favorites; kept until they are stored there.
    localStorage.removeItem(QUICK);
  } catch {
    // Storage may be unavailable; the choice then lasts for this run only.
  }
}

/** The quick move folders kept by version 0.3, taken into the favorites once. */
export function oldQuickFolders(): string[] {
  return paths(stored(QUICK)) ?? [];
}

const TABS = "playvas-clear.tabs";
/** At most this many tabs in each pane of the folder organizer. */
export const TAB_LIMIT = 10;
export interface SavedTabs {
  paths: string[];
  at: number;
}

/** The tabs of the two panes of the folder organizer, as they were left. */
export function savedTabs(): [SavedTabs, SavedTabs] | null {
  try {
    const value: unknown = JSON.parse(stored(TABS) ?? "null");
    if (!Array.isArray(value) || value.length !== 2) return null;
    const sets = value.map((set: { paths?: unknown; at?: unknown }) => {
      const paths = Array.isArray(set?.paths) ? set.paths.filter((path): path is string => typeof path === "string" && path.length > 0).slice(0, TAB_LIMIT) : [];
      const at = typeof set?.at === "number" && Number.isInteger(set.at) ? Math.min(Math.max(set.at, 0), paths.length - 1) : 0;
      return { paths, at };
    });
    return sets.every((set) => set.paths.length > 0) ? [sets[0], sets[1]] : null;
  } catch {
    return null;
  }
}

export function setSavedTabs(tabs: [SavedTabs, SavedTabs]) {
  write(TABS, JSON.stringify(tabs));
}
