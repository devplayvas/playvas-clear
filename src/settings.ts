// User preferences kept in the browser storage of the application window.

export type Language = "system" | "ko" | "en";
export type Theme = "system" | "light" | "dark";

const LANGUAGE = "playvas-clear.language";
const THEME = "playvas-clear.theme";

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

/** Applies the chosen theme; "system" leaves the choice to the operating system. */
export function applyTheme() {
  const value = theme();
  if (value === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = value;
}
