import { useEffect, useMemo, useRef, useState } from "react";
import { pref } from "../settings";
import { PROTECTED_CHANGED, backend, protectFolder } from "../api";
import type { FoundFile } from "../api";
import { Check } from "../Check";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { fileHeader, fileRow } from "../csv";
import type { Sheet } from "../csv";
import { count, day, percent, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { PickBar } from "./PickBar";
import { Marks, RemoveDialog, cautionsOf } from "./RemoveDialog";
import type { RemovePlan } from "./RemoveDialog";
import { KIND_COLORS, KIND_LETTERS } from "./Treemap";

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

interface Props {
  /** The scanned drive, the generation of its scan, and the folder whose files are listed. */
  drive: string;
  scanId: number;
  within: number;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
  /** Shows a file on the map, in the folder it lies in. */
  onShowInMap: (id: number) => void;
  /** Receives a function that gives the list as shown, to be saved. */
  exportRef?: { current: (() => Sheet | null) | null };
}

type SortKey = "name" | "folder" | "modified" | "size";

/** Protected files stay; a file without a known date cannot be confirmed unchanged. */
export const removable = (file: FoundFile) => !file.protected && file.modified > 0;

/** The largest files at or below a folder of a scanned drive, with selection and removal. */
export function Large({ drive, scanId, within, onStatus, onShowInMap, exportRef }: Props) {
  const [kind, setKind] = useState<number | null>(null);
  /** Protected files cannot be removed; they are left out unless asked for. */
  const [hide, setHide] = useState(() => pref("largeFilter") === "unprotected");
  const [sort, setSort] = useState<{ key: SortKey; down: boolean }>({ key: "size", down: true });
  const [files, setFiles] = useState<FoundFile[] | null>(null);
  const [failed, setFailed] = useState(false);
  /** Selected files by their id in the scan; kept while the kind filter changes. */
  const [picked, setPicked] = useState<Map<number, FoundFile>>(new Map());
  const [plan, setPlan] = useState<RemovePlan | null>(null);
  /** Counts removals, so that the list is read again after each. */
  const [removals, setRemovals] = useState(0);
  /** Counts changes of the protected folders; the list is read again, the selection kept. */
  const [guarded, setGuarded] = useState(0);
  const pickedNow = useRef(picked);
  pickedNow.current = picked;
  useEffect(() => {
    const update = () => {
      setGuarded((current) => current + 1);
      const chosen = [...pickedNow.current.values()];
      if (chosen.length === 0) return;
      // Files that became protected are no longer selected.
      void backend
        .then((api) => api.filesProtected(chosen.map((file) => file.path)))
        .then((verdicts) =>
          setPicked((current) => {
            const next = new Map(current);
            chosen.forEach((file, at) => verdicts[at][0] && next.delete(file.id));
            return next;
          }),
        )
        .catch(() => {});
    };
    window.addEventListener(PROTECTED_CHANGED, update);
    return () => window.removeEventListener(PROTECTED_CHANGED, update);
  }, []);

  useEffect(() => {
    setFiles(null);
    setFailed(false);
    let active = true;
    void backend.then(async (api) => {
      const found = await api.largeFiles(drive, within, kind, hide).catch(() => null);
      if (!active) return;
      setFiles(found);
      setFailed(found === null);
    });
    return () => {
      active = false;
    };
  }, [drive, scanId, within, kind, hide, removals, guarded]);

  // A selection belongs to one scan of one drive and to the folder it was made in.
  useEffect(() => {
    setPicked(new Map());
  }, [drive, scanId, within, removals]);

  const shown = useMemo(() => {
    if (!files) return [];
    const turn = sort.down ? -1 : 1;
    const by: Record<SortKey, (a: FoundFile, b: FoundFile) => number> = {
      name: (a, b) => a.name.localeCompare(b.name) * turn,
      folder: (a, b) => a.folder.localeCompare(b.folder) * turn,
      size: (a, b) => (a.size - b.size) * turn,
      // Files without a known date go last either way.
      modified: (a, b) => (a.modified && b.modified ? (a.modified - b.modified) * turn : (b.modified ? 1 : 0) - (a.modified ? 1 : 0)),
    };
    return [...files].sort((a, b) => by[sort.key](a, b) || b.size - a.size);
  }, [files, sort]);
  if (exportRef)
    exportRef.current = () => (files ? { title: "bigFiles", drive, header: fileHeader(), rows: shown.map((file) => fileRow(file.path, file.name, file.size, file.modified, file.kind)) } : null);
  /** A column sorts on its first press and turns round on the next. */
  const sortBy = (key: SortKey) => setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: key !== "name" && key !== "folder" }));
  const heading = (key: SortKey) => `sort${sort.key === key ? (sort.down ? " on" : " on up") : ""}`;

  useEffect(() => {
    onStatus(files ? [`${t("files")} ${count(files.length)}`, size(files.reduce((sum, file) => sum + file.size, 0))] : []);
  }, [files, onStatus]);

  const toggle = (file: FoundFile) => {
    if (!removable(file)) return;
    setPicked((current) => {
      const next = new Map(current);
      if (!next.delete(file.id)) next.set(file.id, file);
      return next;
    });
  };
  const largest = useMemo(() => (files ?? []).reduce((most, file) => Math.max(most, file.size), 0), [files]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const openMenu = (event: React.MouseEvent, file: FoundFile) => {
    event.preventDefault();
    const neighbours = shown.filter((other) => other.folder === file.folder && removable(other));
    setMenu({
      x: event.clientX,
      y: event.clientY,
      items: [
        { icon: "open", label: t("reveal"), run: () => void backend.then((api) => api.reveal(file.path)) },
        { icon: "play", label: t("open"), run: () => void backend.then((api) => api.orgOpen(file.path)).catch(() => {}) },
        { icon: "dup", label: t("copyPath"), run: () => void navigator.clipboard?.writeText(file.path).catch(() => {}) },
        "line",
        { icon: "check", label: t(picked.has(file.id) ? "uncheck" : "check"), disabled: !removable(file), run: () => toggle(file) },
        {
          icon: "checks",
          label: t("checkFolder"),
          disabled: neighbours.length === 0,
          run: () =>
            setPicked((current) => {
              const next = new Map(current);
              for (const other of neighbours) next.set(other.id, other);
              return next;
            }),
        },
        "line",
        { icon: "map", label: t("showInMap"), run: () => onShowInMap(file.id) },
        "line",
        { icon: "open", label: t("protectFolder"), disabled: file.user_protected, run: () => void protectFolder(file.folder).catch(() => {}) },
      ],
    });
  };
  const chosen = useMemo(() => [...picked.values()].sort((a, b) => b.size - a.size), [picked]);
  const pickedBytes = chosen.reduce((sum, file) => sum + file.size, 0);
  const cautions = cautionsOf(chosen);
  const review = () => {
    if (chosen.length === 0) return;
    setPlan({
      source: "large",
      bytes: pickedBytes,
      figures: [{ value: count(chosen.length), label: t("files") }],
      rows: chosen.map((file) => ({ key: String(file.id), name: file.name, note: file.folder, method: "recycle", size: file.size, synced: file.synced, document: file.document })),
      cautions,
      start: (api, confirmed) =>
        api.filesRemove(
          drive,
          scanId,
          chosen.map((file) => file.id),
          confirmed,
        ),
    });
  };

  return (
    <>
      <div className="card found">
        <div className="foundbar">
          <div className="seg">
            <span className={kind === null ? "on" : ""} onClick={() => setKind(null)}>
              {t("all")}
            </span>
            {KIND_NAMES.map((name, index) => (
              <span key={name} className={kind === index ? "on" : ""} onClick={() => setKind(index)}>
                <i className="dot" style={{ background: KIND_COLORS[index] }} />
                {t(name)}
              </span>
            ))}
          </div>
          <span className="sp" />
          <div className="seg">
            <span className={hide ? "" : "on"} onClick={() => setHide(false)}>
              {t("all")}
            </span>
            <span className={hide ? "on" : ""} onClick={() => setHide(true)}>
              {t("hideProtected")}
            </span>
          </div>
        </div>
        <div className="lhead pick">
          <span />
          <span />
          <span className={heading("name")} onClick={() => sortBy("name")}>
            {t("name")}
          </span>
          <span className={heading("folder")} onClick={() => sortBy("folder")}>
            {t("location")}
          </span>
          <span className={`r ${heading("modified")}`} onClick={() => sortBy("modified")}>
            {t("modified")}
          </span>
          <span className="pbh">{t("share")}</span>
          <span className={`r ${heading("size")}`} onClick={() => sortBy("size")}>
            {t("size")}
          </span>
          <span />
        </div>
        <div className="lbody">
          {failed && <div className="sub none">{t("cannotRead")}</div>}
          {files && shown.length === 0 && <div className="sub none">{t("noFiles")}</div>}
          {shown.map((file) => (
            <div key={file.path} className={`lrow pick${picked.has(file.id) ? " on" : ""}`} onClick={() => toggle(file)} onContextMenu={(event) => openMenu(event, file)}>
              <Check state={picked.has(file.id)} disabled={!removable(file)} onChange={() => toggle(file)} />
              <i className="fi" style={{ background: KIND_COLORS[file.kind] }}>
                {KIND_LETTERS[file.kind]}
              </i>
              <span className="nm">
                <span title={file.name}>{file.name}</span>
                {file.protected ? <span className="tag lock">{t(file.user_protected ? "lockProtected" : "adviceProtected")}</span> : <Marks synced={file.synced} document={file.document} />}
              </span>
              <span className="pt" title={file.folder}>
                {file.folder}
              </span>
              <span className="num r dt">{day(file.modified)}</span>
              <span className="pb">
                <u style={{ width: `${percent(file.size, largest)}%`, background: KIND_COLORS[file.kind] }} />
              </span>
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
          ))}
        </div>
      </div>
      <PickBar
        bytes={pickedBytes}
        note={[`${t("files")} ${count(chosen.length)}`, ...cautions.map((caution) => `${t(caution.key === "synced" ? "synced" : "kindDocument")} ${count(caution.count)}`)].join(" · ")}
        empty={chosen.length === 0}
        onClear={() => setPicked(new Map())}
        onReview={review}
      />
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
      {plan && (
        <RemoveDialog
          plan={plan}
          onClose={(_result, stale) => {
            setPlan(null);
            if (stale) setRemovals((current) => current + 1);
          }}
        />
      )}
    </>
  );
}
