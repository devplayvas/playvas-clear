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
  rule: Text | null;
  /** A well-known entry, such as the page file. */
  known: string | null;
}

export interface Cleanable {
  id: number;
  /** Id of the cleanup rule that covers the folder. */
  rule: string;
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
  /** Scanned location the file was found in, and its id in that scan. */
  drive: string;
  id: number;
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
  /** Protected because it lies in a folder the user protects. */
  user_protected: boolean;
  /** In a cloud-synchronized folder, or a document: removal needs a separate confirmation. */
  synced: boolean;
  document: boolean;
}

export interface ProtectedFolders {
  readable: boolean;
  folders: { path: string; present: boolean }[];
}

/** Sent on `window` when the folders the user protects change. */
export const PROTECTED_CHANGED = "playvas-clear-protected";

/** Adds a folder to the protected folders and tells the screens. */
export async function protectFolder(path: string): Promise<ProtectedFolders> {
  const found = await (await backend).protectedAdd(path);
  window.dispatchEvent(new Event(PROTECTED_CHANGED));
  return found;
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
  /** Changes whenever files are removed from the result; places in the lists are valid for one revision. */
  revision: number;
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

export interface Text {
  ko: string;
  en: string;
}

/** One directory a cleanup rule found files in. */
export interface CleanLocation {
  index: number;
  path: string;
  bytes: number;
  files: number;
}

/** What one cleanup rule found. */
export interface CleanItem {
  id: string;
  /** `safe` is regenerated automatically; `review` may be user data. */
  level: "safe" | "review";
  /** Removed permanently, or moved to the Recycle Bin. */
  method: "delete" | "recycle";
  name: Text;
  contents: Text;
  after: Text;
  keeps: Text;
  bytes: number;
  files: number;
  /** Programs of the rule that are running; the rule is skipped while they are. */
  running: string[];
  locations: CleanLocation[];
  /** For the Recycle Bin only, one for each location: what has to be confirmed apart before it is emptied. */
  cautions?: { documents: number; document: string; restorable: number }[] | null;
}

export interface CleanScan {
  /** A selection is valid only for the scan it was made from. */
  scan: number;
  items: CleanItem[];
}

export interface CleanFiles {
  total: number;
  files: { path: string; size: number }[];
}

export interface CleanSelection {
  rule: string;
  locations: number[];
}

export type RemoveSource = "cleanup" | "large" | "dupes";

/** What a removal did for one cleanup rule, or for the files picked from a list. */
export interface RemovedItem {
  /** Id of the cleanup rule, or `large` / `dupes`. */
  rule: string;
  name_ko: string;
  name_en: string;
  method: "delete" | "recycle";
  removed_files: number;
  removed_bytes: number;
  /** Gone already, changed since listed, refused by the protected list, in use. */
  missing: number;
  changed: number;
  refused: number;
  failed: number;
  skipped_running: boolean;
  messages: string[];
  /** The first files that were removed, for files picked from a list. */
  paths: string[];
}

export interface RemoveResult {
  source: RemoveSource;
  finished_at: number;
  cancelled: boolean;
  /** The application ended before the removal did. */
  interrupted?: boolean;
  /** False if the result could not be added to the history. */
  recorded?: boolean;
  removed_files: number;
  removed_bytes: number;
  items: RemovedItem[];
}

export type HistorySource = RemoveSource | "organize" | "startup" | "tune" | "uninstall";

/** An entry of the history: a removal, or another change. */
export interface HistoryEntry extends Omit<RemoveResult, "source"> {
  id: string;
  source: HistorySource;
  /** Startup entries, settings or a program, by name. */
  names?: string[];
  moves?: number;
  renames?: number;
  folders?: number;
  copies?: number;
  /** What can be taken back; absent if nothing can. */
  revert?: { open: number; restored: number; given_up: number };
}

export type StepStatus = "ready" | "done" | "gone" | "unclear" | "occupied" | "changed" | "refused" | "declined" | "failed";

/** A change that may be taken back. */
export interface RevertStep {
  index: number;
  kind: "recycled" | "moved" | "renamed" | "folder" | "copied" | "startup" | "service" | "tune";
  name: string;
  /** The folder it goes back to. */
  place: string;
  bytes: number | null;
  status: StepStatus;
}

export interface RemoveProgress {
  source: RemoveSource;
  files: number;
  bytes: number;
}

/** A program that starts with Windows. */
export interface StartupEntry {
  /** Names the entry in requests; made by the core. */
  id: string;
  name: string;
  publisher: string;
  command: string;
  /** The program file, if the command names one. */
  path: string | null;
  scope: "user" | "machine";
  source: "run" | "run32" | "folder" | "service";
  /** Switching it needs administrator rights, which Windows asks for. */
  admin: boolean;
  enabled: boolean;
  /** Why the entry cannot be switched, if it cannot. */
  lock: "system" | "security" | "unknown" | null;
  /** Differs from what it was when the application started. */
  changed: boolean;
}

/** An installed program, as Windows lists it. */
export interface Program {
  /** Names the program in requests; made by the core. */
  id: string;
  name: string;
  publisher: string;
  version: string;
  /** `YYYY-MM-DD`, if registered. */
  installed: string | null;
  /** Bytes as the program states it, if it does. */
  size: number | null;
  location: string | null;
  /** The folder of its uninstaller; only used to tell which startup entries belong to it. */
  folder: string | null;
  /** What removing it runs. */
  command: string | null;
  scope: "user" | "machine";
  /** Lies in a folder synchronized with cloud storage. */
  synced: boolean;
  /** What it is for, if it is recommended for removal. */
  recommended: "certificate" | "keyboard" | "device" | "installer" | null;
  running: boolean;
  /** Of a kind that keeps personal data, which may be removed with it. */
  personal: boolean;
  /** Why it is not offered for removal, if it is not. */
  lock: "system" | "security" | "none" | "unclear" | "protected" | null;
}

/** What taking startup changes back did; `left` are the ids that can be tried again. */
export interface StartupUndo {
  list: StartupList;
  restored: number;
  kept: number;
  failed: number;
  left: string[];
}

/** A setting of Windows that makes it respond faster. */
export interface TuneSetting {
  key: string;
  /** `null` if it cannot be read. */
  value: "on" | "off" | "balanced" | "high" | "other" | null;
  choices: string[];
  changed: boolean;
}

export interface TuneList {
  settings: TuneSetting[];
  undoable: boolean;
}

/** A fixed drive the optimizer of Windows can work on. */
export interface TuneDrive {
  letter: string;
  label: string;
  total: number;
  free: number;
  /** Windows is installed on it. */
  system: boolean;
  /** Seconds since 1970 of the last finished optimization, if Windows recorded one. */
  last: number | null;
}

/** What the optimization screen reads about the computer. */
export interface TuneScan {
  memory: { used: number; total: number } | null;
  battery: boolean | null;
  drives: TuneDrive[];
  /** The record of drive optimizations could not be read. */
  unread: boolean;
}

export interface FileFacts {
  size: number | null;
  signature: "valid" | "unsigned" | "invalid" | null;
}

/** A product the recommended cleanup looks for. */
export interface CatalogItem {
  label: string;
  purpose: NonNullable<Program["recommended"]>;
}

export interface ProgramList {
  /** Which list this is; a removal is only run for the latest one. */
  revision: number;
  programs: Program[];
}

export interface StartupList {
  entries: StartupEntry[];
  /** Number of entries that differ from what they were. */
  changes: number;
  /** Whether there is anything to take back. */
  undoable: boolean;
}

/** A personal folder or a drive, for the folder tree of the organizer. */
export interface OrgPlace {
  /** `desktop`, `downloads`, `documents`, `pictures`, `videos`, `music`, or `drive`. */
  key: string;
  path: string;
  /** Volume label of a drive; empty otherwise. */
  label: string;
}

export interface OrgItem {
  name: string;
  path: string;
  dir: boolean;
  link: boolean;
  size: number;
  modified: number;
  kind: number;
  /** May be neither moved nor renamed. */
  locked: boolean;
  /** A folder nothing may be moved into. */
  closed: boolean;
  /** Hidden; listed only when asked for. */
  hidden?: boolean;
}

export interface OrgList {
  path: string;
  parent: string | null;
  crumbs: { name: string; path: string }[];
  /** Nothing may be moved into this folder or created in it. */
  closed: boolean;
  items: OrgItem[];
}

export interface OrgSummary {
  /** Moves, to another drive as well. */
  moves: number;
  renames: number;
  folders: number;
  copies: number;
  /** Entries sent to the Recycle Bin. */
  deleted: number;
  /** Number of steps that can be undone. */
  steps: number;
}

/** One step of the folder organizer that can be undone. */
export interface OrgStep {
  action: "move" | "rename" | "folder" | "copy" | "transfer" | "recycle";
  count: number;
  /** Of its first entry: where it was, and where it is now. */
  from: string;
  to: string;
}

/** An entry the user chose to remove, for the confirmation. */
export interface OrgLook {
  path: string;
  name: string;
  dir: boolean;
  files: number;
  bytes: number;
  synced: boolean;
  document: boolean;
  /** Why it may not be removed; null if it may. */
  refused: string | null;
}

export interface OrgRefused {
  path: string;
  /** A short code, e.g. `protected` or `otherVolume`. */
  reason: string;
}

/** What entries hold, and the free space where they would go. */
export interface OrgMeasure {
  files: number;
  folders: number;
  bytes: number;
  free: number | null;
}

export interface OrgProgress {
  done: number;
  total: number;
  /** The entry under way, counted from 0, of `count`. */
  index: number;
  count: number;
}

export interface OrgCarried {
  copy: boolean;
  /** Where the copies, or the moved entries, are now. */
  moved: string[];
  refused: OrgRefused[];
  cancelled: boolean;
  summary: OrgSummary;
}

export interface OrgMove {
  moved: string[];
  /** Left where they were because the destination holds the same name. */
  conflicts: string[];
  refused: OrgRefused[];
  step: number;
  summary: OrgSummary;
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
  /** Called with the scanned locations whose stored result changed because files in them were removed. */
  onScanChanged(handler: (drives: string[]) => void): Promise<() => void>;
  reveal(path: string): Promise<void>;
  /** The largest files at or below a folder of a scanned drive, optionally of one kind only and without protected files. */
  largeFiles(drive: string, within: number, kind: number | null, removableOnly: boolean): Promise<FoundFile[]>;
  /** Compares the files of scanned drives that are at least `minSize` bytes long. */
  dupesStart(drives: string[], minSize: number): Promise<number>;
  dupesCancel(): Promise<void>;
  /** The result of the last completed comparison, if there is one. */
  dupesResult(): Promise<Dupes | null>;
  onDupesProgress(handler: (event: DupesProgress) => void): Promise<() => void>;
  /** Called with the generation of a comparison that ended, completed or cancelled. */
  onDupesDone(handler: (generation: number) => void): Promise<() => void>;
  /** Looks for what the cleanup rules cover. Read-only. */
  cleanupScan(): Promise<CleanScan>;
  /** One page of the files a rule found in one location, largest first. */
  cleanupFiles(rule: string, location: number, offset: number, limit: number): Promise<CleanFiles>;
  /** Removes the selected locations of a scan; the scan is used up. */
  cleanupRun(scan: number, selection: CleanSelection[], confirmed?: string[]): Promise<void>;
  /** Moves files of a scanned drive to the Recycle Bin, by their ids in that scan. */
  filesRemove(drive: string, generation: number, ids: number[], confirmed: string[]): Promise<void>;
  /** Moves copies of duplicate files to the Recycle Bin, by group and file index. */
  dupesRemove(generation: number, revision: number, picks: { group: number; files: number[] }[], confirmed: string[]): Promise<void>;
  /** Stops the removal that is running, whichever screen started it. */
  removeCancel(): Promise<void>;
  onRemoveProgress(handler: (event: RemoveProgress) => void): Promise<() => void>;
  onRemoveDone(handler: (event: RemoveResult) => void): Promise<() => void>;
  /** Past removals, newest first, and how many cannot be read; rejects if none can. */
  history(): Promise<{ entries: HistoryEntry[]; damaged: number }>;
  /** The open steps of an entry and where each stands. */
  revertPlan(id: string): Promise<RevertStep[]>;
  /** Takes back the picked steps; each is looked at again right before. */
  revertRun(id: string, picked: number[]): Promise<{ restored: number; not: RevertStep[] }>;
  about(): Promise<{ version: string; errors: boolean }>;
  /** Writes an error down on this computer. */
  errorReport(text: string): Promise<void>;
  /** Shows the record of errors in File Explorer. */
  errorOpen(): Promise<void>;
  /** The folders the user protects; `readable` is false if the list cannot be read. */
  protectedList(): Promise<ProtectedFolders>;
  /** Adds a folder; rejects with `missing`, `listed`, `invalid`, `unreadable` or `failed`. */
  protectedAdd(path: string): Promise<ProtectedFolders>;
  protectedRemove(path: string): Promise<ProtectedFolders>;
  /** Asks for a folder with the dialog of Windows; null if none was chosen. */
  protectedPick(): Promise<string | null>;
  /** For each file: whether it is protected, and whether by a folder the user protects. */
  filesProtected(paths: string[]): Promise<[boolean, boolean][]>;
  /** The installed programs; rejects if they cannot be read. */
  programsList(): Promise<ProgramList>;
  /** Starts the uninstaller of a program; rejects with a short code such as `declined` if it was not started. */
  programsUninstall(revision: number, id: string, confirmed: string[]): Promise<void>;
  /** Whether a program whose uninstaller was started is no longer registered. */
  programsGone(id: string): Promise<boolean>;
  tuneList(): Promise<TuneList>;
  tuneSet(key: string, value: string): Promise<TuneList>;
  /** Takes back every change; `left` says how many could not be. */
  tuneUndo(): Promise<{ list: TuneList; left: number }>;
  /** Opens a page of the settings of Windows. */
  tuneOpen(page: string): Promise<void>;
  tuneScan(): Promise<TuneScan>;
  /**
   * Runs the drive optimizer of Windows on drives, with one request for
   * administrator rights, and waits for it. `declined` says that request was declined.
   */
  tuneOptimize(letters: string[]): Promise<{ done: string[]; failed: string[]; declined: boolean }>;
  /** Size and signature of a program file. Read-only. */
  fileFacts(path: string): Promise<FileFacts>;
  /** The products the recommended cleanup looks for. */
  programsCatalog(): Promise<CatalogItem[]>;
  /** The programs that start with Windows. Read-only. */
  startupList(): Promise<StartupList>;
  /** Turns a startup program on or off; rejects with a short code such as `locked`. */
  startupSet(id: string, enabled: boolean): Promise<StartupList>;
  /** Takes back every change made since the application started. */
  /** `kept` were changed by something else and given up; `failed` can be tried again. */
  startupUndo(): Promise<StartupUndo>;
  /** Turns several startup programs off, those that need administrator rights with one request for them. */
  /** `changed` are those this call turned off, which can be taken back; `done` also holds those that were off already. */
  startupOffMany(ids: string[]): Promise<{ list: StartupList; done: string[]; changed: string[]; failed: string[]; declined: string[] }>;
  /** Turns several startup programs on, as `startupOffMany` turns them off. */
  startupOnMany(ids: string[]): Promise<{ list: StartupList; done: string[]; changed: string[]; failed: string[]; declined: string[] }>;
  orgPlaces(): Promise<OrgPlace[]>;
  /** Rejects with a short code if the folder cannot be read. */
  /** The contents of a folder; hidden entries only with `hidden`, system entries never. */
  orgList(path: string, hidden?: boolean): Promise<OrgList>;
  /** The steps that can be undone, latest first. */
  orgSteps(): Promise<OrgStep[]>;
  /** What the chosen entries hold and which may not be removed; changes nothing. */
  orgRecyclePlan(items: string[]): Promise<OrgLook[]>;
  /** Sends entries to the Recycle Bin as one step; `confirmed` names `synced` and `documents` once confirmed. */
  orgRecycle(items: string[], confirmed: string[]): Promise<{ removed: string[]; refused: OrgRefused[]; summary: OrgSummary }>;
  /** Moves entries into a folder; never replaces. `step` adds to an earlier step. */
  orgMove(items: string[], to: string, keepBoth: boolean, step: number | null): Promise<OrgMove>;
  /** Rejects with a short code such as `exists` or `invalidName`. */
  orgRename(path: string, name: string): Promise<{ path: string; summary: OrgSummary }>;
  orgNewFolder(parent: string, name: string): Promise<{ path: string; summary: OrgSummary }>;
  /** Undoes the last step, or every step of this session. */
  orgUndo(all: boolean): Promise<{ restored: number; failed: OrgRefused[]; summary: OrgSummary }>;
  orgSummary(): Promise<OrgSummary>;
  /** Opens a file with its associated program; programs are not started. */
  orgOpen(path: string): Promise<void>;
  /** Shows a folder in the file manager of Windows. */
  orgOpenFolder(path: string): Promise<void>;
  /** Drags entries out of the window as copies; settles when the drag is over. */
  orgDragOut(paths: string[]): Promise<void>;
  /** Files dragged onto the window from another program; the point is in the page's own pixels. */
  onFileDrop(handler: (event: FileDrop) => void): Promise<() => void>;
  orgMeasure(items: string[], to: string): Promise<OrgMeasure>;
  /** The thumbnail of a picture or video: width and height as little-endian 32-bit numbers, then RGBA pixels; empty if there is none. */
  orgThumb(path: string, size: number): Promise<ArrayBuffer>;
  /** Copies entries into `to`, or with `copy` false moves them there from another drive; reports with the two events below. */
  orgCarry(items: string[], to: string, copy: boolean): Promise<void>;
  orgCancel(): Promise<void>;
  onOrgProgress(handler: (event: OrgProgress) => void): Promise<() => void>;
  onOrgDone(handler: (event: OrgCarried) => void): Promise<() => void>;
  /** Saves a list as a new file in the Downloads folder and returns its path; nothing is replaced. */
  exportCsv(name: string, text: string): Promise<string>;
  /** A published version newer than this one, or null; rejects with "lab" when this build does not ask, "failed" without an answer. */
  updateCheck(): Promise<{ version: string; tag: string } | null>;
  /** Opens the release page of a version in the browser. */
  updateOpen(tag: string): Promise<void>;
  /** Draws the page at 0.8, 0.9, 1.0 or 1.1 of its size and keeps the choice. */
  zoomSet(zoom: number): Promise<void>;
  /** Opens the page of the project (`repo`) or the release with the notices (`notices`). */
  siteOpen(page: "repo" | "notices"): Promise<void>;
}

export type FileDrop = { type: "over" | "drop"; x: number; y: number; paths: string[] } | { type: "leave" };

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
    onScanChanged: (handler) => listen<string[]>("scan-changed", (event) => handler(event.payload)),
    reveal: (path) => revealItemInDir(path),
    largeFiles: (drive, within, kind, removableOnly) => invoke("large_files", { drive, within, kind, removableOnly }),
    dupesStart: (drives, minSize) => invoke("dupes_start", { drives, minSize }),
    dupesCancel: () => invoke("dupes_cancel"),
    dupesResult: () => invoke("dupes_result"),
    onDupesProgress: (handler) => listen<DupesProgress>("dupes-progress", (event) => handler(event.payload)),
    onDupesDone: (handler) => listen<number>("dupes-done", (event) => handler(event.payload)),
    cleanupScan: () => invoke("cleanup_scan"),
    cleanupFiles: (rule, location, offset, limit) => invoke("cleanup_files", { rule, location, offset, limit }),
    cleanupRun: (scan, selection, confirmed) => invoke("cleanup_run", { scan, selection, confirmed: confirmed ?? [] }),
    filesRemove: (drive, generation, ids, confirmed) => invoke("files_remove", { drive, generation, ids, confirmed }),
    dupesRemove: (generation, revision, picks, confirmed) => invoke("dupes_remove", { generation, revision, picks, confirmed }),
    removeCancel: () => invoke("cleanup_cancel"),
    onRemoveProgress: (handler) => listen<RemoveProgress>("cleanup-progress", (event) => handler(event.payload)),
    onRemoveDone: (handler) => listen<RemoveResult>("cleanup-done", (event) => handler(event.payload)),
    history: () => invoke("history"),
    revertPlan: (id) => invoke("revert_plan", { id }),
    revertRun: (id, picked) => invoke("revert_run", { id, picked }),
    about: () => invoke("about"),
    errorReport: (text) => invoke("error_report", { text }),
    errorOpen: () => invoke("error_open"),
    protectedList: () => invoke("protected_list"),
    protectedAdd: (path) => invoke("protected_add", { path }),
    protectedRemove: (path) => invoke("protected_remove", { path }),
    protectedPick: () => invoke("protected_pick"),
    filesProtected: (paths) => invoke("files_protected", { paths }),
    programsList: () => invoke("programs_list"),
    programsUninstall: (revision, id, confirmed) => invoke("programs_uninstall", { revision, id, confirmed }),
    programsGone: (id) => invoke("programs_gone", { id }),
    startupList: () => invoke("startup_list"),
    startupSet: (id, enabled) => invoke("startup_set", { id, enabled }),
    tuneList: () => invoke("tune_list"),
    tuneSet: (key, value) => invoke("tune_set", { key, value }),
    tuneUndo: () => invoke("tune_undo"),
    tuneOpen: (page) => invoke("tune_open", { page }),
    tuneScan: () => invoke("tune_scan"),
    tuneOptimize: (letters) => invoke("tune_optimize", { letters }),
    fileFacts: (path) => invoke("file_facts", { path }),
    programsCatalog: () => invoke("programs_catalog"),
    startupUndo: () => invoke("startup_undo"),
    startupOffMany: (ids) => invoke("startup_off_many", { ids }),
    startupOnMany: (ids) => invoke("startup_on_many", { ids }),
    orgPlaces: () => invoke("org_places"),
    orgList: (path, hidden) => invoke("org_list", { path, hidden: hidden ?? false }),
    orgSteps: () => invoke("org_steps"),
    orgRecyclePlan: (items) => invoke("org_recycle_plan", { items }),
    orgRecycle: (items, confirmed) => invoke("org_recycle", { items, confirmed }),
    orgMove: (items, to, keepBoth, step) => invoke("org_move", { items, to, keepBoth, step }),
    orgRename: (path, name) => invoke("org_rename", { path, name }),
    orgNewFolder: (parent, name) => invoke("org_new_folder", { parent, name }),
    orgUndo: (all) => invoke("org_undo", { all }),
    orgSummary: () => invoke("org_summary"),
    orgOpen: (path) => invoke("org_open", { path }),
    orgOpenFolder: (path) => invoke("org_open_folder", { path }),
    orgDragOut: (paths) => invoke("org_drag_out", { paths }),
    onFileDrop: async (handler) => {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      // Only the first event of a drag names the files.
      let paths: string[] = [];
      return getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (payload.type === "leave") return handler({ type: "leave" });
        if (payload.type !== "over") paths = payload.paths;
        // The position is in physical pixels; the page's own include the zoom.
        const scale = window.devicePixelRatio || 1;
        handler({ type: payload.type === "drop" ? "drop" : "over", x: payload.position.x / scale, y: payload.position.y / scale, paths });
      });
    },
    exportCsv: (name, text) => invoke("export_csv", { name, text }),
    updateCheck: () => invoke("update_check"),
    updateOpen: (tag) => invoke("update_open", { tag }),
    zoomSet: (zoom) => invoke("zoom_set", { zoom }),
    siteOpen: (page) => invoke("site_open", { page }),
    orgMeasure: (items, to) => invoke("org_measure", { items, to }),
    orgThumb: (path, size) => invoke("org_thumb", { path, size }),
    orgCarry: (items, to, copy) => invoke("org_carry", { items, to, copy }),
    orgCancel: () => invoke("org_cancel"),
    onOrgProgress: (handler) => listen<OrgProgress>("org-progress", (event) => handler(event.payload)),
    onOrgDone: (handler) => listen<OrgCarried>("org-done", (event) => handler(event.payload)),
  };
}

async function load(): Promise<Backend> {
  if (insideApp) return tauriBackend();
  if (import.meta.env.DEV) return (await import("./mock")).mockBackend();
  throw new Error("PlayvasClear must run inside its application window");
}

export const backend: Promise<Backend> = load();
