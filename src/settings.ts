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
