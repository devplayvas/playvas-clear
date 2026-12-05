// Lists of a scan saved for spreadsheets. They are written to the Downloads
// folder by the application and sent nowhere.
import { day, size } from "./format";
import { t } from "./i18n";
import type { TextKey } from "./i18n";

export type Value = string | number;

/** What a list on screen hands over to be saved. */
export interface Sheet {
  /** Part of the file name: which list it is. */
  title: TextKey;
  /** The scanned location or locations, for the file name. */
  drive: string;
  header: string[];
  rows: Value[][];
}

export const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

/** A cell as a spreadsheet reads it back: quoted when needed, and text that would start a formula kept as text. */
export function cell(value: Value): string {
  if (typeof value === "number") return String(value);
  const text = /^[=+\-@\t\r]/.test(value) ? `'${value}` : value;
  return /[",\r\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

export function csv(header: string[], rows: Value[][]): string {
  return [header, ...rows].map((row) => row.map(cell).join(",")).join("\r\n") + "\r\n";
}

/** The columns every list has. */
export const fileHeader = (): string[] => [t("pathColumn"), t("name"), t("sizeBytes"), t("size"), t("modified"), t("sortKind")];

export const fileRow = (path: string, name: string, bytes: number, modified: number, kind: number): Value[] => [path, name, bytes, size(bytes), day(modified), t(KIND_NAMES[kind] ?? "kindOther")];

/** `PlayvasClear_<list>_<drive>_<YYYYMMDD-HHMM>.csv`, in the language of the screen. */
export function exportName(title: TextKey, drive: string, now = new Date()): string {
  const two = (value: number) => String(value).padStart(2, "0");
  const stamp = `${now.getFullYear()}${two(now.getMonth() + 1)}${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}`;
  const letters = drive.replace(/[^A-Za-z0-9]/g, "");
  return ["PlayvasClear", t(title).replace(/[^\p{L}\p{N}]/gu, ""), letters, stamp].filter(Boolean).join("_") + ".csv";
}
