const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Human-readable size with binary multiples, e.g. "12.3 GB". */
export function size(bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${UNITS[unit]}`;
}

export function count(value: number): string {
  return value.toLocaleString();
}

export function percent(part: number, whole: number): number {
  return whole > 0 ? Math.min(100, Math.max(0, (part / whole) * 100)) : 0;
}

/** Calendar date of a time given in seconds since the Unix epoch. */
export function day(seconds: number): string {
  if (!seconds) return "";
  const date = new Date(seconds * 1000);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

/** The folder a Windows path lies in; a drive keeps its root (`C:\\`). */
export function parentOf(path: string): string {
  const at = path.lastIndexOf("\\");
  return at <= 2 ? path.slice(0, 3) : path.slice(0, at);
}
