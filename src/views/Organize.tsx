import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { backend, protectFolder } from "../api";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import type { OrgItem, OrgList, OrgLook, OrgPlace, OrgProgress, OrgRefused, OrgStep, OrgSummary } from "../api";
import { Check } from "../Check";
import { count, day, parentOf, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { FAVORITE_KEYS, FAVORITE_LIMIT, PREFS_CHANGED, TAB_LIMIT, favoriteFolders, oldQuickFolders, pref, savedTabs, setFavoriteFolders, setSavedTabs } from "../settings";
import { thumbnail } from "../thumbs";
import { Marks, Method } from "./RemoveDialog";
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
  unconfirmed: "refUnconfirmed",
  tooMany: "refTooMany",
  failed: "refFailed",
};

/** What each kind of step is called. */
const ACTIONS: Record<OrgStep["action"], TextKey> = {
  move: "moved",
  transfer: "moved",
  rename: "renamed",
  folder: "newFolder",
  copy: "copied",
  recycle: "remove",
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

/** Where folders are dropped to add them to the favorites. */
const FAVORITES = "::favorites";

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

/** A tab of a pane. The tab in use lives in the pane itself; the others keep where they were. */
interface Tab {
  path: string;
  history: string[];
}
interface Tabs {
  list: Tab[];
  /** The tab in use. */
  at: number;
}

type Ask =
  | { type: "failed"; items: OrgRefused[] }
  | { type: "bulk"; items: string[]; to: string }
  | { type: "conflict"; items: string[]; to: string; step: number }
  | { type: "extension"; path: string; name: string; from: string; to: string }
  | { type: "transfer"; items: { path: string; bytes: number; files: number; dir: boolean }[]; to: string; free: number | null }
  | { type: "remove"; rows: OrgLook[] | null; confirmed: string[]; running?: boolean; measuring?: number }
  | { type: "undoAll"; steps: OrgStep[] };

interface Drag {
  items: string[];
  x: number;
  y: number;
  /** The folder under the pointer, if entries may be dropped there. */
  over: string | null;
  /** Dragged in from another program. */
  outside?: boolean;
}

interface Props {
  visible: boolean;
  /** Receives a function that steps back to the folder shown before and tells whether there was one. */
  backRef: { current: (() => boolean) | null };
  /** Receives a function that shows a folder in the pane in use, with `pick` selected if given. */
  openRef?: { current: ((folder: string, pick: string | null) => void) | null };
  /** Shows short notices in the status bar. */
  onStatus?: (parts: string[]) => void;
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

type RemoveAskState = Extract<Ask, { type: "remove" }>;

/** The confirmation before entries go to the Recycle Bin: what goes, what stays and why, and what has to be confirmed on its own. */
function RemoveAsk({ ask, onChange, onRemove }: { ask: RemoveAskState; onChange: (ask: Ask | null) => void; onRemove: (rows: OrgLook[], confirmed: string[]) => void }) {
  if (!ask.rows) {
    return (
      <>
        <h2>{t("reviewRemoval")}</h2>
        <div className="sub runline">{t("measuring")}</div>
        <div className="askbtns">
          <button className="btn" autoFocus onClick={() => onChange(null)}>
            {t("cancel")}
          </button>
        </div>
      </>
    );
  }
  const all = ask.rows;
  const rows = all.filter((row) => !row.refused);
  const excluded = all.filter((row) => row.refused);
  const bytes = rows.reduce((sum, row) => sum + row.bytes, 0);
  const names = (list: OrgLook[]) => list.slice(0, 2).map((row) => row.name).join(" · ") + (list.length > 2 ? ` ${t("more")} ${count(list.length - 2)}` : "");
  const synced = rows.filter((row) => row.synced);
  const documents = rows.filter((row) => row.document);
  const cautions: { key: string; tag: string; label: TextKey; amount: number; note: string }[] = [];
  if (synced.length > 0) cautions.push({ key: "synced", tag: "p", label: "synced", amount: synced.length, note: t("syncedNote") });
  if (documents.length > 0) cautions.push({ key: "documents", tag: "warn", label: "kindDocument", amount: documents.length, note: names(documents) });
  const cleared = rows.length > 0 && cautions.every((caution) => ask.confirmed.includes(caution.key));
  return (
    <>
      <h2>{t("reviewRemoval")}</h2>
      <div className="figures">
        <div>
          <b className="num">{size(bytes)}</b>
          <span className="sub">{t("methodRecycle")}</span>
        </div>
        <div>
          <b className="num">{count(rows.length)}</b>
          <span className="sub">{t("items")}</span>
        </div>
      </div>
      <div className="planhead">
        <span>{t("items")}</span>
        <span>{t("method")}</span>
        <span className="r">{t("size")}</span>
      </div>
      <div className="planrows">
        {rows.map((row) => (
          <div key={row.path} className="planrow">
            <div className="who">
              <b title={row.path}>{row.name}</b>
              {row.dir && (
                <span className="sub num">
                  {t("folders")} · {t("files")} {count(row.files)}
                </span>
              )}
              <Marks synced={row.synced} document={row.document} />
            </div>
            <Method method="recycle" />
            <b className="num r">{size(row.bytes)}</b>
          </div>
        ))}
      </div>
      {excluded.length > 0 && (
        <div className="exclude num">
          <Icon name="lock" />
          <span>
            {t("excluded")} · {reasons(excluded.map((row) => ({ path: row.path, reason: row.refused! })))}
          </span>
          <span className="sub fit" title={excluded.map((row) => row.path).join("\n")}>
            {names(excluded)}
          </span>
        </div>
      )}
      {cautions.map((caution) => {
        const on = ask.confirmed.includes(caution.key);
        const flip = () => !ask.running && onChange({ ...ask, confirmed: on ? ask.confirmed.filter((key) => key !== caution.key) : [...ask.confirmed, caution.key] });
        return (
          <div key={caution.key} className="caution" onClick={flip}>
            <Check state={on} onChange={flip} />
            <span className={`tag ${caution.tag} num`}>
              {t(caution.label)} {count(caution.amount)}
            </span>
            <span className="fit" title={caution.note}>
              {caution.note}
            </span>
          </div>
        );
      })}
      <div className="askbtns">
        {cautions.length > 0 && (
          <span className="sub num pending">
            {t("adviceReview")} {count(cautions.filter((caution) => ask.confirmed.includes(caution.key)).length)} / {count(cautions.length)}
          </span>
        )}
        <button className="btn" autoFocus disabled={ask.running} onClick={() => onChange(null)}>
          {t("cancel")}
        </button>
        <button className="btn pri" disabled={!cleared || ask.running} onClick={() => onRemove(all, ask.confirmed)}>
          {size(bytes)} {t("remove")}
        </button>
      </div>
    </>
  );
}

/** Lists a folder with hidden entries as the settings say. */
const listOf = (api: { orgList(path: string, hidden?: boolean): Promise<OrgList> }, path: string) => api.orgList(path, pref("orgHidden") === "show");

/** A file name as the settings show it: without its extension when they hide extensions. */
function shownName(item: OrgItem): string {
  if (item.dir || pref("orgExtensions") === "show") return item.name;
  const dot = item.name.lastIndexOf(".");
  return dot > 0 ? item.name.slice(0, dot) : item.name;
}

export function Organize({ visible, backRef, openRef, onStatus }: Props) {
  const [places, setPlaces] = useState<OrgPlace[]>([]);
  const [panes, setPanes] = useState<[PaneState, PaneState]>([EMPTY, EMPTY]);
  const [active, setActive] = useState<0 | 1>(0);
  const [two, setTwo] = useState(() => pref("orgPanes") === "two");
  const [sort, setSort] = useState<Sort>("kind");
  const [layout, setLayout] = useState<Layout>(() => pref("orgLayout"));
  // Drawn again when a setting changes, such as hidden files or extensions.
  const [, setPrefsSeen] = useState(0);
  // What was cut or copied, and whether a folder is among it.
  const [cut, setCutState] = useState<{ paths: string[]; folders: boolean; copy: boolean }>({ paths: [], folders: false, copy: false });
  const setCut = (items: OrgItem[], copy = false) => setCutState({ paths: items.map((item) => item.path), folders: items.some((item) => item.dir), copy });
  // The copy or move to another drive under way.
  const [carrying, setCarrying] = useState<(OrgProgress & { copy: boolean; to: string }) | null>(null);
  const [renaming, setRenaming] = useState<{ pane: 0 | 1; path: string; value: string } | null>(null);
  const [addressing, setAddressing] = useState<{ pane: 0 | 1; value: string } | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [summary, setSummary] = useState<OrgSummary>({ moves: 0, renames: 0, folders: 0, copies: 0, deleted: 0, steps: 0 });
  const [tree, setTree] = useState<Record<string, OrgItem[]>>({});
  const [drag, setDrag] = useState<Drag | null>(null);
  // Favorite folders; the first nine are reached with the keys 1 to 9.
  const [favorites, setFavoritesState] = useState<string[]>(() => favoriteFolders() ?? []);
  const setFavorites = (paths: string[]) => {
    const next = [...new Set(paths)].slice(0, FAVORITE_LIMIT);
    setFavoritesState(next);
    setFavoriteFolders(next);
  };
  const addFavorites = (paths: string[]) => setFavorites([...now.current.favorites, ...paths.filter((path) => !now.current.favorites.includes(path))]);
  /** Moves a favorite one place up or down. */
  const shiftFavorite = (path: string, by: -1 | 1) => {
    const list = [...now.current.favorites];
    const at = list.indexOf(path);
    if (at < 0 || at + by < 0 || at + by >= list.length) return;
    [list[at], list[at + by]] = [list[at + by], list[at]];
    setFavorites(list);
  };
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [tabs, setTabs] = useState<[Tabs, Tabs]>([
    { list: [], at: 0 },
    { list: [], at: 0 },
  ]);

  // The latest state, for handlers that are registered once.
  const now = useRef({ panes, active, renaming, ask, drag, addressing, cut, sort, two, carrying, favorites, tabs, menu });
  now.current = { panes, active, renaming, ask, drag, addressing, cut, sort, two, carrying, favorites, tabs, menu };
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
  // A rectangle drawn from the empty part of a pane to select what it touches; in the pane's own coordinates, scrolling included.
  const banding = useRef<{ pane: 0 | 1; box: HTMLElement; x: number; y: number; px: number; py: number; base: string[]; moved: boolean; timer: number } | null>(null);
  const [band, setBand] = useState<{ pane: 0 | 1; left: number; top: number; width: number; height: number } | null>(null);
  // While entries are dragged out of the window; what comes back meanwhile is not taken in.
  const leaving = useRef(false);
  const shownNow = useRef(visible);
  shownNow.current = visible;
  // The tab under what is being dragged, which is brought up after a moment.
  const hovering = useRef<{ tab: string; timer: number } | null>(null);

  const say = useCallback((text: string) => {
    if (text) setNotice(text);
  }, []);
  useEffect(() => {
    onStatus?.(notice ? [notice] : []);
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 4000);
    return () => clearTimeout(timer);
  }, [notice, onStatus]);

  const patch = (index: 0 | 1, change: (pane: PaneState) => PaneState) =>
    setPanes((current) => (index === 0 ? [change(current[0]), current[1]] : [current[0], change(current[1])]));

  // The latest request of each pane; an answer to an older one is dropped.
  const asked = useRef([0, 0]);
  // The latest measuring for a removal: an answer to an earlier one is dropped.
  const measured = useRef(0);
  /** Shows a folder in a pane. `remember` puts the folder shown so far on its trail. */
  const show = useCallback(
    async (index: 0 | 1, path: string, remember = true) => {
      const ticket = ++asked.current[index];
      const api = await backend;
      try {
        const list = await listOf(api, path);
        if (ticket !== asked.current[index]) return false;
        patch(index, (pane) => ({
          list,
          history: remember && pane.list && pane.list.path !== list.path ? [...pane.history, pane.list.path].slice(-50) : pane.history,
          selected: [],
          anchor: null,
        }));
        return true;
      } catch (reason) {
        if (ticket === asked.current[index]) say(t(REASONS[String(reason)] ?? "refFailed"));
        return false;
      }
    },
    [say],
  );

  // The tabs as they are now, ahead of the next drawing; tab changes run one after another.
  const tabsNow = useRef(tabs);
  const tabQueue = useRef<Promise<unknown>>(Promise.resolve());
  const patchTabs = (index: 0 | 1, change: (set: Tabs) => Tabs) => {
    const next: [Tabs, Tabs] = index === 0 ? [change(tabsNow.current[0]), tabsNow.current[1]] : [tabsNow.current[0], change(tabsNow.current[1])];
    tabsNow.current = next;
    setTabs(next);
  };
  const queueTab = (step: () => Promise<unknown> | void) => {
    tabQueue.current = tabQueue.current.then(step).catch(() => {});
  };
  /** The tabs of a pane, with the one in use brought up to date. */
  const currentTabs = (index: 0 | 1): Tabs => {
    const set = tabsNow.current[index];
    const pane = now.current.panes[index];
    if (!pane.list) return set;
    const path = pane.list.path;
    return { ...set, list: set.list.map((tab, at) => (at === set.at ? { path, history: pane.history } : tab)) };
  };
  /** Shows the tab `to` of `set`; the tabs change only once its folder is shown. */
  const goTab = async (index: 0 | 1, set: Tabs, to: number) => {
    const tab = set.list[to];
    setActive(index);
    if (!(await show(index, tab.path, false))) return;
    patchTabs(index, () => ({ ...set, at: to }));
    patch(index, (pane) => ({ ...pane, history: tab.history }));
  };
  const switchTab = (index: 0 | 1, to: number) =>
    queueTab(() => {
      const set = currentTabs(index);
      if (to !== set.at && set.list[to]) return goTab(index, set, to);
    });
  /** Opens a tab after the others, with `path` or the folder shown. */
  const newTab = (index: 0 | 1, path?: string) =>
    queueTab(() => {
      const set = currentTabs(index);
      const where = path ?? now.current.panes[index].list?.path;
      if (!where || set.list.length >= TAB_LIMIT) return;
      const list = [...set.list, { path: where, history: [] }];
      return goTab(index, { ...set, list }, list.length - 1);
    });
  /** Closes a tab; -1 is the one in use when it is closed. */
  const closeTab = (index: 0 | 1, chosen: number) =>
    queueTab(() => {
      const set = currentTabs(index);
      const which = chosen < 0 ? set.at : chosen;
      if (set.list.length <= 1 || !set.list[which]) return;
      const list = set.list.filter((_, at) => at !== which);
      if (which !== set.at) patchTabs(index, () => ({ list, at: set.at - (which < set.at ? 1 : 0) }));
      else return goTab(index, { list, at: -1 }, Math.min(which, list.length - 1));
    });
  const cycleTab = (index: 0 | 1, by: 1 | -1) =>
    queueTab(() => {
      const set = currentTabs(index);
      if (set.list.length > 1) {
        const to = (set.at + by + set.list.length) % set.list.length;
        return goTab(index, set, to);
      }
    });

  /** Reads both panes again, keeping what is still there selected. */
  const refresh = useCallback(async (select?: { pane: 0 | 1; paths: string[] }) => {
    // A pane that has been asked for another folder meanwhile keeps that one.
    const tickets = [...asked.current];
    const api = await backend;
    const lists = await Promise.all(
      now.current.panes.map(async (pane) => {
        for (let path: string | null = pane.list?.path ?? null; path; path = path.length > 3 ? parentOf(path) : null) {
          const list = await listOf(api, path).catch(() => null);
          if (list) return list;
        }
        return null;
      }),
    );
    setPanes((current) => {
      const next = current.map((pane, index) => {
        if (asked.current[index] !== tickets[index]) return pane;
        const list = lists[index];
        const names = new Set(list?.items.map((item) => item.path));
        const wanted = select && select.pane === index ? select.paths : pane.selected;
        return { ...pane, list, selected: wanted.filter((path) => names.has(path)), anchor: null };
      });
      return [next[0], next[1]];
    });
    setTree((current) => {
      // Folder lists of the tree are read again when they are opened next.
      void Promise.all(Object.keys(current).map(async (path) => [path, await listOf(api, path).then((list) => list.items.filter((item) => item.dir)).catch(() => null)] as const)).then((entries) =>
        setTree(Object.fromEntries(entries.filter((entry): entry is readonly [string, OrgItem[]] => entry[1] !== null))),
      );
      return current;
    });
  }, []);

  // A setting changed: drawn again (extensions, previews), and read again when hidden files are to be shown or not.
  useEffect(() => {
    let hidden = pref("orgHidden");
    const changed = () => {
      setPrefsSeen((seen) => seen + 1);
      if (pref("orgHidden") === hidden) return;
      hidden = pref("orgHidden");
      if (now.current.panes[0].list) void refresh();
    };
    window.addEventListener(PREFS_CHANGED, changed);
    return () => window.removeEventListener(PREFS_CHANGED, changed);
  }, [refresh]);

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
      // The first time: the quick move folders of version 0.3 keep their keys, the personal folders follow.
      if (favoriteFolders() === null) setFavorites([...oldQuickFolders(), ...found.filter((place) => place.key !== "drive").map((place) => place.path)]);
      setSummary(await api.orgSummary());
      const at = (key: string) => found.find((place) => place.key === key)?.path;
      const first = at("downloads") ?? at("desktop") ?? found[0]?.path;
      const second = at("documents") ?? found.find((place) => place.path !== first)?.path ?? first;
      // The tabs left last time, or one tab each; or the first favorite, as the settings say.
      const fromTabs = pref("orgStart") === "tabs";
      const saved = fromTabs ? savedTabs() : null;
      const favorite = fromTabs ? undefined : favoriteFolders()?.[0];
      for (const [index, fallback] of [[0, favorite ?? first], [1, second]] as const) {
        const kept = saved?.[index];
        const start = kept ? kept.paths[kept.at] : fallback;
        if (!start) continue;
        if (!(await show(index, start, false)) && kept && fallback) await show(index, fallback, false);
        patchTabs(index, () => (kept ? { list: kept.paths.map((path) => ({ path, history: [] })), at: kept.at } : { list: [{ path: start, history: [] }], at: 0 }));
      }
      const asked = wanted.current;
      wanted.current = null;
      if (asked) await reveal(asked.folder, asked.pick);
    });
  }, [visible, show]);
  // The tabs are kept for the next start.
  const [shown0, shown1] = [panes[0].list?.path, panes[1].list?.path];
  useEffect(() => {
    const sets = tabs.map((set, index) => ({ paths: set.list.map((tab, at) => (at === set.at && [shown0, shown1][index]) || tab.path), at: set.at }));
    if (sets.every((set) => set.paths.length > 0)) setSavedTabs([sets[0], sets[1]]);
  }, [tabs, shown0, shown1]);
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
      const rule = pref("orgConflict");
      if (result.conflicts.length > 0 && rule === "keepBoth") await keepBoth(result.conflicts, to, result.step);
      else if (result.conflicts.length > 0 && rule === "skip") say(`${t("sameName")} ${count(result.conflicts.length)} · ${t("skip")}`);
      else if (result.conflicts.length > 0) setAsk({ type: "conflict", items: result.conflicts, to, step: result.step });
      if (other.length > 0 && (result.conflicts.length === 0 || rule !== "ask")) void askTransfer(other, to);
      report(result.refused.filter((item) => item.reason !== "otherVolume"));
    },
    // `report` only reads stable setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [refresh],
  );

  /** Takes in what was dragged from another program: moved within a drive, copied from another. */
  const bringIn = async (items: string[], to: string) => {
    const sources = items.filter((path) => parentOf(path) !== to && path !== to);
    if (sources.length === 0) return;
    if (now.current.carrying) return say(t("refBusy"));
    const near = sources.filter((path) => driveOf(path) === driveOf(to));
    const far = sources.filter((path) => driveOf(path) !== driveOf(to));
    if (near.length > 0) {
      // Whether folders are among them decides whether to ask first; unless each is known to be a file, it asks.
      const api = await backend;
      const parents = [...new Map(near.map((path) => [parentOf(path).toLowerCase(), parentOf(path)])).values()];
      // System entries are never listed; with hidden ones left out too, a hidden file counts as unknown and is asked about.
      const lists = parents.length > 20 ? [] : await Promise.all(parents.map((parent) => api.orgList(parent, true).catch(() => null)));
      const files = new Set(lists.flatMap((list) => list?.items.filter((item) => !item.dir).map((item) => item.path.toLowerCase()) ?? []));
      await move(near, to, false, !near.every((path) => files.has(path.toLowerCase())));
    }
    if (far.length > 0) void carry(far, to, true);
  };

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

  /** Asks before every step is undone, with what the steps did. */
  const askUndoAll = async () => {
    const api = await backend;
    const steps = await api.orgSteps().catch(() => null);
    if (steps && steps.length > 0) setAsk({ type: "undoAll", steps });
  };

  /** Asks before entries go to the Recycle Bin, with what each holds; by default the selection of the pane in use. */
  const askRemove = async (paths?: string[]) => {
    const state = now.current;
    const chosen = paths ?? state.panes[state.active].selected;
    if (chosen.length === 0 || state.carrying || state.ask) return;
    const measuring = ++measured.current;
    setAsk({ type: "remove", rows: null, confirmed: [], measuring });
    const api = await backend;
    const rows = await api.orgRecyclePlan(chosen).catch((reason) => {
      if (measuring === measured.current) say(t(REASONS[String(reason)] ?? "refFailed"));
      return null;
    });
    // Closed while measuring, or opened again for other entries: left as it is.
    setAsk((open) => (open?.type === "remove" && open.rows === null && open.measuring === measuring ? (rows ? { ...open, rows } : null) : open));
  };

  const remove = async (rows: OrgLook[], confirmed: string[]) => {
    setAsk({ type: "remove", rows, confirmed, running: true });
    const api = await backend;
    let result: Awaited<ReturnType<typeof api.orgRecycle>>;
    try {
      result = await api.orgRecycle(
        rows.filter((row) => !row.refused).map((row) => row.path),
        confirmed,
      );
    } catch (reason) {
      setAsk(null);
      say(t(REASONS[String(reason)] ?? "refFailed"));
      return;
    }
    setSummary(result.summary);
    setCut([]);
    setAsk(null);
    say([`${t("remove")} ${count(result.removed.length)}`, reasons(result.refused)].filter(Boolean).join(" · "));
    // What went is gone whether or not the folders can be read again.
    await refresh().catch(() => {});
  };

  const pane = panes[active];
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

  /** Shows a folder in the file manager of Windows. */
  const openFolder = (path: string) => void backend.then((api) => api.orgOpenFolder(path)).catch((reason) => say(t(REASONS[String(reason)] ?? "refFailed")));
  const copyText = (text: string) => void navigator.clipboard?.writeText(text).catch(() => {});

  const open = (index: 0 | 1, item: OrgItem) => {
    if (item.dir) void show(index, item.path);
    else void backend.then((api) => api.orgOpen(item.path)).catch(() => {});
  };

  /** The menu of an item, or of the empty part of a pane when `item` is null. Removing asks first. */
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
          { icon: "folder", label: t("newFolder"), keys: "Ctrl+Shift+N", disabled: here.closed, run: () => void newFolder() },
          { icon: "paste", label: t("paste"), keys: "Ctrl+V", disabled: !canPaste, run: () => pasteInto(here.path) },
          "line",
          { icon: "sort", label: t("sort"), sub: SORTS.map(([key, label]) => ({ icon: now.current.sort === key ? ("check" as const) : undefined, label: t(label), run: () => setSort(key) })) },
          "line",
          { icon: "ext", label: t("openInExplorer"), run: () => openFolder(here.path) },
          { icon: "tab", label: t("openInNewTab"), keys: "Ctrl+T", disabled: now.current.tabs[index].list.length >= TAB_LIMIT, run: () => newTab(index, here.path) },
          { icon: "star", label: t("addFavorite"), disabled: now.current.favorites.includes(here.path) || now.current.favorites.length >= FAVORITE_LIMIT, run: () => addFavorites([here.path]) },
          { icon: "dup", label: t("copyPath"), run: () => copyText(here.path) },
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
        { icon: "play", label: t("open"), keys: chosen.length === 1 ? "Enter" : undefined, run: () => open(index, item) },
        ...(item.dir ? [{ icon: "tab" as const, label: t("openInNewTab"), disabled: now.current.tabs[index].list.length >= TAB_LIMIT, run: () => newTab(index, item.path) }] : []),
        { icon: "open", label: t("reveal"), run: () => void backend.then((api) => api.reveal(item.path)) },
        { icon: "dup", label: t("copyPath"), run: () => copyText(item.path) },
        "line",
        { icon: "x", label: t("cut"), keys: "Ctrl+X", disabled: movable.length === 0, run: () => setCut(movable) },
        { icon: "dup", label: t("copy"), keys: "Ctrl+C", disabled: movable.length === 0, run: () => setCut(movable, true) },
        { icon: "check", label: t("paste"), keys: "Ctrl+V", disabled: !canPaste || (item.dir ? item.closed && chosen.length === 1 : false), run: () => pasteInto(into ? item.path : here.path) },
        { icon: "set", label: t("rename"), keys: "F2", disabled: item.locked || chosen.length !== 1, run: () => beginRename(index, item.path, item.name) },
        "line",
        { icon: "trash", label: t("remove"), keys: "Del", danger: true, disabled: movable.length === 0 || now.current.carrying !== null, run: () => void askRemove(chosen) },
        "line",
        ...(item.dir ? [{ icon: "star" as const, label: t("addFavorite"), disabled: now.current.favorites.includes(item.path) || now.current.favorites.length >= FAVORITE_LIMIT, run: () => addFavorites([item.path]) }] : []),
        { icon: "open", label: t("protectFolder"), disabled: item.locked || (!item.dir && here.closed), run: () => void protectFolder(item.dir ? item.path : here.path).catch(() => {}) },
      ],
    });
  };

  /** The folders shown in either pane. */
  const folderPaths = () => new Set(now.current.panes.flatMap((pane) => pane.list?.items.filter((item) => item.dir).map((item) => item.path) ?? []));

  /** Draws the rectangle where the pointer is now and selects what it touches. */
  const drawBand = () => {
    const current = banding.current;
    if (!current) return;
    const { box } = current;
    const frame = box.getBoundingClientRect();
    const x = Math.min(Math.max(current.px - frame.left + box.scrollLeft, 0), box.scrollWidth);
    const y = Math.min(Math.max(current.py - frame.top + box.scrollTop, 0), box.scrollHeight);
    if (!current.moved && Math.hypot(x - current.x, y - current.y) < 5) return;
    current.moved = true;
    dragged.current = true;
    const [left, top, right, bottom] = [Math.min(x, current.x), Math.min(y, current.y), Math.max(x, current.x), Math.max(y, current.y)];
    setBand({ pane: current.pane, left, top, width: right - left, height: bottom - top });
    const hits = [...box.querySelectorAll<HTMLElement>(".oit")]
      .filter((element) => {
        const rect = element.getBoundingClientRect();
        const [l, t] = [rect.left - frame.left + box.scrollLeft, rect.top - frame.top + box.scrollTop];
        return l < right && l + rect.width > left && t < bottom && t + rect.height > top;
      })
      .map((element) => element.dataset.path!);
    patch(current.pane, (pane) => ({ ...pane, selected: [...new Set([...current.base, ...hits])], anchor: hits[0] ?? pane.anchor }));
  };
  const endBand = (cancel = false) => {
    const current = banding.current;
    if (!current) return;
    banding.current = null;
    clearInterval(current.timer);
    setBand(null);
    if (cancel && current.moved) patch(current.pane, (pane) => ({ ...pane, selected: current.base }));
    // The click that follows the release must not clear the selection.
    if (current.moved) setTimeout(() => (dragged.current = false), 0);
  };
  const startBand = (event: React.PointerEvent<HTMLElement>, index: 0 | 1) => {
    if (event.button !== 0 || event.target !== event.currentTarget) return;
    const box = event.currentTarget;
    const frame = box.getBoundingClientRect();
    // Not on the scroll bar.
    if (event.clientX - frame.left >= box.clientWidth || event.clientY - frame.top >= box.clientHeight) return;
    endBand();
    banding.current = {
      pane: index,
      box,
      x: event.clientX - frame.left + box.scrollLeft,
      y: event.clientY - frame.top + box.scrollTop,
      px: event.clientX,
      py: event.clientY,
      base: event.ctrlKey || event.shiftKey ? now.current.panes[index].selected : [],
      moved: false,
      // Held near the top or bottom edge, the pane scrolls on.
      timer: window.setInterval(() => {
        const current = banding.current;
        if (!current?.moved) return;
        const edge = current.box.getBoundingClientRect();
        const by = current.py < edge.top + 24 ? -16 : current.py > edge.bottom - 24 ? 16 : 0;
        if (by === 0) return;
        current.box.scrollTop += by;
        drawBand();
      }, 30),
    };
  };

  // Dragging inside the window, with pointer events.
  useEffect(() => {
    /** The folder under a point that takes what is being dragged. */
    const target = (x: number, y: number, items: string[]): string | null => {
      const element = (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>("[data-drop]");
      const path = element?.dataset.drop;
      if (!element || !path || element.dataset.closed === "1") return null;
      if (path === FAVORITES) return items.some((item) => folderPaths().has(item) && !now.current.favorites.includes(item)) ? FAVORITES : null;
      if (items.some((item) => item === path || path.startsWith(`${item}\\`))) return null;
      if (items.every((item) => parentOf(item) === path)) return null;
      return path;
    };
    /** Brings up a tab of a pane after the pointer has rested on it for a moment. */
    const restOn = (x: number, y: number) => {
      const tab = (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>(".otab:not(.on)")?.dataset.tab ?? null;
      if (tab === (hovering.current?.tab ?? null)) return;
      if (hovering.current) clearTimeout(hovering.current.timer);
      hovering.current = tab
        ? {
            tab,
            timer: window.setTimeout(() => {
              hovering.current = null;
              const [pane, at] = tab.split(":").map(Number);
              switchTab(pane as 0 | 1, at);
            }, 600),
          }
        : null;
    };
    const stop = () => {
      press.current = null;
      if (hovering.current) clearTimeout(hovering.current.timer);
      hovering.current = null;
      if (!now.current.drag) return;
      setDrag(null);
      // The click that follows the release must not change the selection.
      setTimeout(() => (dragged.current = false), 0);
    };
    const onMove = (event: PointerEvent) => {
      if (banding.current) {
        if (event.buttons === 0) endBand();
        else {
          banding.current.px = event.clientX;
          banding.current.py = event.clientY;
          drawBand();
        }
        return;
      }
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
        // At the edge of the window the entries leave it, as copies, for File Explorer or another program.
        if (event.clientX <= 2 || event.clientY <= 2 || event.clientX >= window.innerWidth - 3 || event.clientY >= window.innerHeight - 3) {
          stop();
          leaving.current = true;
          void backend
            .then((api) => api.orgDragOut(current.items))
            .catch(() => {})
            .finally(() => setTimeout(() => (leaving.current = false), 400));
          return;
        }
        setDrag({ ...current, x: event.clientX, y: event.clientY, over: target(event.clientX, event.clientY, current.items) });
        restOn(event.clientX, event.clientY);
      }
    };
    // Files dragged in from File Explorer or another program.
    const offDrop = backend.then((api) =>
      api.onFileDrop((event) => {
        if (!shownNow.current || leaving.current) return;
        if (event.type === "leave") {
          if (now.current.drag?.outside) stop();
          return;
        }
        const over = target(event.x, event.y, event.paths);
        const into = over === FAVORITES ? null : over;
        if (event.type === "over") {
          setDrag({ items: event.paths, x: event.x, y: event.y, over: into, outside: true });
          restOn(event.x, event.y);
          return;
        }
        stop();
        if (into) void bringIn(event.paths, into);
      }),
    );
    const onUp = (event: PointerEvent) => {
      if (banding.current) {
        endBand();
        return;
      }
      const current = now.current.drag;
      stop();
      // Judged again where the button is released: the view may have
      // scrolled under the pointer since it last moved.
      // What comes from another program is taken in with its own drop event.
      if (current?.outside) return;
      const over = current && target(event.clientX, event.clientY, current.items);
      if (current && over === FAVORITES) addFavorites(current.items.filter((item) => folderPaths().has(item)));
      else if (current && over) void move(current.items, over);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && banding.current) {
        endBand(true);
        event.stopPropagation();
      }
      if (event.key === "Escape" && (now.current.drag || press.current)) {
        // Only the drag ends; the selection and what was cut stay.
        if (now.current.drag) event.stopPropagation();
        stop();
      }
    };
    const onScroll = () => {
      if (banding.current) drawBand();
      const current = now.current.drag;
      if (current) setDrag({ ...current, over: target(current.x, current.y, current.items) });
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    const cancel = () => {
      endBand(true);
      stop();
    };
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", cancel);
      endBand();
      void offDrop.then((off) => off());
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [move]);

  // Keyboard, as in the file manager of Windows.
  useEffect(() => {
    if (!visible) return;
    const onKey = (event: KeyboardEvent) => {
      const state = now.current;
      if (state.renaming || state.addressing || state.menu || (event.target as HTMLElement | null)?.tagName === "INPUT") return;
      if (state.ask) {
        if (event.key === "Escape" && !(state.ask.type === "remove" && state.ask.running)) setAsk(null);
        return;
      }
      const current = state.panes[state.active];
      const key = event.key.toLowerCase();
      const digit = !event.ctrlKey && !event.altKey && !event.metaKey && /^[1-9]$/.test(event.key) ? Number(event.key) : 0;
      if (digit > 0) {
        // The selection goes to the folder of that key; to another drive after a confirmation.
        const to = digit <= FAVORITE_KEYS ? state.favorites[digit - 1] : undefined;
        const chosen = current.list?.items.filter((item) => current.selected.includes(item.path) && !item.locked).map((item) => item.path) ?? [];
        if (!to || chosen.length === 0 || state.carrying) return;
        void move(chosen, to);
      } else if (event.key === "F2") startRename();
      else if (event.ctrlKey && event.key === "Tab") cycleTab(state.active, event.shiftKey ? -1 : 1);
      else if (event.ctrlKey && !event.shiftKey && key === "t") newTab(state.active);
      else if (event.ctrlKey && !event.shiftKey && key === "w") closeTab(state.active, -1);
      else if (event.ctrlKey && event.shiftKey && key === "n") void newFolder();
      else if (event.ctrlKey && key === "a") patch(state.active, (pane) => ({ ...pane, selected: pane.list?.items.map((item) => item.path) ?? [] }));
      else if (event.ctrlKey && key === "x") setCut(current.list?.items.filter((item) => current.selected.includes(item.path) && !item.locked) ?? []);
      else if (event.ctrlKey && key === "c") setCut(current.list?.items.filter((item) => current.selected.includes(item.path) && !item.locked) ?? [], true);
      else if (event.ctrlKey && key === "v") paste();
      else if (event.ctrlKey && key === "z") void undo(false);
      else if (event.key === "Delete" && !event.ctrlKey && !event.altKey) void askRemove();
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
    const list = await listOf(api, path).catch(() => null);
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
    const set = tabs[index];
    return (
      <div key={index} className={`card opane${index === active ? " on" : ""}`} onPointerDown={() => setActive(index)}>
        <div className="otabs">
          {set.list.map((tab, at) => {
            const path = (at === set.at && list?.path) || tab.path;
            return (
              <div
                key={at}
                className={`otab${at === set.at ? " on" : ""}${drag?.over === path && at !== set.at ? " drop" : ""}`}
                title={path}
                data-tab={`${index}:${at}`}
                {...(at !== set.at ? { "data-drop": path, "data-closed": "0" } : {})}
                onClick={() => switchTab(index, at)}
                onMouseDown={(event) => event.button === 1 && event.preventDefault()}
                onAuxClick={(event) => event.button === 1 && closeTab(index, at)}
              >
                <i className="fold small" />
                <span>{placeName(path)}</span>
                {set.list.length > 1 && (
                  <i
                    className="tx"
                    title={t("closeTab")}
                    onClick={(event) => {
                      event.stopPropagation();
                      closeTab(index, at);
                    }}
                  >
                    <Icon name="x" />
                  </i>
                )}
              </div>
            );
          })}
          <button className="tadd" title={t("newTab")} disabled={!list || set.list.length >= TAB_LIMIT} onClick={() => newTab(index)}>
            <Icon name="plus" />
          </button>
        </div>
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
          <button className="btn icon ext" disabled={!list} title={t("openInExplorer")} onClick={() => list && openFolder(list.path)}>
            <Icon name="ext" />
          </button>
        </div>
        <div
          className={`oitems ${layout}${drag?.over === list?.path ? " drop" : ""}`}
          data-drop={list?.path}
          data-closed={list?.closed ? "1" : "0"}
          onClick={(event) => {
            if (event.target === event.currentTarget && !dragged.current) patch(index, (current) => ({ ...current, selected: [], anchor: null }));
          }}
          onContextMenu={(event) => event.target === event.currentTarget && openMenu(event, index, null)}
          onPointerDown={(event) => startBand(event, index)}
        >
          {band?.pane === index && <div className="band" style={{ left: band.left, top: band.top, width: band.width, height: band.height }} />}
          {list && shown.length === 0 && <div className="sub none">{t("emptyFolder")}</div>}
          {drawn.map((item) => {
            const edited = renaming?.path === item.path && renaming.pane === index;
            const extension = extensionOf(item.name).slice(0, 4).toUpperCase();
            return (
              <div
                key={item.path}
                className={`oit${state.selected.includes(item.path) ? " on" : ""}${item.locked ? " locked" : ""}${item.hidden ? " hid" : ""}${!cut.copy && cut.paths.includes(item.path) ? " cut" : ""}${drag?.over === item.path ? " drop" : ""}`}
                data-path={item.path}
                {...(item.dir ? { "data-drop": item.path, "data-closed": item.closed ? "1" : "0" } : {})}
                title={item.name}
                onPointerDown={(event) => {
                  if (event.button === 0 && !item.locked && !edited) press.current = { x: event.clientX, y: event.clientY, item, pane: index };
                }}
                onClick={(event) => click(index, item, event, shown)}
                onDoubleClick={() => !edited && open(index, item)}
                onMouseDown={(event) => event.button === 1 && event.preventDefault()}
                onAuxClick={(event) => event.button === 1 && item.dir && newTab(index, item.path)}
                onContextMenu={(event) => !edited && openMenu(event, index, item)}
              >
                {item.dir ? (
                  <i className="fold" />
                ) : (
                  <FileIcon item={item} extension={extension} thumbs={layout === "icons" && pref("orgThumbs") === "on"} />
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
                    {shownName(item)}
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

  const drives = places.filter((place) => place.key === "drive");
  const nameOf = (path: string) => path.slice(path.lastIndexOf("\\") + 1) || path;
  /** A personal folder by its name in this language, any other folder by its own. */
  function placeName(path: string) {
    const place = places.find((one) => one.path === path && one.key !== "drive");
    return place ? t(PLACE_NAMES[place.key] ?? "folders") : nameOf(path);
  }

  return (
    <>
      <div className="cont org">
        <div className="orgbar">
          <button className="btn tool" disabled={summary.steps === 0 || carrying !== null} onClick={() => void undo(false)}>
            <Icon name="undo" />
            {t("undo")}
          </button>
          <button className="btn tool" disabled={summary.steps === 0 || carrying !== null} onClick={() => void askUndoAll()}>
            <Icon name="undoAll" />
            {t("undoAll")}
            {summary.steps > 0 && <i className="num">{count(summary.steps)}</i>}
          </button>
          {carrying && (
            <span className="carry num">
              <span className="vsep" />
              <b title={carrying.to}>{carrying.to}</b>
              <span>{t(carrying.copy ? "copying" : "moving")}</span>
              <span>
                {count(Math.min(carrying.index + 1, carrying.count))} / {count(carrying.count)} · {size(carrying.done)} / {size(carrying.total)}
              </span>
              <div className="bar">
                <i style={{ width: `${carrying.total > 0 ? Math.min(100, (carrying.done / carrying.total) * 100) : 0}%` }} />
              </div>
              <button className="btn" onClick={() => void backend.then((api) => api.orgCancel())}>
                {t("cancel")}
              </button>
            </span>
          )}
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
            <div className={`tgrp${drag?.over === FAVORITES ? " drop" : ""}`} data-drop={FAVORITES} data-closed="0">
              {t("favorites")}
            </div>
            {favorites.map((path, index) => {
              return (
                <div
                  key={path}
                  className={`tnode fav${pane.list?.path === path ? " on" : ""}${drag?.over === path ? " drop" : ""}`}
                  data-drop={path}
                  data-closed="0"
                  title={path}
                  onClick={() => void show(active, path)}
                  onContextMenu={(event) => {
                    event.preventDefault();
                    const at = now.current.favorites.indexOf(path);
                    setMenu({
                      x: event.clientX,
                      y: event.clientY,
                      items: [
                        { icon: "play", label: t("open"), run: () => void show(now.current.active, path) },
                        { icon: "tab", label: t("openInNewTab"), disabled: now.current.tabs[now.current.active].list.length >= TAB_LIMIT, run: () => newTab(now.current.active, path) },
                        { icon: "ext", label: t("openInExplorer"), run: () => openFolder(path) },
                        { icon: "dup", label: t("copyPath"), run: () => copyText(path) },
                        "line",
                        { icon: "up", label: t("moveUp"), disabled: at <= 0, run: () => shiftFavorite(path, -1) },
                        { icon: "down", label: t("moveDown"), disabled: at >= now.current.favorites.length - 1, run: () => shiftFavorite(path, 1) },
                        { icon: "x", label: t("removeFavorite"), run: () => setFavorites(now.current.favorites.filter((other) => other !== path)) },
                      ],
                    });
                  }}
                >
                  <i className="fold small" />
                  <span>{placeName(path)}</span>
                  {index < FAVORITE_KEYS && <kbd className="num">{index + 1}</kbd>}
                </div>
              );
            })}
            <div className="tgrp">{t("thisPc")}</div>
            {drives.map((place) => branch(place.path, `${place.label || t("localDisk")} (${place.path.replace(/\\$/, "")})`, false, 0))}
          </div>
          {renderPane(0)}
          {two && renderPane(1)}
        </div>
      </div>

      {drag && (
        <div className={`dragchip${drag.over ? " ok" : ""}`} style={{ left: drag.x + 14, top: drag.y + 12 }}>
          <b className="num">{count(drag.items.length)}</b>
          {drag.over && <span>{drag.over === FAVORITES ? t("addFavorite") : `${placeName(drag.over)} · ${t(drag.outside && drag.items.some((path) => driveOf(path) !== driveOf(drag.over!)) ? "copy" : "moved")}`}</span>}
        </div>
      )}

      {ask && (
        <div className="veil" onClick={() => !(ask.type === "remove" && ask.running) && setAsk(null)}>
          <div className={`card ask${ask.type === "transfer" || ask.type === "undoAll" ? " wide" : ""}${ask.type === "remove" ? " removal" : ""}`} onClick={(event) => event.stopPropagation()}>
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
            {ask.type === "remove" && <RemoveAsk ask={ask} onChange={setAsk} onRemove={(rows, confirmed) => void remove(rows, confirmed)} />}
            {ask.type === "undoAll" && (
              <>
                <h2>{t("undoAll")}</h2>
                <div className="figures five">
                  {(
                    [
                      [summary.moves, "moved"],
                      [summary.renames, "renamed"],
                      [summary.folders, "newFolder"],
                      [summary.copies, "copied"],
                      [summary.deleted, "remove"],
                    ] as [number, TextKey][]
                  )
                    .filter(([amount]) => amount > 0)
                    .map(([amount, label]) => (
                      <div key={label}>
                        <b className="num">{count(amount)}</b>
                        <span className="sub">{t(label)}</span>
                      </div>
                    ))}
                </div>
                <div className="undohead">
                  <span>{t("colAction")}</span>
                  <span>{t("items")}</span>
                  <span>{t("colPlace")}</span>
                  <span className="r">{t("colCount")}</span>
                </div>
                <div className="planrows">
                  {ask.steps.map((step, index) => {
                    const where =
                      step.action === "rename"
                        ? [nameOf(step.to)]
                        : step.action === "folder"
                          ? [placeName(parentOf(step.to))]
                          : step.action === "recycle"
                            ? [placeName(parentOf(step.from)), t("methodRecycle")]
                            : [placeName(parentOf(step.from)), placeName(parentOf(step.to))];
                    const name = step.action === "folder" ? nameOf(step.to) : nameOf(step.from);
                    return (
                      <div key={index} className="undorow">
                        <span className={`tag ${step.action === "recycle" ? "warn" : "p"}`}>{t(ACTIONS[step.action])}</span>
                        <b title={step.from}>
                          {name}
                          {step.count > 1 && ` ${t("more")} ${count(step.count - 1)}`}
                        </b>
                        <span className="sub" title={where.join(" → ")}>
                          {where[0]}
                          {where[1] && (
                            <>
                              <i>→</i>
                              {where[1]}
                            </>
                          )}
                        </span>
                        <span className="r num">{count(step.count)}</span>
                      </div>
                    );
                  })}
                </div>
                <div className="askbtns">
                  <button className="btn" autoFocus onClick={() => setAsk(null)}>
                    {t("cancel")}
                  </button>
                  <button
                    className="btn pri"
                    onClick={() => {
                      setAsk(null);
                      void undo(true);
                    }}
                  >
                    {t("undoAll")}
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
