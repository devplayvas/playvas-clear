import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { PROTECTED_CHANGED, backend, protectFolder } from "../api";
import type { Drive, Dupes as Result, DupesProgress } from "../api";
import { report } from "../Boundary";
import { Check } from "../Check";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { fileHeader, fileRow } from "../csv";
import type { Sheet } from "../csv";
import { count, day, percent, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { removable } from "./Large";
import { PickBar } from "./PickBar";
import { Marks, RemoveDialog, cautionsOf } from "./RemoveDialog";
import type { RemovePlan } from "./RemoveDialog";
import { KIND_COLORS, KIND_LETTERS } from "./Treemap";

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];
const MIB = 1024 * 1024;
const MIN_SIZES = [1, 10, 100];
const STEPS: TextKey[] = ["stepCollect", "stepHead", "stepFull"];
type KeepMode = "manual" | "oldest" | "newest" | "folder";
const KEEP: [KeepMode, TextKey][] = [
  ["manual", "keepManual"],
  ["oldest", "keepOldest"],
  ["newest", "keepNewest"],
  ["folder", "keepFolder"],
];
/** Folders offered to keep copies in, those holding a copy of most groups first. */
const FOLDERS_SHOWN = 12;

/** The folder a file lies in, with a drive written as `C:\`. */
function folderOf(path: string): string {
  const at = path.lastIndexOf("\\");
  const folder = at < 0 ? path : path.slice(0, at);
  return /^[A-Za-z]:$/.test(folder) ? `${folder}\\` : folder;
}

/** Whether a file lies in a folder or below it. */
function within(path: string, folder: string): boolean {
  return path.toLowerCase().startsWith(`${folder.replace(/\\$/, "").toLowerCase()}\\`);
}

interface Props {
  visible: boolean;
  /** Starts a scan of a drive on the disk usage screen. */
  onScan: (drive: string) => void;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
  /** Reports what removing the duplicates found would free; null without a result. */
  onReclaimable: (bytes: number | null) => void;
  /** Shows a file of a scanned drive on the map, in the folder it lies in. */
  onShowInMap: (drive: string, id: number, path: string) => void;
  /** Receives a function that gives the groups as shown, to be saved. */
  exportRef?: { current: (() => Sheet | null) | null };
}

