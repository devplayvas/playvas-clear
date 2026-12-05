import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { backend, protectFolder } from "../api";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import type { OrgItem, OrgList, OrgPlace, OrgProgress, OrgRefused, OrgSummary } from "../api";
import { count, day, parentOf, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { QUICK_LIMIT, quickFolders, setQuickFolders } from "../settings";
import { thumbnail } from "../thumbs";
import { KIND_COLORS } from "./Treemap";

type Sort = "kind" | "date" | "name" | "size";
type Layout = "icons" | "list";

/** Most entries of one folder that are drawn. */
const SHOWN_LIMIT = 2000;
/** Moving a folder, or more entries than this at once, asks first. */
const BULK_LIMIT = 100;

const PLACE_NAMES: Record<string, TextKey> = {
  desktop: "placeDesktop",
  downloads: "placeDownloads",
  documents: "placeDocuments",
  pictures: "placePictures",
  videos: "placeVideos",
  music: "placeMusic",
};
const REASONS: Record<string, TextKey> = {
  protected: "refProtected",
  intoProtected: "refProtected",
  leavesCloud: "refLeavesCloud",
  otherVolume: "refOtherVolume",
  intoItself: "refIntoItself",
  missing: "refMissing",
  noDestination: "refMissing",
  exists: "refExists",
  invalidName: "refInvalidName",
  notEmpty: "refNotEmpty",
  changed: "refChanged",
  link: "refLink",
  unverified: "refUnverified",
  noSpace: "refNoSpace",
  cancelled: "refCancelled",
  busy: "refBusy",
  failed: "refFailed",
};

/** A file icon, or for a picture or video in the icon view its thumbnail once Windows gives one. */
function FileIcon({ item, extension, thumbs }: { item: OrgItem; extension: string; thumbs: boolean }) {
  const [picture, setPicture] = useState<string | null>(null);
  const wanted = thumbs && (item.kind === 0 || item.kind === 1);
  useEffect(() => {
    setPicture(null);
    if (!wanted) return;
    let active = true;
    void thumbnail(item.path, item.modified).then((found) => active && setPicture(found));
    return () => {
      active = false;
    };
  }, [wanted, item.path, item.modified]);
  if (picture) return <img className="thumb" src={picture} alt="" draggable={false} />;
  return (
    <i className="sheet" style={{ ["--kind" as string]: KIND_COLORS[item.kind] }}>
      {extension && <b>{extension}</b>}
    </i>
  );
}

/** Where folders are dropped to add them to quick move. */
const QUICK = "::quick";

/** The drive of a path, as `c:`; paths on different drives are moved by copying. */
const driveOf = (path: string) => path.slice(0, 2).toLowerCase();
const SORTS: [Sort, TextKey][] = [
  ["kind", "sortKind"],
  ["date", "sortDate"],
  ["name", "sortName"],
  ["size", "sortSize"],
];

interface PaneState {
  list: OrgList | null;
  /** Folders shown before, oldest first. */
  history: string[];
  selected: string[];
  /** Where a range selection starts. */
  anchor: string | null;
}

type Ask =
  | { type: "failed"; items: OrgRefused[] }
  | { type: "bulk"; items: string[]; to: string }
  | { type: "conflict"; items: string[]; to: string; step: number }
  | { type: "extension"; path: string; name: string; from: string; to: string }
  | { type: "transfer"; items: { path: string; bytes: number; files: number; dir: boolean }[]; to: string; free: number | null };

interface Drag {
  items: string[];
  x: number;
  y: number;
  /** The folder under the pointer, if entries may be dropped there. */
  over: string | null;
}

interface Props {
  visible: boolean;
  /** Receives a function that steps back to the folder shown before and tells whether there was one. */
  backRef: { current: (() => boolean) | null };
  /** Receives a function that shows a folder in the pane in use, with `pick` selected if given. */
  openRef?: { current: ((folder: string, pick: string | null) => void) | null };
}

const EMPTY: PaneState = { list: null, history: [], selected: [], anchor: null };


function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1) : "";
}

function ordered(items: OrgItem[], sort: Sort): OrgItem[] {
  const byName = (a: OrgItem, b: OrgItem) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" });
  const rule: Record<Sort, (a: OrgItem, b: OrgItem) => number> = {
    name: byName,
    kind: (a, b) => a.kind - b.kind || extensionOf(a.name).localeCompare(extensionOf(b.name)) || byName(a, b),
    date: (a, b) => b.modified - a.modified || byName(a, b),
    size: (a, b) => b.size - a.size || byName(a, b),
  };
  // Folders always come first, as in the file manager of Windows.
  return [...items].sort((a, b) => Number(b.dir) - Number(a.dir) || (a.dir ? byName(a, b) : rule[sort](a, b)));
}

