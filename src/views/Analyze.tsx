import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { pref } from "../settings";
import { backend, protectFolder } from "../api";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { report } from "../Boundary";
import type { Advice, Children, Drive, Entry, NodeInfo, Overview, ScanDone, ScanProgress, Tile } from "../api";
import { Dupes } from "./Dupes";
import { Large } from "./Large";
import { csv, exportName, fileHeader, fileRow } from "../csv";
import type { Sheet } from "../csv";
import { count, parentOf, percent, size } from "../format";
import { localized, t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { FolderTable } from "./FolderTable";
import { AGE_COLORS, KIND_COLORS, Treemap } from "./Treemap";
import type { ColorBy } from "./Treemap";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const LIST_LIMIT = 300;

/** What is shown for one scanned drive; kept while other drives are viewed. */
interface View {
  done: ScanDone;
  dir: number;
  selected: number | null;
  /** Directories visited before the current one, for going back. */
  history: number[];
  /** Counts the times the stored result changed after removals. */
  edit?: number;
}

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

function driveName(drive: Drive): string {
  const letter = drive.root.replace(/\\$/, "");
  const fallback = drive.kind === "removable" ? t("removableDisk") : drive.kind === "network" ? t("networkDrive") : t("localDisk");
  return `${drive.label || fallback} (${letter})`;
}

/** Calendar date of a time given in seconds since the Unix epoch. */
function day(seconds: number): string {
  const date = new Date(seconds * 1000);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

const AGE_LABELS: TextKey[] = ["age1", "age2", "age3", "age4", "age5", "age6"];

function when(milliseconds: number): string {
  return new Date(milliseconds).toLocaleString(undefined, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
}

const REASONS: Record<string, TextKey> = {
  system: "reasonSystem",
  programs: "reasonPrograms",
  user_folder: "reasonUserFolder",
  cloud: "reasonCloud",
  credentials: "reasonCredentials",
  data_store: "reasonDataStore",
  app_data: "reasonAppData",
  user_protected: "reasonUserProtected",
  drive_root: "reasonDriveRoot",
  network: "reasonNetwork",
};

const KNOWN: Record<string, TextKey> = {
  page_file: "knownPageFile",
  hibernation: "knownHibernation",
  component_store: "knownComponentStore",
  installer_cache: "knownInstallerCache",
  previous_windows: "knownPreviousWindows",
  restore_points: "knownRestorePoints",
  recycle_bin: "knownRecycleBin",
  linux_disk: "knownLinuxDisk",
  steam_games: "knownSteamGames",
  driver_store: "knownDriverStore",
};

/** What an entry is and whether removing it is advisable. */
function AdviceLine({ advice }: { advice: Advice }) {
  const [style, label]: [string, TextKey] =
    advice.level === "protected"
      ? ["lock", "adviceProtected"]
      : advice.level === "cleanable"
        ? ["safe", "adviceCleanable"]
        : advice.level === "partly"
          ? ["safe", "advicePartly"]
          : ["warn", "adviceReview"];
  const notes = [
    advice.known && KNOWN[advice.known] ? t(KNOWN[advice.known]) : null,
    advice.rule ? localized(advice.rule) : null,
    advice.reason && REASONS[advice.reason] ? t(REASONS[advice.reason]) : null,
    advice.level === "personal" ? t("personalNote") : null,
  ].filter(Boolean);
  return (
    <div className="advice">
      <span className={`tag ${style}`}>{t(label)}</span>
      <span className="sub">{notes.join(" · ")}</span>
    </div>
  );
}

function Marks({ entry }: { entry: Entry }) {
  return (
    <>
      {entry.unreadable && <span className="tag lock">{t("unread")}</span>}
      {entry.cloud_only && <span className="tag p">{t("cloudOnly")}</span>}
      {entry.link && <span className="tag lock">{t("link")}</span>}
    </>
  );
}

interface Props {
  visible: boolean;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
  /** Receives a function that steps back to the folder shown before and tells whether there was one. */
  backRef: { current: (() => boolean) | null };
  /** Shows `folder` on the folder screen, with `pick` selected in it if given. */
  onOrganize?: (folder: string, pick: string | null) => void;
  /** Reports a list saved to the Downloads folder, or null when saving failed. */
  onExported?: (path: string | null) => void;
}

type Tab = "map" | "large" | "dupes";

export function Analyze({ visible, onStatus, backRef, onOrganize, onExported }: Props) {
  const [exporting, setExporting] = useState(false);
  const largeExport = useRef<(() => Sheet | null) | null>(null);
  const dupesExport = useRef<(() => Sheet | null) | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [drives, setDrives] = useState<Drive[]>([]);
  const [root, setRoot] = useState<string | null>(null);
  const [views, setViews] = useState<Record<string, View>>({});
  const [scanning, setScanning] = useState<{ drive: string; progress: ScanProgress | null } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);

  const [info, setInfo] = useState<NodeInfo | null>(null);
  const [list, setList] = useState<Children | null>(null);
  const [tiles, setTiles] = useState<Tile[]>([]);
  const [detail, setDetail] = useState<NodeInfo | null>(null);
  const [area, setArea] = useState({ width: 0, height: 0 });
  const [timing, setTiming] = useState({ fetch: 0, paint: 0 });
  /** Top-level entry under the pointer in the treemap, mirrored in the list. */
  const [mapHover, setMapHover] = useState<number | null>(null);
  /** List row under the pointer, mirrored in the treemap. */
  const [rowHover, setRowHover] = useState<number | null>(null);
  /** Treemap or expandable table. */
  const [mode, setMode] = useState<"map" | "table" | "kinds">("map");
  /** What the screen shows of the scanned drive. */
  const [tab, setTab] = useState<Tab>("map");
  /** What the side list shows: the folder's entries, or what grew since the previous scan. */
  const [panel, setPanel] = useState<"entries" | "growth">("entries");
  const [overview, setOverview] = useState<Overview | null>(null);
  // What the lists inside the tabs report for the status bar and the tab.
  const [largeStatus, setLargeStatus] = useState<string[]>([]);
  const [dupesStatus, setDupesStatus] = useState<string[]>([]);
  const [dupesBytes, setDupesBytes] = useState<number | null>(null);
  const [colorBy, setColorBy] = useState<ColorBy>(() => pref("mapColor"));

  const generation = useRef(0);
  const request = useRef(0);
  const stage = useRef<HTMLDivElement>(null);
  const rows = useRef<HTMLDivElement>(null);

  const view = root ? views[root] : undefined;
  const scanningHere = scanning !== null && scanning.drive === root;
  const ready = view !== undefined && !scanningHere;
  const dir = view?.dir ?? 0;
  const selected = view?.selected ?? null;
  const scanId = view?.done.generation ?? 0;
  /** Changes with every new scan and every change of its stored result, to read again. */
  const shownId = `${scanId}.${view?.edit ?? 0}`;

  const update = useCallback(
    (patch: Partial<View>) => {
      if (!root) return;
      setViews((current) => (current[root] ? { ...current, [root]: { ...current[root], ...patch } } : current));
    },
    [root],
  );

  useEffect(() => {
    let active = true;
    const stop: (() => void)[] = [];
    void backend.then(async (api) => {
      const [found, stored] = await Promise.all([api.drives(), api.results()]);
      if (!active) return;
      setDrives(found);
      setRoot((current) => current ?? found[0]?.root ?? null);
      setViews((current) => {
        const next = { ...current };
        for (const done of stored) if (!next[done.drive]) next[done.drive] = { done, dir: 0, selected: null, history: [] };
        return next;
      });
      stop.push(
        await api.onProgress((event) => {
          // Progress only updates a scan that is shown as running; it never
          // brings one back, so a late event cannot undo a finished scan.
          if (event.generation !== generation.current) return;
          setScanning((current) => (current && current.drive === event.drive ? { ...current, progress: event } : current));
        }),
        // Files were removed: the stored result shows what is left, and the
        // free space of the drives changed. Where the user was stays.
        await api.onScanChanged(async (changed) => {
          const [found, stored] = await Promise.all([api.drives(), api.results()]);
          if (!active) return;
          setDrives(found);
          setViews((current) => {
            const next = { ...current };
            for (const done of stored) {
              const shown = next[done.drive];
              if (!shown || !changed.includes(done.drive) || shown.done.generation !== done.generation) continue;
              next[done.drive] = { ...shown, done, selected: null, edit: (shown.edit ?? 0) + 1 };
            }
            return next;
          });
        }),
        await api.onDone((event) => {
          if (event.generation !== generation.current) return;
          generation.current = 0; // this scan is over; ignore anything else it sends
          setScanning(null);
          if (event.ok) {
            setFailed(null);
            setViews((current) => ({ ...current, [event.drive]: { done: event, dir: 0, selected: null, history: [] } }));
          } else {
            setFailed(event.drive);
          }
        }),
      );
      if (!active) stop.forEach((off) => off());
    });
    return () => {
      active = false;
      stop.forEach((off) => off());
    };
  }, []);

  const hasInfo = info !== null;
  useLayoutEffect(() => {
    const element = stage.current;
    if (!element) return;
    const measure = () => {
      const next = { width: Math.floor(element.clientWidth), height: Math.floor(element.clientHeight) };
      // A hidden screen measures as empty; keep the last real size then.
      if (next.width > 0 && next.height > 0) setArea((current) => (current.width === next.width && current.height === next.height ? current : next));
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
    // The drawing area exists only once the first directory has loaded.
  }, [ready, hasInfo, visible, tab]);

  // The folder that is shown.
  useEffect(() => {
    if (!ready || !root) {
      setInfo(null);
      setList(null);
      setTiles([]);
      return;
    }
    let active = true;
    void backend.then(async (api) => {
      const nodeInfo = await api.node(root, dir);
      if (active) setInfo(nodeInfo);
    });
    return () => {
      active = false;
    };
  }, [ready, root, dir, shownId]);

  // The side list shows the folder the selected entry lies in, so that it
  // can be compared with its neighbours; without a selection, the folder
  // that is shown.
  const selectedParent = selected !== null && detail && detail.entry.id === selected && detail.crumbs.length >= 2 ? detail.crumbs[detail.crumbs.length - 2].id : null;
  const listDir = selected === null ? dir : selectedParent;
  useEffect(() => {
    if (!ready || !root || listDir === null) return;
    let active = true;
    void backend.then(async (api) => {
      const children = await api.children(root, listDir, LIST_LIMIT);
      if (active) setList(children);
    });
    return () => {
      active = false;
    };
  }, [ready, root, listDir, shownId]);

  // Treemap: depends on the directory and on the size of the drawing area.
  useEffect(() => {
    if (!ready || !root || area.width < 8 || area.height < 8) return;
    const ticket = ++request.current;
    const started = performance.now();
    void backend.then(async (api) => {
      const result = await api.treemap(root, dir, area.width, area.height);
      if (ticket !== request.current) return;
      setTiming((current) => ({ ...current, fetch: performance.now() - started }));
      setTiles(result);
    });
  }, [ready, root, dir, shownId, area]);

  useEffect(() => {
    if (!ready || !root || selected === null) {
      setDetail(null);
      return;
    }
    let active = true;
    void backend.then(async (api) => {
      const nodeInfo = await api.node(root, selected);
      if (active) setDetail(nodeInfo);
    });
    return () => {
      active = false;
    };
  }, [ready, root, selected, shownId]);

  // What grew since the previous scan of this drive.
  useEffect(() => {
    setOverview(null);
    if (!ready || !root) return;
    let active = true;
    void backend.then(async (api) => {
      const data = await api.overview(root).catch(() => null);
      if (active) setOverview(data);
    });
    return () => {
      active = false;
    };
  }, [ready, root, scanId]);

  useEffect(() => {
    if (selected === null) return;
    rows.current?.querySelector(`[data-id="${selected}"]`)?.scrollIntoView({ block: "nearest" });
  }, [selected, list]);

  useEffect(() => {
    if (!visible) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") update({ selected: null });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [visible, update]);

  const doneAt = view?.done.finished_at ?? 0;
  useEffect(() => {
    if (!visible) return;
    if (!ready || !view) {
      onStatus([]);
      return;
    }
    if (tab === "large" || tab === "dupes") {
      onStatus(tab === "large" ? largeStatus : dupesStatus);
      return;
    }
    const parts = [
      `${t("scanned")} ${when(view.done.finished_at)}`,
      `${view.done.seconds.toFixed(1)} ${t("seconds")}`,
      `${t("files")} ${count(view.done.files)}`,
      `${t("folders")} ${count(view.done.dirs)}`,
    ];
    if (LAB && mode === "map") parts.push(`${t("layout")} ${timing.fetch.toFixed(1)} ms`, `${t("paint")} ${timing.paint.toFixed(1)} ms`, `${count(tiles.length)} ${t("tiles")}`);
    onStatus(parts);
    // `view` and `onStatus` are stable enough for the values listed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible, ready, doneAt, mode, timing.fetch, timing.paint, tiles.length, tab, largeStatus, dupesStatus]);

  const start = useCallback(
    async (drive: string | null = root) => {
      if (!drive) return;
      const api = await backend;
      setFailed(null);
      setScanning({ drive, progress: null });
      try {
        generation.current = await api.scanStart(drive);
      } catch (error) {
        setScanning(null);
        setFailed(drive);
        report(error, "scan");
      }
    },
    [root],
  );

  /**
   * Shows a file of a scanned drive on the map, selected in the folder it
   * lies in. With `path` given, the entry must still be that file: a list
   * made before the drive was scanned again may name another one.
   */
  const showInMap = async (target: string, id: number, path: string | null) => {
    const found = await (await backend).node(target, id).catch(() => null);
    if (!found || found.crumbs.length < 2 || (path !== null && found.path !== path)) return;
    const folder = found.crumbs[found.crumbs.length - 2].id;
    setRoot(target);
    setViews((current) => {
      const shown = current[target];
      return shown ? { ...current, [target]: { ...shown, dir: folder, selected: id, history: shown.dir === folder ? shown.history : [...shown.history, shown.dir].slice(-50) } } : current;
    });
    setTab("map");
  };

  /** Shows folder `id`, with `pick` selected in it if given. */
  const open = (id: number, pick: number | null = null) => {
    if (id === dir) {
      if (pick !== null) update({ selected: pick });
      return;
    }
    update({ dir: id, selected: pick, history: [...(view?.history ?? []), dir].slice(-50) });
  };
  const select = (id: number | null) => update({ selected: id !== null && id === selected ? null : id });

  /** Saves the list of the tab shown to the Downloads folder: the entries of the folder on the map, or the large or duplicate files as listed. */
  const exportList = async () => {
    if (!root || (tab === "map" && !info)) return;
    setExporting(true);
    try {
      const api = await backend;
      let sheet: Sheet | null;
      if (tab === "map" && info) {
        const found = await api.children(root, dir, 2000);
        const base = info.path.endsWith("\\") ? info.path : `${info.path}\\`;
        sheet = {
          title: "tabMap",
          drive: root,
          header: fileHeader(),
          rows: found.entries.map((entry) => {
            const row = fileRow(base + entry.name, entry.name, entry.size, entry.modified, entry.kind);
            if (entry.dir) row[5] = t("folders");
            return row;
          }),
        };
      } else sheet = (tab === "large" ? largeExport : dupesExport).current?.() ?? null;
      if (!sheet) return;
      onExported?.(await api.exportCsv(exportName(sheet.title, sheet.drive), csv(sheet.header, sheet.rows)));
    } catch {
      onExported?.(null);
    } finally {
      setExporting(false);
    }
  };

  /** The menu of an entry of the map, the table or the list beside them. Nothing on it removes. */
  const ask = async (id: number, x: number, y: number) => {
    if (!root) return;
    const target = root;
    update({ selected: id });
    const found = await (await backend).node(target, id).catch(() => null);
    if (!found) return;
    const folder = found.entry.dir ? found.path : parentOf(found.path);
    const folderId = found.entry.dir ? id : found.crumbs.length > 1 ? found.crumbs[found.crumbs.length - 2].id : null;
    setMenu({
      x,
      y,
      items: [
        { icon: "play", label: t("open"), run: () => (found.entry.dir ? open(id) : void backend.then((api) => api.orgOpen(found.path)).catch(() => {})) },
        { icon: "open", label: t("reveal"), run: () => void backend.then((api) => api.reveal(found.path)) },
        { icon: "dup", label: t("copyPath"), run: () => void navigator.clipboard?.writeText(found.path).catch(() => {}) },
        "line",
        { icon: "folder", label: t("openInOrganize"), disabled: !onOrganize, run: () => onOrganize?.(folder, found.entry.dir ? null : found.path) },
        {
          icon: "big",
          label: t("showInLarge"),
          disabled: folderId === null,
          run: () => {
            if (folderId === null) return;
            open(folderId);
            setTab("large");
          },
        },
        "line",
        { icon: "open", label: t("protectFolder"), disabled: found.advice.level === "protected", run: () => void protectFolder(folder).catch(() => {}) },
      ],
    });
  };

  const parent = info && info.crumbs.length > 1 ? info.crumbs[info.crumbs.length - 2].id : null;
  // Back returns to the directory shown before; without one, to the parent.
  const previous = view && view.history.length > 0 ? view.history[view.history.length - 1] : parent;
  const back = () => {
    if (!view || previous === null) return;
    update({ dir: previous, selected: null, history: view.history.slice(0, -1) });
  };
  backRef.current = () => {
    // Like the back button of the screen: without a folder shown before, the parent.
    if (!ready || !view || previous === null) return false;
    back();
    return true;
  };
  // A long path keeps its first and its last parts; the middle is folded.
  const crumbs = info?.crumbs ?? [];
  const folded = crumbs.length > 4 ? [crumbs[0], null, ...crumbs.slice(-3)] : crumbs;
  // Where the selected entry lies below the shown folder; at most the last
  // three steps are shown.
  const shownAt = detail ? detail.crumbs.findIndex((crumb) => crumb.id === dir) : -1;
  const trail = detail && selected !== null && shownAt >= 0 ? detail.crumbs.slice(shownAt + 1) : [];
  const trailShown = trail.slice(-3);
  const shown = detail ?? info;
  return (
    <>
      {/* Before a scan the drive cards below carry the same choices. */}
      {ready && (
        <div className="head">
          <div className="dchips">
            {drives.map((item) => {
              const itemUsed = item.total_bytes - item.free_bytes;
              return (
                <span key={item.root} className={`dchip num${item.root === root ? " on" : ""}`} onClick={() => setRoot(item.root)}>
                  {/* Always present, so that the chips keep their width. */}
                  <i className={`state${scanning?.drive === item.root ? " run" : views[item.root] ? " done" : ""}`} />
                  <b>{item.root.replace(/\\$/, "")}</b>
                  <span className="m">
                    <u style={{ width: `${percent(itemUsed, item.total_bytes)}%` }} />
                  </span>
                  {item.root === root && (
                    <small>
                      {size(itemUsed)} / {size(item.total_bytes)}
                      <em>
                        {" "}
                        · {t("free")} {size(item.free_bytes)}
                      </em>
                    </small>
                  )}
                </span>
              );
            })}
          </div>
          <span className="sp" />
          <button className="btn pri" disabled={!root} onClick={() => void start()}>
            <Icon name="scan" />
            {t("rescan")}
          </button>
        </div>
      )}

      <div className="cont">
        {!ready && (
          <div className="drives wide">
            {drives.map((item) => {
              const itemUsed = item.total_bytes - item.free_bytes;
              const done = views[item.root]?.done;
              const kinds = done && done.bytes > 0 ? done.kind_bytes : null;
              const running = scanning?.drive === item.root ? scanning : null;
              return (
                <div key={item.root} className={`card mini${item.root === root ? " on" : ""}`} onClick={() => setRoot(item.root)}>
                  <div className="row">
                    <b>{driveName(item)}</b>
                    {failed === item.root && <span className="tag warn">{t("failed")}</span>}
                    <span className="sp" />
                    <span className="sub num small">{done ? `${t("scanned")} ${when(done.finished_at)}` : t("notScanned")}</span>
                    {running ? (
                      <button
                        className="btn compact"
                        onClick={(event) => {
                          event.stopPropagation();
                          void backend.then((api) => api.scanCancel());
                        }}
                      >
                        {t("cancel")}
                      </button>
                    ) : (
                      <button
                        className={`btn compact${done ? "" : " pri"}`}
                        onClick={(event) => {
                          event.stopPropagation();
                          setRoot(item.root);
                          if (!done) void start(item.root);
                        }}
                      >
                        <Icon name={done ? "map" : "scan"} />
                        {t(done ? "open" : "scan")}
                      </button>
                    )}
                  </div>
                  <div className="row base">
                    <span className="amt num">{size(itemUsed)}</span>
                    <span className="sub">
                      {t("used")} / {size(item.total_bytes)}
                    </span>
                    <span className="sp" />
                    <span className="sub">
                      {t("free")} <b>{size(item.free_bytes)}</b>
                    </span>
                  </div>
                  <div className="bar big">
                    {kinds && done ? (
                      kinds.map((bytes, kind) => (
                        <i key={kind} style={{ width: `${(percent(bytes, done.bytes) * percent(itemUsed, item.total_bytes)) / 100}%`, background: KIND_COLORS[kind] }} />
                      ))
                    ) : (
                      <i style={{ width: `${percent(itemUsed, item.total_bytes)}%` }} />
                    )}
                  </div>
                  {running ? (
                    <div className="legend scanning">
                      <span className="spin small" />
                      <b>{t("scanning")}</b>
                      <span className="num">
                        {t("files")} {count(running.progress?.files ?? 0)}
                      </span>
                      <span className="num">{size(running.progress?.bytes ?? 0)}</span>
                      <span className="num">
                        {(running.progress?.seconds ?? 0).toFixed(1)} {t("seconds")}
                      </span>
                    </div>
                  ) : (
                    <div className="legend">
                      {kinds &&
                        kinds
                          .map((bytes, kind) => ({ bytes, kind }))
                          .filter((part) => part.bytes > 0)
                          .sort((a, b) => b.bytes - a.bytes)
                          .slice(0, 4)
                          .map((part) => (
                            <span key={part.kind} className="num">
                              <i style={{ background: KIND_COLORS[part.kind] }} />
                              {t(KIND_NAMES[part.kind])} {size(part.bytes)}
                            </span>
                          ))}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}

        {ready && view && info && (
          <>
            <div className="row crumbrow">
              <div className="bigtabs">
                <span className={tab === "map" ? "on" : ""} onClick={() => setTab("map")}>
                  {t("tabMap")}
                </span>
                <span className={tab === "large" ? "on" : ""} onClick={() => setTab("large")}>
                  {t("bigFiles")}
                </span>
                <span className={tab === "dupes" ? "on" : ""} onClick={() => setTab("dupes")}>
                  {t("duplicates")}
                  {dupesBytes !== null && dupesBytes > 0 && <i className="num">{size(dupesBytes)}</i>}
                </span>
              </div>
              <button className="btn icon" disabled={previous === null} title={t("back")} onClick={back}>
                <Icon name="back" />
              </button>
              <div className="crumb">
                {folded.map((crumb, index) => (
                  <Fragment key={crumb?.id ?? "fold"}>
                    {index > 0 && <i className="sep" />}
                    {crumb === null ? (
                      <span className="crumbmore" onClick={() => open(crumbs[crumbs.length - 4].id)}>
                        …
                      </span>
                    ) : (
                      <span className={`${index === 0 ? "root" : ""}${index === folded.length - 1 ? " cur" : ""}`} title={crumb.name} onClick={() => open(crumb.id)}>
                        {crumb.name}
                      </span>
                    )}
                  </Fragment>
                ))}
                {trail.length > trailShown.length && (
                  <>
                    <i className="sep" />
                    <span className="crumbmore picked" onClick={() => open(trail[trail.length - trailShown.length - 1].id)}>
                      …
                    </span>
                  </>
                )}
                {trailShown.map((crumb, index) => (
                  <Fragment key={`pick-${crumb.id}`}>
                    <i className="sep" />
                    <span
                      className={`picked${index === trailShown.length - 1 ? " last" : ""}`}
                      title={crumb.name}
                      onClick={() => (index === trailShown.length - 1 && !detail?.entry.dir ? undefined : open(crumb.id))}
                    >
                      {crumb.name}
                    </span>
                  </Fragment>
                ))}
              </div>
              <span className="tag p num">
                {size(info.entry.size)} · {t("files")} {count(info.entry.files)}
              </span>
              {failed === root && <span className="tag warn">{t("failed")}</span>}
              {view.done.cancelled && <span className="tag warn">{t("cancelled")}</span>}
              {view.done.errors > 0 && (
                <span className="tag lock num">
                  {t("unread")} {count(view.done.errors)}
                </span>
              )}
              <button className="btn exportbtn" disabled={exporting || !onExported || (tab === "dupes" && dupesBytes === null)} onClick={() => void exportList()}>
                <Icon name="save" />
                {t("exportList")}
              </button>
            </div>
            {tab === "large" && root && <Large drive={root} scanId={scanId} within={dir} onStatus={setLargeStatus} onShowInMap={(id) => void showInMap(root, id, null)} exportRef={largeExport} />}
            {tab === "map" && (
            <div className="split">
              <div className="card stage">
                <div className="stagebar">
                  <div className="seg">
                    {(["map", "table", "kinds"] as const).map((option) => (
                      <span key={option} className={mode === option ? "on" : ""} onClick={() => setMode(option)}>
                        {t(option === "map" ? "viewMap" : option === "table" ? "viewTable" : "viewKinds")}
                      </span>
                    ))}
                  </div>
                  <span className="sp" />
                  {mode === "map" && (
                    <div className="seg">
                      <span className={colorBy === "kind" ? "on" : ""} onClick={() => setColorBy("kind")}>
                        {t("colorKind")}
                      </span>
                      <span className={colorBy === "age" ? "on" : ""} onClick={() => setColorBy("age")}>
                        {t("colorAge")}
                      </span>
                    </div>
                  )}
                </div>
                <div className="stagebody" ref={stage}>
                {mode === "kinds" && (
                  <div className="kinds">
                    {view.done.kind_bytes
                      .map((bytes, kind) => ({ bytes, kind }))
                      .filter((item) => item.bytes > 0)
                      .sort((a, b) => b.bytes - a.bytes)
                      .map((item) => (
                        <div key={item.kind} className="kindrow">
                          <i className="dot" style={{ background: KIND_COLORS[item.kind] }} />
                          <b>{t(KIND_NAMES[item.kind])}</b>
                          <span className="bar">
                            <i style={{ width: `${percent(item.bytes, view.done.bytes)}%`, background: KIND_COLORS[item.kind] }} />
                          </span>
                          <span className="num sub">{percent(item.bytes, view.done.bytes).toFixed(1)}%</span>
                          <b className="num">{size(item.bytes)}</b>
                        </div>
                      ))}
                  </div>
                )}
                {mode === "table" && root && (
                  <FolderTable drive={root} root={dir} rootSize={info.entry.size} scanId={shownId} selected={selected} onSelect={(id) => select(id)} onOpen={open} onMenu={(id, x, y) => void ask(id, x, y)} />
                )}
                {mode === "map" && area.width > 0 && (
                  <Treemap
                    tiles={tiles}
                    width={area.width}
                    height={area.height}
                    selected={selected}
                    highlight={rowHover}
                    colorBy={colorBy}
                    onSelect={(tile) => select(tile && tile.id >= 0 ? tile.id : null)}
                    onOpen={open}
                    onMenu={(tile, x, y) => void ask(tile.id, x, y)}
                    onHover={(chain) => setMapHover(chain.find((id) => list?.entries.some((item) => item.id === id)) ?? null)}
                    onPaint={LAB ? (paint) => setTiming((current) => (Math.abs(current.paint - paint) < 0.05 ? current : { ...current, paint })) : undefined}
                  />
                )}
                </div>
                {mode === "map" && (
                  <div className="stagefoot">
                    {(colorBy === "kind" ? KIND_COLORS : AGE_COLORS).map((color, index) => (
                      <span key={color}>
                        <i style={{ background: color }} />
                        {t(colorBy === "kind" ? KIND_NAMES[index] : AGE_LABELS[index])}
                      </span>
                    ))}
                  </div>
                )}
              </div>
              <div className="card side2">
                <div className="hd">
                  <i className="dot dir" />
                  <b>{list?.name ?? info.crumbs[info.crumbs.length - 1].name}</b>
                  <span className="sub num">{size(list?.size ?? info.entry.size)}</span>
                  <span className="sp" />
                  <span className="sub">{t("sortBySize")}</span>
                </div>
                <div className="tabs">
                  <span className={panel === "entries" ? "on" : ""} onClick={() => setPanel("entries")}>
                    {t("items")} {count(list?.total ?? 0)}
                  </span>
                  <span className={panel === "growth" ? "on" : ""} onClick={() => setPanel("growth")}>
                    {t("grownSince")} {count(overview?.growth.length ?? 0)}
                  </span>
                </div>
                {panel === "growth" && (
                  <div className="list">
                    {overview?.previous_at == null && <div className="sub none">{t("noPrevious")}</div>}
                    {overview?.previous_at != null && overview.growth.length === 0 && <div className="sub none">{t("noGrowth")}</div>}
                    {overview?.growth.map((item) => (
                      <div key={item.path} className="grown">
                        <div className="grow">
                          <div className="nm">{item.path.split("\\").slice(-2).join(" › ")}</div>
                          <div className="path" title={item.path}>
                            {item.path}
                          </div>
                        </div>
                        <b className="num up">+{size(item.after - item.before)}</b>
                      </div>
                    ))}
                  </div>
                )}
                <div className="list" ref={rows} hidden={panel !== "entries"} onMouseLeave={() => setRowHover(null)}>
                  {list?.entries.map((item) => (
                    <div
                      key={item.id}
                      data-id={item.id}
                      className={`it${item.id === selected ? " on" : ""}${item.id === mapHover ? " hov" : ""}`}
                      onMouseEnter={() => setRowHover(item.id)}
                      onClick={() => select(item.id)}
                      onDoubleClick={() => item.dir && open(item.id)}
                      onContextMenu={(event) => void ask(item.id, event.clientX, event.clientY)}
                    >
                      <i className={item.dir ? "dot dir" : "dot"} style={{ background: KIND_COLORS[item.kind] }} />
                      <div className="grow">
                        <div className="nm">
                          <span>{item.name}</span>
                          <Marks entry={item} />
                        </div>
                        <div className="bar">
                          <i style={{ width: `${percent(item.size, list.size)}%`, background: KIND_COLORS[item.kind] }} />
                        </div>
                      </div>
                      <b className="num">{size(item.size)}</b>
                    </div>
                  ))}
                  {list && list.total > list.entries.length && (
                    <div className="it more sub num">
                      {t("more")} {count(list.total - list.entries.length)}
                    </div>
                  )}
                </div>
                {shown && (
                  <div className={`info${detail ? " picked" : ""}`}>
                    <div className="row">
                      <b className="nm">{shown.crumbs[shown.crumbs.length - 1].name}</b>
                      <Marks entry={shown.entry} />
                      {shown.entry.partial && <span className="tag lock">{t("partlyUnread")}</span>}
                    </div>
                    <AdviceLine advice={shown.advice} />
                    <div className="k">
                      <span>{t("size")}</span>
                      <b className="num">{size(shown.entry.size)}</b>
                      {shown.entry.dir && (
                        <>
                          <span>{t("files")}</span>
                          <span className="num">{count(shown.entry.files)}</span>
                        </>
                      )}
                      {shown.entry.modified > 0 && (
                        <>
                          <span>{t("modified")}</span>
                          <span className="num">{day(shown.entry.modified)}</span>
                        </>
                      )}
                      <span>{t("location")}</span>
                      <span className="path">{shown.path}</span>
                    </div>
                    <div className="row">
                      {detail && detail.entry.dir && (
                        <button className="btn pri" onClick={() => open(detail.entry.id)}>
                          {t("open")}
                        </button>
                      )}
                      <button className="btn" onClick={() => void backend.then((api) => api.reveal(shown.path))}>
                        <Icon name="open" />
                        {t("reveal")}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            </div>
            )}
          </>
        )}
        {/* Kept mounted so that a comparison keeps reporting while something else is shown. */}
        <div className="tabpane" hidden={!(ready && tab === "dupes")}>
          <Dupes
            visible={visible && ready && tab === "dupes"}
            onScan={(target) => {
              setRoot(target);
              void start(target);
            }}
            onStatus={setDupesStatus}
            onReclaimable={setDupesBytes}
            onShowInMap={(target, id, path) => void showInMap(target, id, path)}
            exportRef={dupesExport}
          />
        </div>
      </div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}
