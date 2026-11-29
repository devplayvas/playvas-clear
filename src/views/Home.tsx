import { useEffect, useState } from "react";
import { backend } from "../api";
import type { Drive, Overview, ScanDone } from "../api";
import { percent, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { KIND_COLORS } from "./Treemap";

const KIND_NAMES: TextKey[] = ["kindVideo", "kindImage", "kindAudio", "kindDocument", "kindArchive", "kindProgram", "kindSystem", "kindOther"];

interface Props {
  visible: boolean;
  /** Shows a drive, and optionally one of its folders, on the disk usage screen; `scan` starts a scan of the drive. */
  onOpen: (drive: string, folder?: number, scan?: boolean) => void;
}

function driveName(drive: Drive): string {
  const letter = drive.root.replace(/\\$/, "");
  const fallback = drive.kind === "removable" ? t("removableDisk") : drive.kind === "network" ? t("networkDrive") : t("localDisk");
  return `${drive.label || fallback} (${letter})`;
}

function when(milliseconds: number): string {
  return new Date(milliseconds).toLocaleString(undefined, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
}

export function Home({ visible, onOpen }: Props) {
  const [drives, setDrives] = useState<Drive[]>([]);
  const [results, setResults] = useState<Record<string, ScanDone>>({});
  const [root, setRoot] = useState<string | null>(null);
  const [overview, setOverview] = useState<Overview | null>(null);

  // Refreshed every time the screen is shown: scans happen elsewhere.
  useEffect(() => {
    if (!visible) return;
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
  }, [visible]);

  const scanned = root ? results[root] : undefined;
  const scanId = scanned?.generation ?? 0;
  useEffect(() => {
    if (!visible || !root || !scanId) {
      setOverview(null);
      return;
    }
    let active = true;
    void backend.then(async (api) => {
      const data = await api.overview(root).catch(() => null);
      if (active) setOverview(data);
    });
    return () => {
      active = false;
    };
  }, [visible, root, scanId]);

  const largest = overview?.top[0]?.size ?? 0;

  return (
    <>
      <div className="head">
        <h1>{t("home")}</h1>
      </div>
      <div className="cont home">
        <div className="drives wide">
          {drives.map((drive) => {
            const used = drive.total_bytes - drive.free_bytes;
            const done = results[drive.root];
            const kinds = done && done.bytes > 0 ? done.kind_bytes : null;
            return (
              <div key={drive.root} className={`card mini${drive.root === root ? " on" : ""}`} onClick={() => setRoot(drive.root)}>
                <div className="row">
                  <b>{driveName(drive)}</b>
                  {percent(drive.free_bytes, drive.total_bytes) < 15 && (
                    <span className="tag warn num">
                      {t("free")} {Math.round(percent(drive.free_bytes, drive.total_bytes))}%
                    </span>
                  )}
                  <span className="sp" />
                  <span className="sub num small">{done ? `${t("scanned")} ${when(done.finished_at)}` : t("notScanned")}</span>
                  <button
                    className={`btn compact${done ? "" : " pri"}`}
                    onClick={(event) => {
                      event.stopPropagation();
                      onOpen(drive.root, undefined, !done);
                    }}
                  >
                    <Icon name={done ? "map" : "scan"} />
                    {t(done ? "analyze" : "scan")}
                  </button>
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
                  {kinds ? (
                    kinds.map((bytes, kind) => (
                      <i key={kind} style={{ width: `${(percent(bytes, done.bytes) * percent(used, drive.total_bytes)) / 100}%`, background: KIND_COLORS[kind] }} />
                    ))
                  ) : (
                    <i style={{ width: `${percent(used, drive.total_bytes)}%` }} />
                  )}
                </div>
                <div className="legend">
                  {kinds &&
                    kinds
                      .map((bytes, kind) => ({ bytes, kind }))
                      .filter((item) => item.bytes > 0)
                      .sort((a, b) => b.bytes - a.bytes)
                      .slice(0, 4)
                      .map((item) => (
                        <span key={item.kind} className="num">
                          <i style={{ background: KIND_COLORS[item.kind] }} />
                          {t(KIND_NAMES[item.kind])} {size(item.bytes)}
                        </span>
                      ))}
                </div>
              </div>
            );
          })}
        </div>

        {root && scanned && overview && (
          <div className="pair">
            <div className="card box">
              <h2>
                {t("topFolders")}
                <span onClick={() => onOpen(root)}>{t("analyze")} ›</span>
              </h2>
              <div className="rows">
              {overview.top.map((folder) => (
                <div key={folder.id} className="cul" onClick={() => onOpen(root, folder.id)}>
                  <i className="dot dir" style={{ background: KIND_COLORS[folder.kind] }} />
                  <div className="grow">
                    <div className="nm">{folder.path.split("\\").slice(-2).join(" › ")}</div>
                    <div className="path">
                      {root}
                      {folder.path}
                    </div>
                  </div>
                  <div className="bar">
                    <i style={{ width: `${percent(folder.size, largest)}%`, background: KIND_COLORS[folder.kind] }} />
                  </div>
                  <b className="num">{size(folder.size)}</b>
                </div>
              ))}
              </div>
            </div>
            <div className="card box">
              <h2>
                {t("grownSince")}
                {overview.previous_at !== null && (
                  <span className="plain num">
                    {when(overview.previous_at)} {t("compared")}
                  </span>
                )}
              </h2>
              <div className="rows">
              {overview.previous_at === null && <div className="sub none">{t("noPrevious")}</div>}
              {overview.previous_at !== null && overview.growth.length === 0 && <div className="sub none">{t("noGrowth")}</div>}
              {overview.growth.map((item) => (
                <div key={item.path} className="grown">
                  <div className="grow">
                    <div className="nm">{item.path.split("\\").slice(-2).join(" › ")}</div>
                    <div className="path">
                      {root}
                      {item.path}
                    </div>
                  </div>
                  <b className="num up">+{size(item.after - item.before)}</b>
                </div>
              ))}
              </div>
            </div>
          </div>
        )}
      </div>
    </>
  );
}
