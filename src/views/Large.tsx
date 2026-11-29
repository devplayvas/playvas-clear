import { useEffect, useMemo, useState } from "react";
import { backend } from "../api";
import type { Drive, FoundFile, ScanDone } from "../api";
import { Check } from "../Check";
import { count, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { PickBar } from "./PickBar";
import { Method, RemoveDialog } from "./RemoveDialog";
import type { RemovePlan } from "./RemoveDialog";
import { KIND_COLORS } from "./Treemap";

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

interface Props {
  /** Starts a scan of a drive on the disk usage screen. */
  onScan: (drive: string) => void;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
}

/** Calendar date of a time given in seconds since the Unix epoch. */
export function day(seconds: number): string {
  if (!seconds) return "";
  const date = new Date(seconds * 1000);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

export function Large({ onScan, onStatus }: Props) {
  const [drives, setDrives] = useState<Drive[]>([]);
  const [results, setResults] = useState<Record<string, ScanDone>>({});
  const [root, setRoot] = useState<string | null>(null);
  const [kind, setKind] = useState<number | null>(null);
  const [order, setOrder] = useState<"size" | "oldest">("size");
  const [files, setFiles] = useState<FoundFile[] | null>(null);
  /** Selected files by their id in the scan; kept while the kind filter changes. */
  const [picked, setPicked] = useState<Map<number, FoundFile>>(new Map());
  const [plan, setPlan] = useState<RemovePlan | null>(null);
  /** Counts removals, so that the list is read again after each. */
  const [removals, setRemovals] = useState(0);

  useEffect(() => {
    let active = true;
    void backend.then(async (api) => {
      const [found, stored] = await Promise.all([api.drives(), api.results()]);
      if (!active) return;
      const byDrive: Record<string, ScanDone> = {};
      for (const done of stored) byDrive[done.drive] = done;
      setDrives(found);
      setResults(byDrive);
      setRoot((current) => current ?? found.find((drive) => byDrive[drive.root])?.root ?? found[0]?.root ?? null);
    });
    return () => {
      active = false;
    };
  }, []);

  const scanned = root ? results[root] : undefined;
  const scanId = scanned?.generation ?? 0;
  useEffect(() => {
    setFiles(null);
    if (!root || !scanId) return;
    let active = true;
    void backend.then(async (api) => {
      const found = await api.largeFiles(root, kind).catch(() => []);
      if (active) setFiles(found);
    });
    return () => {
      active = false;
    };
  }, [root, scanId, kind, removals]);

  // A selection belongs to one scan of one drive.
  useEffect(() => {
    setPicked(new Map());
  }, [root, scanId, removals]);

  /** Protected files stay; a file without a known date cannot be confirmed unchanged. */
  const removable = (file: FoundFile) => !file.protected && file.modified > 0;
  const toggle = (file: FoundFile) => {
    if (!removable(file)) return;
    setPicked((current) => {
      const next = new Map(current);
      if (!next.delete(file.id)) next.set(file.id, file);
      return next;
    });
  };
  const pickedBytes = useMemo(() => [...picked.values()].reduce((sum, file) => sum + file.size, 0), [picked]);
  const review = () => {
    if (!root || picked.size === 0) return;
    const chosen = [...picked.values()].sort((a, b) => b.size - a.size);
    setPlan({
      source: "large",
      bytes: pickedBytes,
      figures: [{ value: count(chosen.length), label: t("files") }],
      rows: chosen.map((file) => ({ key: String(file.id), name: file.name, note: file.folder, method: "recycle", size: file.size })),
      start: (api) =>
        api.filesRemove(
          root,
          scanId,
          chosen.map((file) => file.id),
        ),
    });
  };

  const shown = useMemo(() => {
    if (!files || order === "size") return files ?? [];
    // Files without a known date go last.
    return [...files].sort((a, b) => (a.modified || Number.MAX_SAFE_INTEGER) - (b.modified || Number.MAX_SAFE_INTEGER) || b.size - a.size);
  }, [files, order]);

  useEffect(() => {
    onStatus(files ? [`${t("files")} ${count(files.length)}`, size(files.reduce((sum, file) => sum + file.size, 0))] : []);
    return () => onStatus([]);
  }, [files, onStatus]);

  return (
    <>
      <div className="head">
        <h1>{t("bigFiles")}</h1>
        <span className="sp" />
        <div className="seg">
          {drives.map((item) => (
            <span key={item.root} className={item.root === root ? "on" : ""} onClick={() => setRoot(item.root)}>
              {item.root.replace(/\\$/, "")}
              <i className={`state${results[item.root] ? " done" : ""}`} />
            </span>
          ))}
        </div>
      </div>
      <div className="cont">
        {root && !scanned && (
          <div className="card empty">
            <button className="btn pri large" onClick={() => onScan(root)}>
              <Icon name="scan" />
              {t("scan")}
            </button>
          </div>
        )}
        {root && scanned && (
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
            </div>
            <div className="lhead pick">
              <span />
              <span>{t("name")}</span>
              <span className={`r sort${order === "oldest" ? " on" : ""}`} onClick={() => setOrder("oldest")}>
                {t("modified")}
              </span>
              <span className={`r sort${order === "size" ? " on" : ""}`} onClick={() => setOrder("size")}>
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
                        {file.protected && <span className="tag lock">{t("adviceProtected")}</span>}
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
        )}
        {root && scanned && (
          <PickBar
            bytes={pickedBytes}
            note={`${t("files")} ${count(picked.size)}`}
            mark={<Method method="recycle" />}
            empty={picked.size === 0}
            onClear={() => setPicked(new Map())}
            onReview={review}
          />
        )}
      </div>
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
