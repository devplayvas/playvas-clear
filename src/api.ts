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
  files: number;
  dirs: number;
  bytes: number;
  seconds: number;
}

export interface ScanDone {
  generation: number;
  ok: boolean;
  cancelled: boolean;
  root: string;
  files: number;
  dirs: number;
  bytes: number;
  cloud_only_bytes: number;
  errors: number;
  seconds: number;
}

export interface Tile {
  /** Node id, or -1 for the tile that merges entries too small to draw. */
  id: number;
  parent: number;
  x: number;
  y: number;
  w: number;
  h: number;
  depth: number;
  size: number;
  name: string;
  dir: boolean;
  kind: number;
  incomplete: boolean;
}

export interface Entry {
  id: number;
  name: string;
  size: number;
  files: number;
  dir: boolean;
  link: boolean;
  cloud_only: boolean;
  incomplete: boolean;
  kind: number;
}

export interface Children {
  total: number;
  entries: Entry[];
}

export interface NodeInfo {
  entry: Entry;
  path: string;
  crumbs: { id: number; name: string }[];
}

export interface Backend {
  drives(): Promise<Drive[]>;
  scanStart(root: string): Promise<number>;
  scanCancel(): Promise<void>;
  treemap(root: number, width: number, height: number): Promise<Tile[]>;
  children(id: number, limit: number): Promise<Children>;
  node(id: number): Promise<NodeInfo>;
  onProgress(handler: (event: ScanProgress) => void): Promise<() => void>;
  onDone(handler: (event: ScanDone) => void): Promise<() => void>;
  reveal(path: string): Promise<void>;
}

export const insideApp = "__TAURI_INTERNALS__" in window;

async function tauriBackend(): Promise<Backend> {
  const { invoke } = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  return {
    drives: () => invoke("drives"),
    scanStart: (root) => invoke("scan_start", { root }),
    scanCancel: () => invoke("scan_cancel"),
    treemap: (root, width, height) => invoke("treemap", { root, width, height }),
    children: (id, limit) => invoke("children", { id, limit }),
    node: (id) => invoke("node", { id }),
    onProgress: (handler) => listen<ScanProgress>("scan-progress", (event) => handler(event.payload)),
    onDone: (handler) => listen<ScanDone>("scan-done", (event) => handler(event.payload)),
    reveal: (path) => revealItemInDir(path),
  };
}

async function load(): Promise<Backend> {
  if (insideApp) return tauriBackend();
  if (import.meta.env.DEV) return (await import("./mock")).mockBackend();
  throw new Error("PlayvasClear must run inside its application window");
}

export const backend: Promise<Backend> = load();
