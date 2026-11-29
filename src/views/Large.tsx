import { useEffect, useMemo, useState } from "react";
import { backend } from "../api";
import type { FoundFile } from "../api";
import { Check } from "../Check";
import { count, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { PickBar } from "./PickBar";
import { Marks, RemoveDialog, cautionsOf } from "./RemoveDialog";
import type { RemovePlan } from "./RemoveDialog";
import { KIND_COLORS } from "./Treemap";

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

interface Props {
  /** The scanned drive, the generation of its scan, and the folder whose files are listed. */
  drive: string;
  scanId: number;
  within: number;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
}

type SortKey = "name" | "modified" | "size";

/** Calendar date of a time given in seconds since the Unix epoch. */
export function day(seconds: number): string {
  if (!seconds) return "";
  const date = new Date(seconds * 1000);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

/** Protected files stay; a file without a known date cannot be confirmed unchanged. */
export const removable = (file: FoundFile) => !file.protected && file.modified > 0;

/** The largest files at or below a folder of a scanned drive, with selection and removal. */
export function Large({ drive, scanId, within, onStatus }: Props) {
  const [kind, setKind] = useState<number | null>(null);
  /** Protected files cannot be removed; they are left out unless asked for. */
  const [hide, setHide] = useState(true);
  const [sort, setSort] = useState<{ key: SortKey; down: boolean }>({ key: "size", down: true });
  const [files, setFiles] = useState<FoundFile[] | null>(null);
  /** Selected files by their id in the scan; kept while the kind filter changes. */
  const [picked, setPicked] = useState<Map<number, FoundFile>>(new Map());
  const [plan, setPlan] = useState<RemovePlan | null>(null);
  /** Counts removals, so that the list is read again after each. */
  const [removals, setRemovals] = useState(0);

  useEffect(() => {
    setFiles(null);
    let active = true;
    void backend.then(async (api) => {
      const found = await api.largeFiles(drive, within, kind, hide).catch(() => []);
      if (active) setFiles(found);
    });
    return () => {
      active = false;
    };
  }, [drive, scanId, within, kind, hide, removals]);

  // A selection belongs to one scan of one drive and to the folder it was made in.
  useEffect(() => {
    setPicked(new Map());
  }, [drive, scanId, within, removals]);

  const shown = useMemo(() => {
    if (!files) return [];
    const turn = sort.down ? -1 : 1;
    const by: Record<SortKey, (a: FoundFile, b: FoundFile) => number> = {
      name: (a, b) => a.name.localeCompare(b.name) * turn,
      size: (a, b) => (a.size - b.size) * turn,
      // Files without a known date go last either way.
      modified: (a, b) => (a.modified && b.modified ? (a.modified - b.modified) * turn : (b.modified ? 1 : 0) - (a.modified ? 1 : 0)),
    };
    return [...files].sort((a, b) => by[sort.key](a, b) || b.size - a.size);
  }, [files, sort]);
  /** A column sorts on its first press and turns round on the next. */
  const sortBy = (key: SortKey) => setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: key !== "name" }));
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
          <span className={heading("name")} onClick={() => sortBy("name")}>
            {t("name")}
          </span>
          <span className={`r ${heading("modified")}`} onClick={() => sortBy("modified")}>
            {t("modified")}
          </span>
          <span className={`r ${heading("size")}`} onClick={() => sortBy("size")}>
            {t("size")}
          </span>
          <span />
        </div>
        <div className="lbody">
          {files && shown.length === 0 && <div className="sub none">{t("noFiles")}</div>}
          {shown.map((file) => (
            <div key={file.path} className={`lrow pick${picked.has(file.id) ? " on" : ""}`} onClick={() => toggle(file)}>
              <Check state={picked.has(file.id)} disabled={!removable(file)} onChange={() => toggle(file)} />
              <div className="who">
                <i className="dot" style={{ background: KIND_COLORS[file.kind] }} />
                <div className="grow">
                  <div className="nm">
                    <span title={file.name}>{file.name}</span>
                    {file.protected ? <span className="tag lock">{t("adviceProtected")}</span> : <Marks synced={file.synced} document={file.document} />}
                  </div>
                  <div className="path sub" title={file.folder}>
                    {file.folder}
                  </div>
                </div>
              </div>
              <span className="num r sub">{day(file.modified)}</span>
              <b className="num r">{size(file.size)}</b>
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
