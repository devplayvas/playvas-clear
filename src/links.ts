import type { Program, StartupEntry } from "./api";

const lower = (text: string) => text.trim().toLowerCase();

/** A folder path in lower case with one separator at its end. */
function folder(path: string): string {
  const text = lower(path).replace(/\//g, "\\");
  return text.endsWith("\\") ? text : `${text}\\`;
}

/** Folders that hold many programs; a program's own folder lies below them. */
const SHARED = new Set(["program files", "program files (x86)", "programdata", "windows", "common files", "appdata", "local", "roaming", "locallow", "programs", "temp", "users", "documents", "downloads", "desktop"]);

/** Whether a folder, as `folder` writes it, is a drive root or one shared by many programs, such as an account folder. */
function shared(base: string): boolean {
  const parts = base.split("\\").filter(Boolean);
  if (parts.length < 2) return true;
  if (parts[1] === "users" && parts.length <= 3) return true;
  return SHARED.has(parts[parts.length - 1]);
}

/**
 * The file of the entry lies in the install location of the program, or in
 * the folder of its uninstaller if it registers no location. A drive root or
 * a folder shared by many programs does not count.
 */
function inside(program: Program, entry: StartupEntry, deep = false): boolean {
  const own = program.location ?? program.folder;
  if (!own || !entry.path) return false;
  const base = folder(own);
  // Deep: not right below a shared folder, where a folder may be the
  // publisher's, such as `Program Files\Maker` or `AppData\Roaming\Maker`.
  if (deep && shared(`${base.split("\\").filter(Boolean).slice(0, -1).join("\\")}\\`)) return false;
  return !shared(base) && lower(entry.path).replace(/\//g, "\\").startsWith(base);
}

/** The program is registered under the name of the entry followed by a version or nothing. */
function named(program: Program, entry: StartupEntry): boolean {
  const name = lower(entry.name);
  const registered = lower(program.name);
  if (name.length < 3 || !registered.startsWith(name)) return false;
  const next = registered.charAt(name.length);
  return next === "" || !/[\p{L}\p{N}]/u.test(next);
}

/**
 * Whether a startup entry belongs to an installed program: its file lies in
 * the folder of the program, or the program is registered under the name of
 * the entry followed by a version or nothing.
 */
export function belongs(program: Program, entry: StartupEntry): boolean {
  return inside(program, entry) || named(program, entry);
}

/**
 * Like `belongs`, but a folder counts only if it lies deep enough to be the
 * program's own, not one its publisher shares among products. What is
 * checked before the user looks goes by this.
 */
export function surelyBelongs(program: Program, entry: StartupEntry): boolean {
  return inside(program, entry, true) || named(program, entry);
}

/** The startup entries of a program. */
export function entriesOf(program: Program, entries: StartupEntry[]): StartupEntry[] {
  return entries.filter((entry) => belongs(program, entry));
}

/** The program a startup entry belongs to, preferring the one whose location holds its file. */
export function programOf(entry: StartupEntry, programs: Program[]): Program | null {
  const owners = programs.filter((program) => belongs(program, entry));
  return owners.find((program) => inside(program, entry)) ?? owners[0] ?? null;
}