/** A short line that says how many requests were refused and why. */
function reasons(refused: OrgRefused[]): string {
  const counts = new Map<TextKey, number>();
  for (const item of refused) {
    const key = REASONS[item.reason] ?? "refFailed";
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return [...counts].map(([key, n]) => `${t(key)} ${count(n)}`).join(" · ");
}

export function Organize({ visible, backRef, openRef }: Props) {
  const [places, setPlaces] = useState<OrgPlace[]>([]);
  const [panes, setPanes] = useState<[PaneState, PaneState]>([EMPTY, EMPTY]);
  const [active, setActive] = useState<0 | 1>(0);
  const [two, setTwo] = useState(true);
  const [sort, setSort] = useState<Sort>("kind");
  const [layout, setLayout] = useState<Layout>("icons");
  // What was cut or copied, and whether a folder is among it.
  const [cut, setCutState] = useState<{ paths: string[]; folders: boolean; copy: boolean }>({ paths: [], folders: false, copy: false });
  const setCut = (items: OrgItem[], copy = false) => setCutState({ paths: items.map((item) => item.path), folders: items.some((item) => item.dir), copy });
  // The copy or move to another drive under way.
  const [carrying, setCarrying] = useState<(OrgProgress & { copy: boolean; to: string }) | null>(null);
  const [renaming, setRenaming] = useState<{ pane: 0 | 1; path: string; value: string } | null>(null);
  const [addressing, setAddressing] = useState<{ pane: 0 | 1; value: string } | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [summary, setSummary] = useState<OrgSummary>({ moves: 0, renames: 0, folders: 0, copies: 0, steps: 0 });
  const [tree, setTree] = useState<Record<string, OrgItem[]>>({});
  const [drag, setDrag] = useState<Drag | null>(null);
  // Folders reached with the keys 1 to 9.
  const [quick, setQuickState] = useState<string[]>(quickFolders);
  const setQuick = (paths: string[]) => {
    setQuickState(paths);
    setQuickFolders(paths);
  };
  const addQuick = (paths: string[]) => setQuick([...now.current.quick, ...paths.filter((path) => !now.current.quick.includes(path))].slice(0, QUICK_LIMIT));
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  // The latest state, for handlers that are registered once.
  const now = useRef({ panes, active, renaming, ask, drag, addressing, cut, sort, two, carrying, quick });
  now.current = { panes, active, renaming, ask, drag, addressing, cut, sort, two, carrying, quick };
  const press = useRef<{ x: number; y: number; item: OrgItem; pane: 0 | 1 } | null>(null);
  // The path whose name is being edited; cleared the moment the edit ends.
  const editing = useRef<string | null>(null);
  const beginRename = (index: 0 | 1, path: string, value: string) => {
    editing.current = path;
    setRenaming({ pane: index, path, value });
  };
  const cancelRename = () => {
    editing.current = null;
    setRenaming(null);
  };
  const dragged = useRef(false);

  const say = useCallback((text: string) => {
    if (text) setNotice(text);
  }, []);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 4000);
    return () => clearTimeout(timer);
  }, [notice]);

  const patch = (index: 0 | 1, change: (pane: PaneState) => PaneState) =>
    setPanes((current) => (index === 0 ? [change(current[0]), current[1]] : [current[0], change(current[1])]));

  /** Shows a folder in a pane. `remember` puts the folder shown so far on its trail. */
  const show = useCallback(
    async (index: 0 | 1, path: string, remember = true) => {
      const api = await backend;
      try {
        const list = await api.orgList(path);
        patch(index, (pane) => ({
          list,
          history: remember && pane.list && pane.list.path !== list.path ? [...pane.history, pane.list.path].slice(-50) : pane.history,
          selected: [],
          anchor: null,
        }));
        return true;
      } catch (reason) {
        say(t(REASONS[String(reason)] ?? "refFailed"));
        return false;
      }
    },
    [say],
  );

  /** Reads both panes again, keeping what is still there selected. */
  const refresh = useCallback(async (select?: { pane: 0 | 1; paths: string[] }) => {
    const api = await backend;
    const lists = await Promise.all(
      now.current.panes.map(async (pane) => {
        for (let path: string | null = pane.list?.path ?? null; path; path = path.length > 3 ? parentOf(path) : null) {
          const list = await api.orgList(path).catch(() => null);
          if (list) return list;
        }
        return null;
      }),
    );
    setPanes((current) => {
      const next = current.map((pane, index) => {
        const list = lists[index];
        const names = new Set(list?.items.map((item) => item.path));
        const wanted = select && select.pane === index ? select.paths : pane.selected;
        return { ...pane, list, selected: wanted.filter((path) => names.has(path)), anchor: null };
      });
      return [next[0], next[1]];
    });
    setTree((current) => {
      // Folder lists of the tree are read again when they are opened next.
      void Promise.all(Object.keys(current).map(async (path) => [path, await api.orgList(path).then((list) => list.items.filter((item) => item.dir)).catch(() => null)] as const)).then((entries) =>
        setTree(Object.fromEntries(entries.filter((entry): entry is readonly [string, OrgItem[]] => entry[1] !== null))),
      );
      return current;
    });
  }, []);

  /** Shows `folder` in the pane in use, with `pick` selected and in view. */
  const reveal = async (folder: string, pick: string | null) => {
    const index = now.current.active;
    if (!(await show(index, folder)) || !pick) return;
    patch(index, (pane) => ({ ...pane, selected: [pick], anchor: pick }));
    requestAnimationFrame(() => document.querySelector<HTMLElement>(".screen:not([hidden]) .opane.on .oit.on")?.scrollIntoView?.({ block: "nearest" }));
  };
  // A folder asked for by another screen before the first visit has finished.
  const wanted = useRef<{ folder: string; pick: string | null } | null>(null);
  if (openRef)
    openRef.current = (folder, pick) => {
      if (started.current && now.current.panes[0].list) void reveal(folder, pick);
      else wanted.current = { folder, pick };
    };

  // How a copy or a move to another drive goes, and how it ended.
  useEffect(() => {
    let active = true;
    const stops: (() => void)[] = [];
    void backend.then(async (api) => {
      const progress = await api.onOrgProgress((event) => setCarrying((current) => (current ? { ...current, ...event } : current)));
      const done = await api.onOrgDone((event) => {
        setCarrying(null);
        setSummary(event.summary);
        if (!event.copy) setCut([]);
        const target = now.current.panes.findIndex((pane) => event.moved.length > 0 && pane.list?.path === parentOf(event.moved[0]));
        void refresh(target >= 0 ? { pane: target as 0 | 1, paths: event.moved } : undefined);
        const said = reasons(event.refused);
        say([event.cancelled ? t("refCancelled") : "", said].filter(Boolean).join(" · "));
      });
      if (active) stops.push(progress, done);
      else {
        progress();
        done();
      }
    });
    return () => {
      active = false;
      stops.forEach((stop) => stop());
    };
    // `refresh` and `say` keep their identity; the latest state is read through `now`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // First visit: the personal folders, and two of them side by side.
  const started = useRef(false);
  useEffect(() => {
    if (!visible || started.current) return;
    started.current = true;
    void backend.then(async (api) => {
      const found = await api.orgPlaces();
      setPlaces(found);
      setSummary(await api.orgSummary());
      const at = (key: string) => found.find((place) => place.key === key)?.path;
      const first = at("downloads") ?? at("desktop") ?? found[0]?.path;
      const second = at("documents") ?? found.find((place) => place.path !== first)?.path ?? first;
      if (first) await show(0, first, false);
      if (second) await show(1, second, false);
      const asked = wanted.current;
      wanted.current = null;
      if (asked) await reveal(asked.folder, asked.pick);
    });
  }, [visible, show]);
  // Later visits: other screens or programs may have changed the folders.
  useEffect(() => {
    if (visible && started.current && now.current.panes[0].list) void refresh();
  }, [visible, refresh]);

  const report = (refused: OrgRefused[]) => say(reasons(refused));

  /** Asks before entries go to another drive, with what each holds and the space there. */
  const askTransfer = async (items: string[], to: string) => {
    const api = await backend;
    const measured = await Promise.all(items.map((path) => api.orgMeasure([path], to).catch(() => null)));
    const dirs = new Set(now.current.panes.flatMap((pane) => pane.list?.items.filter((item) => item.dir).map((item) => item.path) ?? []));
    setAsk({
      type: "transfer",
      items: items.map((path, index) => ({ path, bytes: measured[index]?.bytes ?? 0, files: measured[index]?.files ?? 0, dir: dirs.has(path) })),
      to,
      free: measured.find((one) => one)?.free ?? null,
    });
  };

  /** Starts a copy, or a move to another drive; the outcome arrives with `onOrgDone`. */
  const carry = async (items: string[], to: string, copy: boolean) => {
    const api = await backend;
    setCarrying({ copy, to, done: 0, total: 0, index: 0, count: items.length });
    try {
      await api.orgCarry(items, to, copy);
    } catch (reason) {
      setCarrying(null);
      say(t(REASONS[String(reason)] ?? "refFailed"));
    }
  };

  const move = useCallback(
    async (items: string[], to: string, confirmed = false, withFolders = false) => {
      const sources = items.filter((path) => parentOf(path) !== to && path !== to);
      if (sources.length === 0) return;
      // To another drive: copied, compared, and the originals to the Recycle Bin, after a confirmation of its own.
      const far = sources.filter((path) => driveOf(path) !== driveOf(to));
      if (far.length > 0) {
        void askTransfer(far, to);
        if (far.length === sources.length) return;
      }
      const near = sources.filter((path) => !far.includes(path));
      if (near.length !== sources.length) return void move(near, to, confirmed, withFolders);
      const folders = withFolders || now.current.panes.some((pane) => pane.list?.items.some((item) => item.dir && sources.includes(item.path)));
      if (!confirmed && (sources.length > BULK_LIMIT || folders)) {
        setAsk({ type: "bulk", items: sources, to });
        return;
      }
      const api = await backend;
      const result = await api.orgMove(sources, to, false, null).catch((reason) => {
        say(t(REASONS[String(reason)] ?? "refFailed"));
        return null;
      });
      if (!result) return;
      setSummary(result.summary);
      setCut([]);
      const target = now.current.panes.findIndex((pane) => pane.list?.path === to);
      await refresh(target >= 0 ? { pane: target as 0 | 1, paths: result.moved } : undefined);
      // A folder that is another drive mounted below this one.
      const other = result.refused.filter((item) => item.reason === "otherVolume").map((item) => item.path);
      if (result.conflicts.length > 0) setAsk({ type: "conflict", items: result.conflicts, to, step: result.step });
      else if (other.length > 0) void askTransfer(other, to);
      report(result.refused.filter((item) => item.reason !== "otherVolume"));
    },
    // `report` only reads stable setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [refresh],
  );

  const keepBoth = async (items: string[], to: string, step: number) => {
    const api = await backend;
    const result = await api.orgMove(items, to, true, step);
    setSummary(result.summary);
    await refresh();
    report(result.refused);
  };

  const rename = async (path: string, name: string, confirmed = false) => {
    const before = path.slice(path.lastIndexOf("\\") + 1);
    const wanted = name.trim();
    // An edit that was cancelled, or has been committed already, is over.
    if (!confirmed && editing.current !== path) return;
    editing.current = null;
    setRenaming(null);
    if (!wanted || wanted === before) return;
    const isFile = now.current.panes.some((pane) => pane.list?.items.some((item) => item.path === path && !item.dir));
    const [from, to] = [extensionOf(before), extensionOf(wanted)];
    if (isFile && !confirmed && from.toLowerCase() !== to.toLowerCase()) {
      setAsk({ type: "extension", path, name: wanted, from, to });
      return;
    }
    const api = await backend;
    try {
      const done = await api.orgRename(path, wanted);
      setSummary(done.summary);
      setCut([]);
      await refresh({ pane: now.current.active, paths: [done.path] });
    } catch (reason) {
      say(t(REASONS[String(reason)] ?? "refFailed"));
    }
  };

  const newFolder = async () => {
    const pane = now.current.panes[now.current.active];
    if (!pane.list || pane.list.closed) return;
    const api = await backend;
    try {
      const done = await api.orgNewFolder(pane.list.path, t("newFolder"));
      setSummary(done.summary);
      await refresh({ pane: now.current.active, paths: [done.path] });
      beginRename(now.current.active, done.path, done.path.slice(done.path.lastIndexOf("\\") + 1));
    } catch (reason) {
      say(t(REASONS[String(reason)] ?? "refFailed"));
    }
  };

  const undo = async (all: boolean) => {
    const api = await backend;
    const result = await api.orgUndo(all);
    setSummary(result.summary);
    setCut([]);
    await refresh();
    say(`${t("restored")} ${count(result.restored)}`);
    // What could not be put back is listed, not only counted.
    if (result.failed.length > 0) setAsk({ type: "failed", items: result.failed });
  };

  const pane = panes[active];
  const selectedItems = useMemo(() => (pane.list?.items ?? []).filter((item) => pane.selected.includes(item.path)), [pane]);
  const movable = selectedItems.filter((item) => !item.locked);
  // Reads the latest state, because the keyboard handler is registered once.
  const startRename = () => {
    const current = now.current.panes[now.current.active];
    const chosen = (current.list?.items ?? []).filter((item) => current.selected.includes(item.path) && !item.locked);
    if (chosen.length === 1) beginRename(now.current.active, chosen[0].path, chosen[0].name);
  };
  /** Puts what was cut or copied into `to`. */
  const pasteTo = (to: string) => {
    const clip = now.current.cut;
    if (clip.paths.length === 0 || now.current.carrying) return;
    if (clip.copy) void carry(clip.paths, to, true);
    else void move(clip.paths, to, false, clip.folders);
  };
  const paste = () => {
    const to = now.current.panes[now.current.active].list;
    if (to && !to.closed) pasteTo(to.path);
  };
  const back = (index: 0 | 1) => {
    const trail = now.current.panes[index].history;
    if (trail.length === 0) return false;
    patch(index, (current) => ({ ...current, history: current.history.slice(0, -1) }));
    void show(index, trail[trail.length - 1], false);
    return true;
  };
  backRef.current = () => back(now.current.active);

  const click = (index: 0 | 1, item: OrgItem, event: React.MouseEvent, shown: OrgItem[]) => {
    if (dragged.current) return;
    setActive(index);
    patch(index, (current) => {
      if (event.shiftKey && current.anchor) {
        const [from, to] = [shown.findIndex((other) => other.path === current.anchor), shown.findIndex((other) => other.path === item.path)];
        if (from >= 0 && to >= 0) return { ...current, selected: shown.slice(Math.min(from, to), Math.max(from, to) + 1).map((other) => other.path) };
      }
      if (event.ctrlKey) {
        const has = current.selected.includes(item.path);
        return { ...current, selected: has ? current.selected.filter((path) => path !== item.path) : [...current.selected, item.path], anchor: item.path };
      }
      return { ...current, selected: [item.path], anchor: item.path };
    });
  };

  const open = (index: 0 | 1, item: OrgItem) => {
    if (item.dir) void show(index, item.path);
    else void backend.then((api) => api.orgOpen(item.path)).catch(() => {});
  };

  /** The menu of an item, or of the empty part of a pane when `item` is null. Nothing on it removes. */
  const openMenu = (event: React.MouseEvent, index: 0 | 1, item: OrgItem | null) => {
    event.preventDefault();
    event.stopPropagation();
    setActive(index);
    const state = now.current.panes[index];
    const here = state.list;
    if (!here) return;
    const canPaste = now.current.cut.paths.length > 0 && !here.closed;
    const pasteInto = pasteTo;
    if (!item) {
      setMenu({
        x: event.clientX,
        y: event.clientY,
        items: [
          { icon: "check", label: t("paste"), disabled: !canPaste, run: () => pasteInto(here.path) },
          { icon: "folder", label: t("newFolder"), disabled: here.closed, run: () => void newFolder() },
        ],
      });
      return;
    }
    // As in the file manager: an item outside the selection becomes the selection.
    const chosen = state.selected.includes(item.path) ? state.selected : [item.path];
    if (!state.selected.includes(item.path)) patch(index, (pane) => ({ ...pane, selected: [item.path], anchor: item.path }));
    const movable = here.items.filter((other) => chosen.includes(other.path) && !other.locked);
    const into = item.dir && !item.closed && chosen.length === 1;
    setMenu({
      x: event.clientX,
      y: event.clientY,
      items: [
        { icon: "play", label: t("open"), run: () => open(index, item) },
        { icon: "open", label: t("reveal"), run: () => void backend.then((api) => api.reveal(item.path)) },
        { icon: "dup", label: t("copyPath"), run: () => void navigator.clipboard?.writeText(item.path).catch(() => {}) },
        "line",
        { icon: "x", label: t("cut"), disabled: movable.length === 0, run: () => setCut(movable) },
        { icon: "dup", label: t("copy"), disabled: movable.length === 0, run: () => setCut(movable, true) },
        { icon: "check", label: t("paste"), disabled: !canPaste || (item.dir ? item.closed && chosen.length === 1 : false), run: () => pasteInto(into ? item.path : here.path) },
        { icon: "set", label: t("rename"), disabled: item.locked || chosen.length !== 1, run: () => beginRename(index, item.path, item.name) },
        "line",
        ...(item.dir ? [{ icon: "star" as const, label: t("addQuick"), disabled: now.current.quick.includes(item.path) || now.current.quick.length >= QUICK_LIMIT, run: () => addQuick([item.path]) }] : []),
        { icon: "open", label: t("protectFolder"), disabled: item.locked || (!item.dir && here.closed), run: () => void protectFolder(item.dir ? item.path : here.path).catch(() => {}) },
      ],
    });
  };

  /** The folders shown in either pane. */
  const folderPaths = () => new Set(now.current.panes.flatMap((pane) => pane.list?.items.filter((item) => item.dir).map((item) => item.path) ?? []));

  // Dragging inside the window, with pointer events.
  useEffect(() => {
    /** The folder under a point that takes what is being dragged. */
    const target = (x: number, y: number, items: string[]): string | null => {
      const element = (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>("[data-drop]");
      const path = element?.dataset.drop;
      if (!element || !path || element.dataset.closed === "1") return null;
      if (path === QUICK) return items.some((item) => folderPaths().has(item)) ? QUICK : null;
      if (items.some((item) => item === path || path.startsWith(`${item}\\`))) return null;
      if (items.every((item) => parentOf(item) === path)) return null;
      return path;
    };
    const stop = () => {
      press.current = null;
      if (!now.current.drag) return;
      setDrag(null);
      // The click that follows the release must not change the selection.
      setTimeout(() => (dragged.current = false), 0);
    };
    const onMove = (event: PointerEvent) => {
      const pressed = press.current;
      const current = now.current.drag;
      // The button was released somewhere the release could not be seen.
      if (event.buttons === 0) {
        stop();
        return;
      }
      if (pressed && !current) {
        if (Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < 6) return;
        const source = now.current.panes[pressed.pane];
        const chosen = source.selected.includes(pressed.item.path) ? source.list?.items.filter((item) => source.selected.includes(item.path) && !item.locked).map((item) => item.path) ?? [] : [pressed.item.path];
        if (!source.selected.includes(pressed.item.path)) patch(pressed.pane, (pane) => ({ ...pane, selected: [pressed.item.path], anchor: pressed.item.path }));
        setActive(pressed.pane);
        dragged.current = true;
        setDrag({ items: chosen, x: event.clientX, y: event.clientY, over: target(event.clientX, event.clientY, chosen) });
      } else if (current) {
        setDrag({ ...current, x: event.clientX, y: event.clientY, over: target(event.clientX, event.clientY, current.items) });
      }
    };
    const onUp = (event: PointerEvent) => {
      const current = now.current.drag;
      stop();
      // Judged again where the button is released: the view may have
      // scrolled under the pointer since it last moved.
      const over = current && target(event.clientX, event.clientY, current.items);
      if (current && over === QUICK) addQuick(current.items.filter((item) => folderPaths().has(item)));
      else if (current && over) void move(current.items, over);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && (now.current.drag || press.current)) stop();
    };
    const onScroll = () => {
      const current = now.current.drag;
      if (current) setDrag({ ...current, over: target(current.x, current.y, current.items) });
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", stop);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", stop);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [move]);

  // Keyboard, as in the file manager of Windows.
  useEffect(() => {
    if (!visible) return;
    const onKey = (event: KeyboardEvent) => {
      const state = now.current;
      if (state.renaming || state.addressing || (event.target as HTMLElement | null)?.tagName === "INPUT") return;
      if (state.ask) {
        if (event.key === "Escape") setAsk(null);
        return;
      }
      const current = state.panes[state.active];
      const key = event.key.toLowerCase();
      const digit = !event.ctrlKey && !event.altKey && !event.metaKey && /^[1-9]$/.test(event.key) ? Number(event.key) : 0;
      if (digit > 0) {
        // The selection goes to the folder of that key; to another drive after a confirmation.
        const to = state.quick[digit - 1];
        const chosen = current.list?.items.filter((item) => current.selected.includes(item.path) && !item.locked).map((item) => item.path) ?? [];
        if (!to || chosen.length === 0 || state.carrying) return;
        void move(chosen, to);
      } else if (event.key === "F2") startRename();
      else if (event.ctrlKey && event.shiftKey && key === "n") void newFolder();
      else if (event.ctrlKey && key === "a") patch(state.active, (pane) => ({ ...pane, selected: pane.list?.items.map((item) => item.path) ?? [] }));
      else if (event.ctrlKey && key === "x") setCut(current.list?.items.filter((item) => current.selected.includes(item.path) && !item.locked) ?? []);
      else if (event.ctrlKey && key === "c") setCut(current.list?.items.filter((item) => current.selected.includes(item.path) && !item.locked) ?? [], true);
      else if (event.ctrlKey && key === "v") paste();
      else if (event.ctrlKey && key === "z") void undo(false);
      else if (event.key === "Backspace" && current.list?.parent) void show(state.active, current.list.parent);
      else if (event.key === "Escape") {
        setCut([]);
        patch(state.active, (pane) => ({ ...pane, selected: [] }));
      } else if (event.key === "Enter" && current.selected.length === 1) {
        const item = current.list?.items.find((other) => other.path === current.selected[0]);
        if (item) open(state.active, item);
      } else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // The handlers read the latest state through `now`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible, show]);

  const toggleTree = async (path: string) => {
    if (tree[path]) {
      setTree((current) => Object.fromEntries(Object.entries(current).filter(([key]) => key !== path && !key.startsWith(path.endsWith("\\") ? path : `${path}\\`))));
      return;
    }
    const api = await backend;
    const list = await api.orgList(path).catch(() => null);
    if (list) setTree((current) => ({ ...current, [path]: list.items.filter((item) => item.dir) }));
  };

  const branch = (path: string, name: string, closed: boolean, depth: number): React.ReactNode => (
    <div key={path}>
      <div
        className={`tnode${pane.list?.path === path ? " on" : ""}${drag?.over === path ? " drop" : ""}${closed ? " shut" : ""}`}
        style={{ paddingLeft: 8 + depth * 14 }}
        data-drop={path}
        data-closed={closed ? "1" : "0"}
        onClick={() => void show(active, path)}
      >
        <i
          className={`twist${tree[path] ? " open" : ""}`}
          onClick={(event) => {
            event.stopPropagation();
            void toggleTree(path);
          }}
        />
        <i className="fold small" />
        <span title={name}>{name}</span>
      </div>
      {tree[path]?.map((child) => branch(child.path, child.name, child.closed, depth + 1))}
    </div>
  );

  const renderPane = (index: 0 | 1) => {
    const state = panes[index];
    const list = state.list;
    const shown = list ? ordered(list.items, sort) : [];
    const drawn = shown.slice(0, SHOWN_LIMIT);
    const total = shown.reduce((sum, item) => sum + item.size, 0);
    const picked = shown.filter((item) => state.selected.includes(item.path));
    return (
      <div key={index} className={`card opane${index === active ? " on" : ""}`} onPointerDown={() => setActive(index)}>
        <div className="obar">
          <button className="btn icon" disabled={state.history.length === 0} title={t("back")} onClick={() => back(index)}>
            <Icon name="back" />
          </button>
          <button className="btn icon" disabled={!list?.parent} title={t("up")} onClick={() => list?.parent && void show(index, list.parent)}>
            <Icon name="up" />
          </button>
          {addressing?.pane === index ? (
            <input
              className="addr"
              autoFocus
              value={addressing.value}
              onChange={(event) => setAddressing({ pane: index, value: event.target.value })}
              onBlur={() => setAddressing(null)}
              onKeyDown={(event) => {
                if (event.key === "Escape") setAddressing(null);
                if (event.key !== "Enter") return;
                const wanted = addressing.value.trim();
                setAddressing(null);
                if (wanted) void show(index, wanted);
              }}
            />
          ) : (
            <div className="crumb addr" onClick={() => list && setAddressing({ pane: index, value: list.path })}>
              {list?.crumbs.map((crumb, at) => (
                <Fragment key={crumb.path}>
                {at > 0 && <i className="sep" />}
                <span
                  className={at === list.crumbs.length - 1 ? "cur" : ""}
                  title={crumb.name}
                  onClick={(event) => {
                    event.stopPropagation();
                    void show(index, crumb.path);
                  }}
                >
                  {crumb.name}
                </span>
                </Fragment>
              ))}
            </div>
          )}
        </div>
        <div
          className={`oitems ${layout}${drag?.over === list?.path ? " drop" : ""}`}
          data-drop={list?.path}
          data-closed={list?.closed ? "1" : "0"}
          onClick={(event) => {
            if (event.target === event.currentTarget && !dragged.current) patch(index, (current) => ({ ...current, selected: [], anchor: null }));
          }}
          onContextMenu={(event) => event.target === event.currentTarget && openMenu(event, index, null)}
        >
          {list && shown.length === 0 && <div className="sub none">{t("emptyFolder")}</div>}
          {drawn.map((item) => {
            const edited = renaming?.path === item.path && renaming.pane === index;
            const extension = extensionOf(item.name).slice(0, 4).toUpperCase();
            return (
              <div
                key={item.path}
                className={`oit${state.selected.includes(item.path) ? " on" : ""}${item.locked ? " locked" : ""}${!cut.copy && cut.paths.includes(item.path) ? " cut" : ""}${drag?.over === item.path ? " drop" : ""}`}
                data-path={item.path}
                {...(item.dir ? { "data-drop": item.path, "data-closed": item.closed ? "1" : "0" } : {})}
                title={item.name}
                onPointerDown={(event) => {
                  if (event.button === 0 && !item.locked && !edited) press.current = { x: event.clientX, y: event.clientY, item, pane: index };
                }}
                onClick={(event) => click(index, item, event, shown)}
                onDoubleClick={() => !edited && open(index, item)}
                onContextMenu={(event) => !edited && openMenu(event, index, item)}
              >
                {item.dir ? (
                  <i className="fold" />
                ) : (
                  <FileIcon item={item} extension={extension} thumbs={layout === "icons"} />
                )}
                {edited ? (
                  <input
                    className="nameedit"
                    autoFocus
                    value={renaming.value}
                    onFocus={(event) => {
                      const dot = item.dir ? -1 : item.name.lastIndexOf(".");
                      event.target.setSelectionRange(0, dot > 0 ? dot : item.name.length);
                    }}
                    onChange={(event) => setRenaming({ pane: index, path: item.path, value: event.target.value })}
                    onBlur={() => void rename(item.path, renaming.value)}
                    onClick={(event) => event.stopPropagation()}
                    onPointerDown={(event) => event.stopPropagation()}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") event.currentTarget.blur();
                      if (event.key === "Escape") cancelRename();
                    }}
                  />
                ) : (
                  <span className="nm">
                    {item.name}
                    {item.locked && <em className="tag lock">{t("adviceProtected")}</em>}
                  </span>
                )}
                {layout === "list" && (
                  <>
                    <span className="num sub r">{day(item.modified)}</span>
                    <span className="num r">{item.dir ? "" : size(item.size)}</span>
                  </>
                )}
              </div>
            );
          })}
          {shown.length > drawn.length && (
            <div className="sub none">
              {t("more")} {count(shown.length - drawn.length)}
            </div>
          )}
        </div>
        <div className="ofoot num">
          <span className="sub">
            {t("items")} {count(shown.length)} · {size(total)}
          </span>
          <span className="sp" />
          {picked.length > 0 && (
            <b>
              {t("selected")} {count(picked.length)} · {size(picked.reduce((sum, item) => sum + item.size, 0))}
            </b>
          )}
        </div>
      </div>
    );
  };

  const favorites = places.filter((place) => place.key !== "drive");
  const drives = places.filter((place) => place.key === "drive");
  const nameOf = (path: string) => path.slice(path.lastIndexOf("\\") + 1) || path;

  return (
    <>
      <div className="cont org">
        <div className="orgbar">
          <button className="btn" disabled={!pane.list || pane.list.closed} onClick={() => void newFolder()}>
            <Icon name="folder" />
            {t("newFolder")}
          </button>
          <button className="btn" disabled={movable.length === 0} onClick={() => setCut(movable)}>
            {t("cut")}
          </button>
          <button className="btn" disabled={movable.length === 0} onClick={() => setCut(movable, true)}>
            {t("copy")}
          </button>
          <button className="btn" disabled={cut.paths.length === 0 || !pane.list || pane.list.closed || carrying !== null} onClick={paste}>
            {t("paste")}
            {cut.paths.length > 0 && <i className="num">{count(cut.paths.length)}</i>}
          </button>
          <button className="btn" disabled={movable.length !== 1} onClick={startRename}>
            {t("rename")}
          </button>
          <span className="sp" />
          <span className="sub small">{t("sort")}</span>
          <div className="seg">
            {SORTS.map(([key, label]) => (
              <span key={key} className={sort === key ? "on" : ""} onClick={() => setSort(key)}>
                {t(label)}
              </span>
            ))}
          </div>
          <div className="seg">
            <span className={layout === "icons" ? "on" : ""} onClick={() => setLayout("icons")}>
              {t("viewIcons")}
            </span>
            <span className={layout === "list" ? "on" : ""} onClick={() => setLayout("list")}>
              {t("viewList")}
            </span>
          </div>
          <div className="seg">
            <span
              className={two ? "" : "on"}
              onClick={() => {
                setTwo(false);
                setActive(0);
              }}
            >
              {t("onePane")}
            </span>
            <span className={two ? "on" : ""} onClick={() => setTwo(true)}>
              {t("twoPanes")}
            </span>
          </div>
        </div>
        <div className={`orgbody${two ? "" : " one"}`}>
          <div className="card otree">
            <div className="tgrp">{t("favorites")}</div>
            {favorites.map((place) => (
              <div
                key={place.path}
                className={`tnode${pane.list?.path === place.path ? " on" : ""}${drag?.over === place.path ? " drop" : ""}`}
                data-drop={place.path}
                data-closed="0"
                onClick={() => void show(active, place.path)}
              >
                <i className="fold small" />
                <span>{t(PLACE_NAMES[place.key] ?? "folders")}</span>
              </div>
            ))}
            <div className={`tgrp${drag?.over === QUICK ? " drop" : ""}`} data-drop={QUICK} data-closed="0">
              {t("quickMove")}
            </div>
            {quick.map((path, index) => (
              <div
                key={path}
                className={`tnode quick${pane.list?.path === path ? " on" : ""}${drag?.over === path ? " drop" : ""}`}
                data-drop={path}
                data-closed="0"
                title={path}
                onClick={() => void show(active, path)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setMenu({
                    x: event.clientX,
                    y: event.clientY,
                    items: [
                      { icon: "play", label: t("open"), run: () => void show(now.current.active, path) },
                      { icon: "x", label: t("removeQuick"), run: () => setQuick(now.current.quick.filter((other) => other !== path)) },
                    ],
                  });
                }}
              >
                <b className="qn num">{index + 1}</b>
                <span>{path}</span>
              </div>
            ))}
            <div className="tgrp">{t("thisPc")}</div>
            {drives.map((place) => branch(place.path, `${place.label || t("localDisk")} (${place.path.replace(/\\$/, "")})`, false, 0))}
          </div>
          {renderPane(0)}
          {two && renderPane(1)}
        </div>
        {carrying ? (
          <div className="card orgfoot carry">
            <b title={carrying.to}>{carrying.to}</b>
            <span className="sub">{t(carrying.copy ? "copying" : "moving")}</span>
            <span className="sub num">
              {count(Math.min(carrying.index + 1, carrying.count))} / {count(carrying.count)} · {size(carrying.done)} / {size(carrying.total)}
            </span>
            <div className="bar">
              <i style={{ width: `${carrying.total > 0 ? Math.min(100, (carrying.done / carrying.total) * 100) : 0}%` }} />
            </div>
            <span className="sp" />
            <button className="btn" onClick={() => void backend.then((api) => api.orgCancel())}>
              {t("cancel")}
            </button>
          </div>
        ) : (
        <div className="card orgfoot">
          <span className="sub">{t("session")}</span>
          <span className="tag p num">
            {t("moved")} {count(summary.moves)}
          </span>
          <span className="tag p num">
            {t("renamed")} {count(summary.renames)}
          </span>
          <span className="tag p num">
            {t("newFolder")} {count(summary.folders)}
          </span>
          {summary.copies > 0 && (
            <span className="tag p num">
              {t("copied")} {count(summary.copies)}
            </span>
          )}
          {notice && <span className="notice">{notice}</span>}
          <span className="sp" />
          <button className="btn" disabled={summary.steps === 0} onClick={() => void undo(false)}>
            <Icon name="back" />
            {t("undo")}
          </button>
          <button className="btn" disabled={summary.steps === 0} onClick={() => void undo(true)}>
            {t("undoAll")}
          </button>
        </div>
        )}
      </div>

      {drag && (
        <div className={`dragchip${drag.over ? " ok" : ""}`} style={{ left: drag.x + 14, top: drag.y + 12 }}>
          <b className="num">{count(drag.items.length)}</b>
          {drag.over && <span>{drag.over === QUICK ? t("addQuick") : `${nameOf(drag.over)} · ${t("moved")}`}</span>}
        </div>
      )}

      {ask && (
        <div className="veil" onClick={() => setAsk(null)}>
          <div className={`card ask${ask.type === "transfer" ? " wide" : ""}`} onClick={(event) => event.stopPropagation()}>
            {ask.type === "failed" && (
              <>
                <h2 className="num">
                  {t("notRestored")} {count(ask.items.length)}
                </h2>
                <div className="asknames long">
                  {ask.items.map((item) => (
                    <span key={item.path} title={item.path}>
                      <em>{t(REASONS[item.reason] ?? "refFailed")}</em>
                      {item.path}
                    </span>
                  ))}
                </div>
                <div className="askbtns">
                  <button className="btn pri" onClick={() => setAsk(null)}>
                    {t("close")}
                  </button>
                </div>
              </>
            )}
            {ask.type === "bulk" && (
              <>
                <h2 className="num">
                  {t("items")} {count(ask.items.length)} {t("moveItems")}
                </h2>
                <div className="askrow">
                  <span className="sub">{t("moveTo")}</span>
                  <b title={ask.to}>{ask.to}</b>
                </div>
                <div className="asknames">
                  {ask.items.slice(0, 6).map((path) => (
                    <span key={path}>{nameOf(path)}</span>
                  ))}
                  {ask.items.length > 6 && (
                    <span className="sub num">
                      {t("more")} {count(ask.items.length - 6)}
                    </span>
                  )}
                </div>
                <div className="askbtns">
                  <button className="btn" onClick={() => setAsk(null)}>
                    {t("cancel")}
                  </button>
                  <button
                    className="btn pri"
                    onClick={() => {
                      setAsk(null);
                      void move(ask.items, ask.to, true);
                    }}
                  >
                    {t("moveItems")}
                  </button>
                </div>
              </>
            )}
            {ask.type === "conflict" && (
              <>
                <h2 className="num">
                  {t("sameName")} {count(ask.items.length)}
                </h2>
                <div className="asknames">
                  {ask.items.slice(0, 6).map((path) => (
                    <span key={path}>{nameOf(path)}</span>
                  ))}
                  {ask.items.length > 6 && (
                    <span className="sub num">
                      {t("more")} {count(ask.items.length - 6)}
                    </span>
                  )}
                </div>
                <div className="askbtns">
                  <button className="btn" onClick={() => setAsk(null)}>
                    {t("skip")}
                  </button>
                  <button
                    className="btn pri"
                    onClick={() => {
                      setAsk(null);
                      void keepBoth(ask.items, ask.to, ask.step);
                    }}
                  >
                    {t("keepBoth")}
                  </button>
                </div>
              </>
            )}
            {ask.type === "extension" && (
              <>
                <h2>{t("changeExtension")}</h2>
                <div className="askrow">
                  <b>
                    .{ask.from || "—"} → .{ask.to || "—"}
                  </b>
                </div>
                <div className="askbtns">
                  <button className="btn" onClick={() => setAsk(null)}>
                    {t("cancel")}
                  </button>
                  <button
                    className="btn pri"
                    onClick={() => {
                      setAsk(null);
                      void rename(ask.path, ask.name, true);
                    }}
                  >
                    {t("change")}
                  </button>
                </div>
              </>
            )}
            {ask.type === "transfer" && (
              <>
                <h2>{t("transferTitle")}</h2>
                <div className="askrow path num">
                  <i className="fold small" />
                  <span title={parentOf(ask.items[0].path)}>{parentOf(ask.items[0].path)}</span>
                  <span className="sub">→</span>
                  <i className="fold small" />
                  <b title={ask.to}>{ask.to}</b>
                </div>
                <div className="figures">
                  <div>
                    <b className="num">{count(ask.items.length)}</b>
                    <span className="sub">{t("items")}</span>
                  </div>
                  <div>
                    <b className="num">{size(ask.items.reduce((sum, item) => sum + item.bytes, 0))}</b>
                    <span className="sub">{t("size")}</span>
                  </div>
                  {ask.free !== null && (
                    <div className={ask.free < ask.items.reduce((sum, item) => sum + item.bytes, 0) ? "short" : ""}>
                      <b className="num">{size(ask.free)}</b>
                      <span className="sub">
                        {ask.to.slice(0, 2).toUpperCase()} {t("free")}
                      </span>
                    </div>
                  )}
                </div>
                <div className="planhead">
                  <span>{t("items")}</span>
                  <span>{t("original")}</span>
                  <span className="r">{t("size")}</span>
                </div>
                <div className="planrows">
                  {ask.items.map((item) => (
                    <div key={item.path} className="planrow">
                      <div className="who">
                        <b title={item.path}>{nameOf(item.path)}</b>
                        {item.dir && (
                          <span className="sub num">
                            {t("folders")} · {t("files")} {count(item.files)}
                          </span>
                        )}
                      </div>
                      <span className="tag safe">{t("methodRecycle")}</span>
                      <b className="num r">{size(item.bytes)}</b>
                    </div>
                  ))}
                </div>
                <div className="askbtns">
                  <button className="btn" autoFocus onClick={() => setAsk(null)}>
                    {t("cancel")}
                  </button>
                  <button
                    className="btn pri"
                    disabled={ask.free !== null && ask.free < ask.items.reduce((sum, item) => sum + item.bytes, 0)}
                    onClick={() => {
                      setAsk(null);
                      void carry(
                        ask.items.map((item) => item.path),
                        ask.to,
                        false,
                      );
                    }}
                  >
                    {t("moveCount").replace("{n}", count(ask.items.length))}
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}