/** Duplicate files of the scanned drives, with selection and removal. */
export function Dupes({ visible, onScan, onStatus, onReclaimable, onShowInMap, exportRef }: Props) {
  const [drives, setDrives] = useState<Drive[]>([]);
  const [scannedDrives, setScannedDrives] = useState<string[]>([]);
  // Drives the user took out of the scope.
  const [left, setLeft] = useState<string[]>([]);
  const [minSize, setMinSize] = useState(MIN_SIZES[0]);
  const [running, setRunning] = useState<DupesProgress | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [failed, setFailed] = useState(false);
  const [kind, setKind] = useState<number | null>(null);
  /** Copies selected for removal: indices of files by index of their group in the result. */
  const [picked, setPicked] = useState<Record<number, number[]>>({});
  const [keep, setKeep] = useState<KeepMode>("manual");
  /** The folder whose copies are kept, in that way of keeping. */
  const [keepFolder, setKeepFolder] = useState<string | null>(null);
  const [plan, setPlan] = useState<RemovePlan | null>(null);
  // The comparison whose progress is shown; events of others are ignored.
  const current = useRef(0);

  // Refreshed every time the screen is shown: scans happen elsewhere.
  useEffect(() => {
    if (!visible) return;
    let active = true;
    void backend.then(async (api) => {
      const [found, stored, last] = await Promise.all([api.drives(), api.results(), api.dupesResult()]);
      if (!active) return;
      setDrives(found);
      setScannedDrives(stored.map((done) => done.drive));
      // The same comparison keeps its selection.
      setResult((shown) => (shown && last && shown.generation === last.generation && shown.revision === last.revision ? shown : last));
    });
    return () => {
      active = false;
    };
  }, [visible]);

  useEffect(() => {
    const stops: (() => void)[] = [];
    let active = true;
    void backend.then(async (api) => {
      const offProgress = await api.onDupesProgress((event) => {
        if (event.generation === current.current) setRunning(event);
      });
      const offDone = await api.onDupesDone((generation) => {
        if (generation !== current.current) return;
        current.current = 0;
        setRunning(null);
        void api.dupesResult().then(
          (last) => active && setResult(last),
          () => active && setFailed(true),
        );
      });
      if (active) stops.push(offProgress, offDone);
      else {
        offProgress();
        offDone();
      }
    });
    return () => {
      active = false;
      stops.forEach((stop) => stop());
    };
  }, []);

  const scope = scannedDrives.filter((drive) => !left.includes(drive));
  const start = useCallback(async () => {
    if (scope.length === 0) return;
    const api = await backend;
    setRunning({ generation: 0, step: 0, read_bytes: 0, total_bytes: 0, seconds: 0 });
    setFailed(false);
    try {
      current.current = await api.dupesStart(scope, minSize * MIB);
    } catch (error) {
      setRunning(null);
      setFailed(true);
      report(error, "comparison");
    }
  }, [scope, minSize]);

  // A selection refers to places in one result. A result whose protection
  // marks were brought up to date is the same result.
  useEffect(() => {
    setPicked({});
    setKeep("manual");
  }, [result?.generation, result?.revision]);

  // When the folders the user protects change, the marks of the result are
  // judged anew and copies that became protected are no longer selected.
  const shown = useRef(result);
  shown.current = result;
  useEffect(() => {
    const update = () => {
      const now = shown.current;
      if (!now) return;
      const paths = now.groups.flatMap((group) => group.files.map((file) => file.path));
      void backend
        .then((api) => api.filesProtected(paths))
        .then((verdicts) => {
          const latest = shown.current;
          if (latest !== now) return;
          let at = 0;
          const groups = now.groups.map((group) => ({
            ...group,
            files: group.files.map((file) => {
              const [locked, mine] = verdicts[at++];
              return { ...file, protected: locked, user_protected: mine };
            }),
          }));
          const next = { ...now, groups };
          setResult(next);
          setPicked((current) => {
            const kept: Record<number, number[]> = {};
            for (const [group, files] of Object.entries(current)) {
              const rest = files.filter((file) => removable(groups[Number(group)].files[file]));
              if (rest.length > 0) kept[Number(group)] = rest;
            }
            return kept;
          });
        })
        .catch(() => {});
    };
    window.addEventListener(PROTECTED_CHANGED, update);
    return () => window.removeEventListener(PROTECTED_CHANGED, update);
  }, []);

  // Each group with its index in the result, which is how the core knows it.
  const groups = useMemo(
    () => (result ? result.groups.map((group, index) => ({ group, index })).filter(({ group }) => kind === null || group.kind === kind) : []),
    [result, kind],
  );
  if (exportRef)
    exportRef.current = () =>
      result
        ? {
            title: "duplicates",
            drive: result.drives.join(""),
            header: [t("groups"), t("pickColumn"), ...fileHeader()],
            rows: groups.flatMap(({ group, index }) =>
              group.files.map((file, at) => [index + 1, t((picked[index] ?? []).includes(at) ? "check" : "kept"), ...fileRow(file.path, file.name, file.size, file.modified, file.kind)]),
            ),
          }
        : null;

  const toggle = (group: number, file: number) => {
    if (!result) return;
    const files = result.groups[group].files;
    setPicked((current) => {
      const chosen = current[group] ?? [];
      const next = { ...current };
      if (chosen.includes(file)) {
        const rest = chosen.filter((other) => other !== file);
        if (rest.length > 0) next[group] = rest;
        else delete next[group];
        return next;
      }
      // One copy of every group always stays.
      if (!removable(files[file]) || chosen.length + 1 >= files.length) return current;
      next[group] = [...chosen, file];
      return next;
    });
  };

  /** Selects every copy of the groups shown except the ones to keep. */
  const keepBy = (mode: KeepMode, folder = keepFolder) => {
    setKeep(mode);
    if (mode === "manual") {
      setPicked({});
      return;
    }
    setPicked((current) => {
      const next = { ...current };
      for (const { group, index } of groups) {
        let kept: number[];
        if (mode === "folder") {
          // A group without a copy in the folder is left unchecked.
          kept = group.files.map((_, at) => at).filter((at) => folder !== null && within(group.files[at].path, folder));
          if (kept.length === 0) {
            delete next[index];
            continue;
          }
        } else {
          const dated = group.files.map((file, at) => ({ file, at })).filter(({ file }) => file.modified > 0);
          dated.sort((a, b) => (mode === "oldest" ? a.file.modified - b.file.modified : b.file.modified - a.file.modified) || a.at - b.at);
          if (dated.length === 0) continue;
          kept = [dated[0].at];
        }
        // Files that need a separate confirmation are only ever selected by hand.
        const careful = (at: number) => group.files[at].synced || group.files[at].document;
        const chosen = group.files.map((_, at) => at).filter((at) => !kept.includes(at) && removable(group.files[at]) && !careful(at));
        // What was selected by hand among them stays selected.
        chosen.push(...(current[index] ?? []).filter((at) => !kept.includes(at) && careful(at)));
        if (chosen.length > 0) next[index] = chosen;
        else delete next[index];
      }
      return next;
    });
  };

  /** Folders that hold a copy of some group, with how many groups have a copy in them or below. */
  const folders = useMemo(() => {
    const all = result?.groups ?? [];
    const found = new Map<string, string>();
    for (const group of all) for (const file of group.files) found.set(folderOf(file.path).toLowerCase(), folderOf(file.path));
    // A whole drive is too wide a place to prefer.
    for (const [key, path] of found) if (/^[A-Za-z]:\\$/.test(path)) found.delete(key);
    return [...found.values()]
      .map((path) => ({ path, groups: all.filter((group) => group.files.some((file) => within(file.path, path))).length }))
      .sort((a, b) => b.groups - a.groups || a.path.localeCompare(b.path))
      .slice(0, FOLDERS_SHOWN);
  }, [result]);

  /** Asks which folder to keep copies in, below the element pressed. */
  const askFolder = (element: Element) => {
    const box = element.getBoundingClientRect();
    setMenu({
      x: box.left,
      y: box.bottom + 2,
      items: folders.map((folder) => ({
        icon: "folder" as const,
        label: `${folder.path} · ${count(folder.groups)}`,
        run: () => {
          setKeepFolder(folder.path);
          keepBy("folder", folder.path);
        },
      })),
    });
  };

  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const openMenu = (event: React.MouseEvent, group: number, at: number) => {
    event.preventDefault();
    if (!result) return;
    const files = result.groups[group].files;
    const file = files[at];
    const selected = picked[group] ?? [];
    const on = selected.includes(at);
    setMenu({
      x: event.clientX,
      y: event.clientY,
      items: [
        { icon: "open", label: t("reveal"), run: () => void backend.then((api) => api.reveal(file.path)) },
        { icon: "play", label: t("open"), run: () => void backend.then((api) => api.orgOpen(file.path)).catch(() => {}) },
        { icon: "dup", label: t("copyPath"), run: () => void navigator.clipboard?.writeText(file.path).catch(() => {}) },
        "line",
        // The last copy of a group cannot be checked, here as in the list.
        { icon: "check", label: t(on ? "uncheck" : "check"), disabled: !on && (!removable(file) || selected.length + 1 >= files.length), run: () => toggle(group, at) },
        "line",
        { icon: "map", label: t("showInMap"), run: () => onShowInMap(file.drive, file.id, file.path) },
        "line",
        { icon: "open", label: t("protectFolder"), disabled: file.user_protected, run: () => void protectFolder(file.folder).catch(() => {}) },
      ],
    });
  };

  const chosen = useMemo(() => {
    let bytes = 0;
    let files = 0;
    for (const [group, indices] of Object.entries(picked)) {
      bytes += (result?.groups[Number(group)]?.size ?? 0) * indices.length;
      files += indices.length;
    }
    return { bytes, files, groups: Object.keys(picked).length };
  }, [picked, result]);

  const review = () => {
    if (!result || chosen.files === 0) return;
    const picks = Object.entries(picked).map(([group, files]) => ({ group: Number(group), files }));
    const selected = picks.flatMap(({ group, files }) => files.map((at) => result.groups[group].files[at]));
    setPlan({
      source: "dupes",
      bytes: chosen.bytes,
      figures: [
        { value: count(chosen.files), label: t("files") },
        { value: count(chosen.groups), label: t("groups") },
      ],
      rows: picks.flatMap(({ group, files }) =>
        files.map((at) => {
          const file = result.groups[group].files[at];
          return { key: `${group}:${at}`, name: file.name, note: file.folder, method: "recycle" as const, size: file.size, synced: file.synced, document: file.document };
        }),
      ),
      cautions: cautionsOf(selected),
      start: (api, confirmed) => api.dupesRemove(result.generation, result.revision, picks, confirmed),
    });
  };
  const kindsFound = useMemo(() => new Set(result?.groups.map((group) => group.kind)), [result]);

  useEffect(() => {
    if (!visible) return;
    onStatus(
      result
        ? [
            `${t("scanned")} ${new Date(result.finished_at).toLocaleString(undefined, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false })}`,
            `${result.seconds.toFixed(1)} ${t("seconds")}`,
            `${t("groups")} ${count(result.total_groups)}`,
            ...(result.skipped > 0 ? [`${t("unread")} ${count(result.skipped)}`] : []),
          ]
        : [],
    );
  }, [visible, result, onStatus]);

  const reclaimable = result ? result.reclaimable : null;
  useEffect(() => {
    onReclaimable(reclaimable);
  }, [reclaimable, onReclaimable]);

  return (
    <>
      <div className="card found">
        <div className="foundbar">
          <span className="sub small">{t("scope")}</span>
          <div className="seg">
            {drives.map((item) => {
              const scanned = scannedDrives.includes(item.root);
              const inScope = scanned && !left.includes(item.root);
              return (
                <span
                  key={item.root}
                  className={inScope ? "on" : scanned ? "" : "none"}
                  onClick={() => {
                    if (!scanned) onScan(item.root);
                    else setLeft((now) => (now.includes(item.root) ? now.filter((drive) => drive !== item.root) : [...now, item.root]));
                  }}
                >
                  {item.root.replace(/\\$/, "")}
                  <i className={`state${scanned ? " done" : ""}`} />
                </span>
              );
            })}
          </div>
              <span className="sub small">{t("minSize")}</span>
              <div className="seg">
                {MIN_SIZES.map((megabytes) => (
                  <span key={megabytes} className={minSize === megabytes ? "on" : ""} onClick={() => setMinSize(megabytes)}>
                    {megabytes} MB {t("orMore")}
                  </span>
                ))}
              </div>
              <span className="sp" />
              {running ? (
                <button className="btn compare" onClick={() => void backend.then((api) => api.dupesCancel())}>
                  {t("cancel")}
                </button>
              ) : (
                <button className="btn pri compare" disabled={scope.length === 0} onClick={() => void start()}>
                  <Icon name="scan" />
                  {result ? t("rescan") : t("scan")}
                </button>
              )}
            </div>
            {result && !running && result.groups.length > 0 && (
              <div className="foundbar">
                <span className="sub small">{t("keepWhich")}</span>
                <div className="seg">
                  {KEEP.map(([mode, label]) => (
                    <span
                      key={mode}
                      className={keep === mode ? "on" : ""}
                      onClick={(event) => (mode === "folder" && keepFolder === null ? askFolder(event.currentTarget) : keepBy(mode))}
                    >
                      {t(label)}
                    </span>
                  ))}
                </div>
                {keep === "folder" && keepFolder && (
                  <button className="btn keepdir" title={keepFolder} onClick={(event) => askFolder(event.currentTarget)}>
                    <Icon name="open" />
                    <span className="fit">{keepFolder}</span>
                  </button>
                )}
                <span className="sp" />
                <div className="seg">
                  <span className={kind === null ? "on" : ""} onClick={() => setKind(null)}>
                    {t("all")}
                  </span>
                  {KIND_NAMES.map(
                    (name, index) =>
                      kindsFound.has(index) && (
                        <span key={name} className={kind === index ? "on" : ""} onClick={() => setKind(index)}>
                          <i className="dot" style={{ background: KIND_COLORS[index] }} />
                          {t(name)}
                        </span>
                      ),
                  )}
                </div>
              </div>
            )}
            {failed && !running && (
              <div className="box">
                <div className="sub none">{t("failed")}</div>
              </div>
            )}
            {running && (
              <div className="comparing">
                <b>{t(STEPS[Math.min(running.step, 2)])}</b>
                <div className="bar big">
                  <i style={{ width: `${percent(running.read_bytes, running.total_bytes)}%` }} />
                </div>
                <span className="sub num">
                  {size(running.read_bytes)} / {size(running.total_bytes)} · {running.seconds.toFixed(0)} {t("seconds")}
                </span>
              </div>
            )}
            {!running && result && (
              <div className="lbody">
                {groups.length === 0 && <div className="sub none">{t("noDuplicates")}</div>}
                {groups.map(({ group, index }) => (
                  <div key={group.files[0].path} className="group">
                    <div className="ghead">
                      <i className="fi" style={{ background: KIND_COLORS[group.kind] }}>
                        {KIND_LETTERS[group.kind]}
                      </i>
                      <b title={group.files[0].name}>{group.files[0].name}</b>
                      <span className="tag p num">
                        {count(group.files.length)}
                        {t("copies")} · {size(group.size)}
                        {t("each")}
                      </span>
                      <span className="sp" />
                      <span className="sub">{t("reclaimable")}</span>
                      <b className="num">{size(group.reclaimable)}</b>
                    </div>
                    {group.files.map((file, at) => {
                      const selected = picked[index] ?? [];
                      const on = selected.includes(at);
                      const last = !on && selected.length + 1 >= group.files.length;
                      return (
                      <div key={file.path} className={`lrow dupe pick${on ? " on" : ""}`} onClick={() => toggle(index, at)} onContextMenu={(event) => openMenu(event, index, at)}>
                        <Check state={on} disabled={!on && (!removable(file) || last)} onChange={() => toggle(index, at)} />
                        <span className="nm">
                          <span title={file.name}>{file.name}</span>
                          {file.protected ? <span className="tag lock">{t(file.user_protected ? "lockProtected" : "adviceProtected")}</span> : <Marks synced={file.synced} document={file.document} />}
                          {!on && selected.length > 0 && <span className="tag safe">{t("keeps")}</span>}
                        </span>
                        <span className="pt" title={file.folder}>
                          {file.folder}
                        </span>
                        <span className="num r dt">{day(file.modified)}</span>
                        <b className="num r sz">{size(file.size)}</b>
                        <button
                          className="btn icon ghost"
                          title={t("reveal")}
                          onClick={(event) => {
                            event.stopPropagation();
                            void backend.then((api) => api.reveal(file.path));
                          }}
                        >
                          <Icon name="open" />
                        </button>
                      </div>
                      );
                    })}
                  </div>
                ))}
              </div>
            )}
      </div>
        {result && !running && result.groups.length > 0 && (
          <PickBar
            bytes={chosen.bytes}
            note={`${t("files")} ${count(chosen.files)}${chosen.files > 0 ? ` · ${t("groups")} ${count(Object.values(picked).filter((files) => files.length > 0).length)}` : ""}`}
            empty={chosen.files === 0}
            onClear={() => keepBy("manual")}
            onReview={review}
          />
        )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
      {plan && (
        <RemoveDialog
          plan={plan}
          onClose={(_result, stale) => {
            setPlan(null);
            if (!stale) return;
            // The core no longer lists what was removed; places in the old
            // result are void, so the selection goes at once and the list
            // is shown again only as the core has it now.
            setPicked({});
            setKeep("manual");
            setResult(null);
            void backend
              .then((api) => api.dupesResult())
              .then(setResult, () => setResult(null));
          }}
        />
      )}
    </>
  );
}
