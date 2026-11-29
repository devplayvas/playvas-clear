import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { Drive, Dupes as Result, DupesProgress } from "../api";
import { count, percent, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { day } from "./Large";
import { KIND_COLORS } from "./Treemap";

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];
const MIB = 1024 * 1024;
const MIN_SIZES = [1, 10, 100];
const STEPS: TextKey[] = ["stepCollect", "stepHead", "stepFull"];

interface Props {
  visible: boolean;
  /** Starts a scan of a drive on the disk usage screen. */
  onScan: (drive: string) => void;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
}

export function Dupes({ visible, onScan, onStatus }: Props) {
  const [drives, setDrives] = useState<Drive[]>([]);
  const [scannedDrives, setScannedDrives] = useState<string[]>([]);
  // Drives the user took out of the scope.
  const [left, setLeft] = useState<string[]>([]);
  const [minSize, setMinSize] = useState(MIN_SIZES[0]);
  const [running, setRunning] = useState<DupesProgress | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [kind, setKind] = useState<number | null>(null);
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
      setResult(last);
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
        void api.dupesResult().then((last) => active && setResult(last));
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
    current.current = await api.dupesStart(scope, minSize * MIB);
  }, [scope, minSize]);

  const groups = useMemo(() => (result ? result.groups.filter((group) => kind === null || group.kind === kind) : []), [result, kind]);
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

  const firstUnscanned = drives.find((drive) => !scannedDrives.includes(drive.root));

  return (
    <>
      <div className="head">
        <h1>{t("duplicates")}</h1>
        {result && !running && (
          <div className="usage">
            <b className="num">{size(result.reclaimable)}</b>
            <span className="sub">
              {t("reclaimable")} · {t("groups")} {count(result.total_groups)}
            </span>
          </div>
        )}
        <span className="sp" />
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
        {running ? (
          <button className="btn" onClick={() => void backend.then((api) => api.dupesCancel())}>
            {t("cancel")}
          </button>
        ) : (
          <button className="btn pri" disabled={scope.length === 0} onClick={() => void start()}>
            <Icon name="scan" />
            {result ? t("rescan") : t("scan")}
          </button>
        )}
      </div>
      <div className="cont">
        {scannedDrives.length === 0 && firstUnscanned && (
          <div className="card empty">
            <button className="btn pri large" onClick={() => onScan(firstUnscanned.root)}>
              <Icon name="scan" />
              {t("scan")}
            </button>
          </div>
        )}
        {scannedDrives.length > 0 && (
          <div className="card found">
            <div className="foundbar">
              <span className="sub small">{t("minSize")}</span>
              <div className="seg">
                {MIN_SIZES.map((megabytes) => (
                  <span key={megabytes} className={minSize === megabytes ? "on" : ""} onClick={() => setMinSize(megabytes)}>
                    {megabytes} MB {t("orMore")}
                  </span>
                ))}
              </div>
              <span className="sp" />
              {result && !running && (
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
              )}
            </div>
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
                {groups.map((group) => (
                  <div key={group.files[0].path} className="group">
                    <div className="ghead">
                      <i className="dot" style={{ background: KIND_COLORS[group.kind] }} />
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
                    {group.files.map((file) => (
                      <div key={file.path} className="lrow dupe">
                        <div className="who">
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
                        <button className="btn icon ghost" title={t("reveal")} onClick={() => void backend.then((api) => api.reveal(file.path))}>
                          <Icon name="open" />
                        </button>
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </>
  );
}
