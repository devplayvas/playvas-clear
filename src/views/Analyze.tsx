import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { Advice, Children, Cleanable, Drive, Entry, NodeInfo, ScanDone, ScanProgress, Tile } from "../api";
import { count, percent, size } from "../format";
import { localized, t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { FolderTable } from "./FolderTable";
import { KIND_COLORS, Treemap } from "./Treemap";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const LIST_LIMIT = 300;

/** What is shown for one scanned drive; kept while other drives are viewed. */
interface View {
  done: ScanDone;
  dir: number;
  selected: number | null;
  /** Directories visited before the current one, for going back. */
  history: number[];
}

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

function driveName(drive: Drive): string {
  const letter = drive.root.replace(/\\$/, "");
  const fallback = drive.kind === "removable" ? t("removableDisk") : drive.kind === "network" ? t("networkDrive") : t("localDisk");
  return `${drive.label || fallback} (${letter})`;
}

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
  /** A drive, and optionally one of its folders, to show. */
  jump: { drive: string; folder?: number; request: number } | null;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
}

export function Analyze({ visible, jump, onStatus }: Props) {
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
  /** What the side list shows: the folder's entries or cleanable folders. */
  const [panel, setPanel] = useState<"entries" | "cleanable">("entries");
  const [cleanable, setCleanable] = useState<Cleanable[]>([]);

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

  // Follow a request from another screen.
  const jumpRequest = jump?.request ?? 0;
  useEffect(() => {
    if (!jump) return;
    setRoot(jump.drive);
    if (jump.folder !== undefined) {
      const folder = jump.folder;
      setViews((current) => {
        const shown = current[jump.drive];
        return shown ? { ...current, [jump.drive]: { ...shown, dir: folder, selected: null, history: [...shown.history, shown.dir].slice(-50) } } : current;
      });
    }
    // Only a new request counts, not a re-render with the same one.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jumpRequest]);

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
  }, [ready, hasInfo, visible]);

  // Directory contents: breadcrumb and list.
  useEffect(() => {
    if (!ready || !root) {
      setInfo(null);
      setList(null);
      setTiles([]);
      return;
    }
    let active = true;
    void backend.then(async (api) => {
      const [nodeInfo, children] = await Promise.all([api.node(root, dir), api.children(root, dir, LIST_LIMIT)]);
      if (active) {
        setInfo(nodeInfo);
        setList(children);
      }
    });
    return () => {
      active = false;
    };
  }, [ready, root, dir, scanId]);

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
  }, [ready, root, dir, scanId, area]);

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
  }, [ready, root, selected, scanId]);

  useEffect(() => {
    if (!ready || !root) {
      setCleanable([]);
      setPanel("entries");
      return;
    }
    let active = true;
    void backend.then(async (api) => {
      const found = await api.cleanable(root).catch(() => []);
      if (active) setCleanable(found);
    });
    return () => {
      active = false;
    };
  }, [ready, root, scanId]);

  // The top-level entry the selection belongs to, i.e. its row in the list.
  const selectedRow = useMemo(() => {
    if (selected === null) return null;
    const byId = new Map(tiles.filter((tile) => tile.id >= 0).map((tile) => [tile.id, tile]));
    let tile = byId.get(selected);
    while (tile && tile.depth > 0) tile = byId.get(tile.parent);
    return tile ? tile.id : selected;
  }, [tiles, selected]);

  useEffect(() => {
    if (selectedRow === null) return;
    rows.current?.querySelector(`[data-id="${selectedRow}"]`)?.scrollIntoView({ block: "nearest" });
  }, [selectedRow, list]);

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
  }, [visible, ready, doneAt, mode, timing.fetch, timing.paint, tiles.length]);

  const start = useCallback(async () => {
    if (!root) return;
    const api = await backend;
    setFailed(null);
    setScanning({ drive: root, progress: null });
    generation.current = await api.scanStart(root);
  }, [root]);

  const open = (id: number) => {
    if (id === dir) return;
    update({ dir: id, selected: null, history: [...(view?.history ?? []), dir].slice(-50) });
  };
  const select = (id: number | null) => update({ selected: id !== null && id === selected ? null : id });

  const parent = info && info.crumbs.length > 1 ? info.crumbs[info.crumbs.length - 2].id : null;
  // Back returns to the directory shown before; without one, to the parent.
  const previous = view && view.history.length > 0 ? view.history[view.history.length - 1] : parent;
  const back = () => {
    if (!view || previous === null) return;
    update({ dir: previous, selected: null, history: view.history.slice(0, -1) });
  };
  // A long path keeps its first and its last parts; the middle is folded.
  const crumbs = info?.crumbs ?? [];
  const folded = crumbs.length > 4 ? [crumbs[0], null, ...crumbs.slice(-3)] : crumbs;
  const shown = detail ?? info;
  const drive = drives.find((item) => item.root === root);
  const used = drive ? drive.total_bytes - drive.free_bytes : 0;
  // Only folders a rule covers as a whole count as space that can be freed.
  // One row per rule: its locations added up, the largest one first.
  const cleanableGroups = useMemo(() => {
    const groups = new Map<string, { name: string; items: Cleanable[]; size: number }>();
    for (const item of cleanable) {
      const name = localized(item.name);
      const group = groups.get(name) ?? { name, items: [], size: 0 };
      group.items.push(item);
      group.size += item.size;
      groups.set(name, group);
    }
    return [...groups.values()].sort((a, b) => b.size - a.size);
  }, [cleanable]);
  const freeable = cleanable.filter((item) => item.whole && item.level === "safe").reduce((sum, item) => sum + item.size, 0);

  const status = (item: Drive) => {
    if (scanning?.drive === item.root) return <span className="spin small" />;
    const result = views[item.root];
    return result ? (
      <span className="sub num">
        {t("scanned")} {when(result.done.finished_at)}
      </span>
    ) : null;
  };

  return (
    <>
      <div className="head">
        <h1>{t("analyze")}</h1>
        {ready && drive && (
          <div className="usage num">
            <span className="bar">
              <i style={{ width: `${percent(used, drive.total_bytes)}%` }} />
            </span>
            <b>{size(used)}</b>
            <span className="sub">
              / {size(drive.total_bytes)} · {t("free")} {size(drive.free_bytes)}
            </span>
          </div>
        )}
        <span className="sp" />
        <div className="seg">
          {drives.map((item) => (
            <span key={item.root} className={item.root === root ? "on" : ""} onClick={() => setRoot(item.root)}>
              {item.root.replace(/\\$/, "")}
              {/* Always present, so that the tabs keep their width. */}
              <i className={`state${scanning?.drive === item.root ? " run" : views[item.root] ? " done" : ""}`} />
            </span>
          ))}
        </div>
        {scanningHere ? (
          <button className="btn" onClick={() => void backend.then((api) => api.scanCancel())}>
            {t("cancel")}
          </button>
        ) : (
          <button className="btn pri" disabled={!root} onClick={() => void start()}>
            <Icon name="scan" />
            {view ? t("rescan") : t("scan")}
          </button>
        )}
      </div>

      <div className="cont">
        {!ready && drive && (
          <>
            <div className="card drivecard">
              <div className="row">
                <b className="dname">{driveName(drive)}</b>
                <span className="tag p">{drive.file_system}</span>
                {failed === drive.root && <span className="tag warn">{t("failed")}</span>}
              </div>
              <div className="row base">
                <span className="amt num">{size(used)}</span>
                <span className="sub">
                  {t("used")} / {size(drive.total_bytes)}
                </span>
                <span className="sp" />
                <span className="sub">
                  {t("free")} <b>{size(drive.free_bytes)}</b>
                </span>
              </div>
              <div className="bar big">
                <i style={{ width: `${percent(used, drive.total_bytes)}%` }} />
              </div>
              {scanningHere ? (
                <div className="scanning">
                  <span className="spin" />
                  <b>{t("scanning")}</b>
                  <span className="num">
                    {t("files")} {count(scanning?.progress?.files ?? 0)}
                  </span>
                  <span className="num">
                    {t("folders")} {count(scanning?.progress?.dirs ?? 0)}
                  </span>
                  <span className="num">{size(scanning?.progress?.bytes ?? 0)}</span>
                  <span className="num sub">
                    {(scanning?.progress?.seconds ?? 0).toFixed(1)} {t("seconds")}
                  </span>
                  <span className="sp" />
                  <button className="btn" onClick={() => void backend.then((api) => api.scanCancel())}>
                    {t("cancel")}
                  </button>
                </div>
              ) : (
                <div className="scanning">
                  <button className="btn pri large" onClick={() => void start()}>
                    <Icon name="scan" />
                    {t("scan")}
                  </button>
                </div>
              )}
            </div>
            {drives.length > 1 && (
              <div className="drives">
                {drives
                  .filter((item) => item.root !== root)
                  .map((item) => (
                    <div key={item.root} className="card mini" onClick={() => setRoot(item.root)}>
                      <div className="row">
                        <b>{driveName(item)}</b>
                        <span className="sp" />
                        {status(item)}
                      </div>
                      <div className="bar">
                        <i style={{ width: `${percent(item.total_bytes - item.free_bytes, item.total_bytes)}%` }} />
                      </div>
                      <div className="row sub num small">
                        {size(item.total_bytes - item.free_bytes)} / {size(item.total_bytes)}
                        <span className="sp" />
                        {t("free")} {size(item.free_bytes)}
                      </div>
                    </div>
                  ))}
              </div>
            )}
          </>
        )}

        {ready && view && info && (
          <>
            <div className="row crumbrow">
              <button className="btn icon" disabled={previous === null} title={t("back")} onClick={back}>
                <Icon name="back" />
              </button>
              <div className="crumb">
                {folded.map((crumb, index) =>
                  crumb === null ? (
                    <span key="fold" className="fold" onClick={() => open(crumbs[crumbs.length - 4].id)}>
                      …
                    </span>
                  ) : (
                    <span key={crumb.id} className={index === folded.length - 1 ? "cur" : ""} title={crumb.name} onClick={() => open(crumb.id)}>
                      {crumb.name}
                    </span>
                  ),
                )}
              </div>
              <span className="tag p num">
                {size(info.entry.size)} · {t("files")} {count(info.entry.files)}
              </span>
              {view.done.cancelled && <span className="tag warn">{t("cancelled")}</span>}
              {view.done.errors > 0 && (
                <span className="tag lock num">
                  {t("unread")} {count(view.done.errors)}
                </span>
              )}
              {freeable > 0 && (
                <span className="tag safe num link" onClick={() => setPanel("cleanable")}>
                  {t("cleanable")} {size(freeable)}
                </span>
              )}
            </div>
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
                  <FolderTable drive={root} root={dir} rootSize={info.entry.size} scanId={scanId} selected={selected} onSelect={(id) => select(id)} onOpen={open} />
                )}
                {mode === "map" && area.width > 0 && (
                  <Treemap
                    tiles={tiles}
                    width={area.width}
                    height={area.height}
                    selected={selected}
                    highlight={rowHover}
                    onSelect={(tile) => select(tile && tile.id >= 0 ? tile.id : null)}
                    onOpen={(tile) => open(tile.enter)}
                    onHover={(tile) => setMapHover(tile && tile.id >= 0 ? tile.id : null)}
                    onPaint={LAB ? (paint) => setTiming((current) => (Math.abs(current.paint - paint) < 0.05 ? current : { ...current, paint })) : undefined}
                  />
                )}
                </div>
              </div>
              <div className="card side2">
                <div className="hd">
                  {cleanable.length > 0 ? (
                    <div className="seg">
                      <span className={panel === "entries" ? "on" : ""} onClick={() => setPanel("entries")}>
                        {t("items")} {count(list?.total ?? 0)}
                      </span>
                      <span className={panel === "cleanable" ? "on" : ""} onClick={() => setPanel("cleanable")}>
                        {t("cleanable")} {count(cleanableGroups.length)}
                      </span>
                    </div>
                  ) : (
                    <>
                      <b>{info.crumbs[info.crumbs.length - 1].name}</b>
                      <span className="sub num">
                        {t("items")} {count(list?.total ?? 0)}
                      </span>
                    </>
                  )}
                  <span className="sp" />
                  <span className="sub">{t("sortBySize")}</span>
                </div>
                {panel === "cleanable" && (
                  <div className="list">
                    {cleanableGroups.map((group) => {
                      const first = group.items[0];
                      return (
                        <div key={group.name} className="it" onClick={() => update({ dir: first.id, selected: null })}>
                          <i className="dot dir" style={{ background: first.level === "safe" ? "var(--safe)" : "var(--warn)" }} />
                          <div className="grow">
                            <div className="nm">
                              <span>{group.name}</span>
                              {!first.whole && <span className="tag lock">{t("partly")}</span>}
                            </div>
                            <div className="path one">{group.items.length > 1 ? `${t("location")} ${count(group.items.length)}` : first.path}</div>
                          </div>
                          <b className="num">{size(group.size)}</b>
                        </div>
                      );
                    })}
                  </div>
                )}
                <div className="list" ref={rows} hidden={panel !== "entries"} onMouseLeave={() => setRowHover(null)}>
                  {list?.entries.map((item) => (
                    <div
                      key={item.id}
                      data-id={item.id}
                      className={`it${item.id === selected ? " on" : item.id === selectedRow ? " has" : ""}${item.id === mapHover ? " hov" : ""}`}
                      onMouseEnter={() => setRowHover(item.id)}
                      onClick={() => select(item.id)}
                      onDoubleClick={() => item.dir && open(item.id)}
                    >
                      <i className={item.dir ? "dot dir" : "dot"} style={{ background: KIND_COLORS[item.kind] }} />
                      <div className="grow">
                        <div className="nm">
                          <span>{item.name}</span>
                          <Marks entry={item} />
                        </div>
                        <div className="bar">
                          <i style={{ width: `${percent(item.size, info.entry.size)}%`, background: KIND_COLORS[item.kind] }} />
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
          </>
        )}
      </div>
    </>
  );
}
