// Access to the application core. Inside the application window the calls go
// to the Rust side; in a plain browser during development a mock stands in.

export interface Drive {
  root: string;
  label: string;
  file_system: string;
  total_bytes: number;
  free_bytes: number;
  kind: "fixed" | "removable" | "network" | "optical" | "other";
}

export interface ScanProgress {
  generation: number;
  drive: string;
  files: number;
  dirs: number;
  bytes: number;
  seconds: number;
}

export interface ScanDone {
  generation: number;
  /** The location as it was requested, e.g. `C:\\`. */
  drive: string;
  ok: boolean;
  cancelled: boolean;
  root: string;
  files: number;
  dirs: number;
  bytes: number;
  cloud_only_bytes: number;
  errors: number;
  /** `bytes` by file kind, indexed like `Kind` in the core. */
  kind_bytes: number[];
  seconds: number;
  /** Milliseconds since the Unix epoch at which the scan finished. */
  finished_at: number;
}

export interface Tile {
  /** Node id, or -1 for the tile that merges entries too small to draw. */
  id: number;
  /** Id of the tile this tile lies in; the shown directory for top-level tiles. */
  parent: number;
  /** The directory entered when the tile is opened; -1 for the merged tile. */
  enter: number;
  x: number;
  y: number;
  w: number;
  h: number;
  depth: number;
  size: number;
  name: string;
  dir: boolean;
  kind: number;
  unreadable: boolean;
  /** Seconds since the Unix epoch; for a folder the latest time below it. 0 if unknown. */
  modified: number;
}

export interface Entry {
  id: number;
  name: string;
  size: number;
  files: number;
  dir: boolean;
  link: boolean;
  cloud_only: boolean;
  /** The entry itself could not be read. */
  unreadable: boolean;
  /** Something below the entry could not be read. */
  partial: boolean;
  kind: number;
  /** Seconds since the Unix epoch; for a folder the latest time below it. 0 if unknown. */
  modified: number;
}

export interface Children {
  /** Name and size of the folder whose entries these are. */
  name: string;
  size: number;
  total: number;
  entries: Entry[];
}

export interface Advice {
  /** How the entry should be regarded. */
  level: "protected" | "cleanable" | "partly" | "personal" | "unknown";
  /** Why it is protected. */
  reason: string | null;
  /** Name of the cleanup rule that covers it. */
  rule: { ko: string; en: string } | null;
  /** A well-known entry, such as the page file. */
  known: string | null;
}

export interface Cleanable {
  id: number;
  name: { ko: string; en: string };
  path: string;
  size: number;
  files: number;
  level: "safe" | "review";
  /** The rule covers the folder as a whole, not only its older files. */
  whole: boolean;
}

export interface NodeInfo {
  entry: Entry;
  advice: Advice;
  path: string;
  crumbs: { id: number; name: string }[];
}

export interface Overview {
  /** The folders that best explain where the space went, largest first. */
  top: { id: number; path: string; size: number; kind: number }[];
  /** Folders that grew since the previous scan of the same drive. */
  growth: { path: string; before: number; after: number }[];
  /** When that previous scan finished, if there was one. */
  previous_at: number | null;
}

/** A file listed by the large files or duplicate files screen. */
export interface FoundFile {
  /** Scanned location the file was found in. */
  drive: string;
  name: string;
  /** Full path of the file, and of the folder it lies in. */
  path: string;
  folder: string;
  size: number;
  /** Seconds since the Unix epoch; 0 if unknown. */
  modified: number;
  kind: number;
  /** On the protected list. */
  protected: boolean;
}

/** Files with identical content. */
export interface DupeGroup {
  /** Size of each file, and what removing all but one would free. */
  size: number;
  reclaimable: number;
  kind: number;
  files: FoundFile[];
}

export interface Dupes {
  generation: number;
  drives: string[];
  cancelled: boolean;
  /** Files that could not be read or changed while they were compared. */
  skipped: number;
  /** Totals over all groups; `groups` holds the largest ones only. */
  total_groups: number;
  reclaimable: number;
  groups: DupeGroup[];
  seconds: number;
  finished_at: number;
}

export interface DupesProgress {
  generation: number;
  /** 0 while candidates are collected, 1 while first blocks are compared, 2 while whole files are. */
  step: number;
  read_bytes: number;
  total_bytes: number;
  seconds: number;
}

export interface Backend {
  drives(): Promise<Drive[]>;
  scanStart(drive: string): Promise<number>;
  scanCancel(): Promise<void>;
  /** Summaries of the scan results the core still holds. */
  results(): Promise<ScanDone[]>;
  overview(drive: string): Promise<Overview>;
  /** Folders cleanup rules cover at or below folder `within`, largest first. */
  cleanable(drive: string, within: number): Promise<Cleanable[]>;
  treemap(drive: string, root: number, width: number, height: number): Promise<Tile[]>;
  children(drive: string, id: number, limit: number): Promise<Children>;
  node(drive: string, id: number): Promise<NodeInfo>;
  onProgress(handler: (event: ScanProgress) => void): Promise<() => void>;
  onDone(handler: (event: ScanDone) => void): Promise<() => void>;
  reveal(path: string): Promise<void>;
  /** The largest files of a scanned drive, optionally of one kind only. */
  largeFiles(drive: string, kind: number | null): Promise<FoundFile[]>;
  /** Compares the files of scanned drives that are at least `minSize` bytes long. */
  dupesStart(drives: string[], minSize: number): Promise<number>;
  dupesCancel(): Promise<void>;
  /** The result of the last completed comparison, if there is one. */
  dupesResult(): Promise<Dupes | null>;
  onDupesProgress(handler: (event: DupesProgress) => void): Promise<() => void>;
  /** Called with the generation of a comparison that ended, completed or cancelled. */
  onDupesDone(handler: (generation: number) => void): Promise<() => void>;
}

export const insideApp = "__TAURI_INTERNALS__" in window;

async function tauriBackend(): Promise<Backend> {
  const { invoke } = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  return {
    drives: () => invoke("drives"),
    scanStart: (drive) => invoke("scan_start", { drive }),
    scanCancel: () => invoke("scan_cancel"),
    results: () => invoke("results"),
    overview: (drive) => invoke("overview", { drive }),
    cleanable: (drive, within) => invoke("cleanable", { drive, within }),
    treemap: (drive, root, width, height) => invoke("treemap", { drive, root, width, height }),
    children: (drive, id, limit) => invoke("children", { drive, id, limit }),
    node: (drive, id) => invoke("node", { drive, id }),
    onProgress: (handler) => listen<ScanProgress>("scan-progress", (event) => handler(event.payload)),
    onDone: (handler) => listen<ScanDone>("scan-done", (event) => handler(event.payload)),
    reveal: (path) => revealItemInDir(path),
    largeFiles: (drive, kind) => invoke("large_files", { drive, kind }),
    dupesStart: (drives, minSize) => invoke("dupes_start", { drives, minSize }),
    dupesCancel: () => invoke("dupes_cancel"),
    dupesResult: () => invoke("dupes_result"),
    onDupesProgress: (handler) => listen<DupesProgress>("dupes-progress", (event) => handler(event.payload)),
    onDupesDone: (handler) => listen<number>("dupes-done", (event) => handler(event.payload)),
  };
}

async function load(): Promise<Backend> {
  if (insideApp) return tauriBackend();
  if (import.meta.env.DEV) return (await import("./mock")).mockBackend();
  throw new Error("PlayvasClear must run inside its application window");
}

export const backend: Promise<Backend> = load();
