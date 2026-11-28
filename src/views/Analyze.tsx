import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { backend } from "../api";
import type { Children, Drive, NodeInfo, ScanDone, ScanProgress, Tile } from "../api";
import { count, percent, size } from "../format";
import { t } from "../i18n";
import { Icon } from "../icons";
import { KIND_COLORS, Treemap } from "./Treemap";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const LIST_LIMIT = 300;

type Phase = "idle" | "scanning" | "ready";

function driveName(drive: Drive): string {
  const letter = drive.root.replace(/\\$/, "");
  return drive.label ? `${drive.label} (${letter})` : letter;
}

export function Analyze() {
  const [drives, setDrives] = useState<Drive[]>([]);
  const [root, setRoot] = useState<string | null>(null);
  const [phase, setPhase] = useState<Phase>("idle");
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [done, setDone] = useState<ScanDone | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [dir, setDir] = useState(0);
  const [info, setInfo] = useState<NodeInfo | null>(null);
  const [list, setList] = useState<Children | null>(null);
  const [tiles, setTiles] = useState<Tile[]>([]);
  const [selected, setSelected] = useState<number | null>(null);
  const [detail, setDetail] = useState<NodeInfo | null>(null);
  const [area, setArea] = useState({ width: 0, height: 0 });
  const [timing, setTiming] = useState({ fetch: 0, paint: 0 });

  const generation = useRef(0);
  const request = useRef(0);
  const stage = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let active = true;
    const stop: (() => void)[] = [];
    void backend.then(async (api) => {
      const found = await api.drives();
      if (!active) return;
      setDrives(found);
      setRoot((current) => current ?? found[0]?.root ?? null);
      stop.push(
        await api.onProgress((event) => {
          if (event.generation === generation.current) setProgress(event);
        }),
        await api.onDone((event) => {
          if (event.generation !== generation.current) return;
          setDone(event);
          if (event.ok) {
            setNotice(event.cancelled ? t("cancelled") : null);
            setPhase("ready");
            setDir(0);
            setSelected(null);
            setDetail(null);
          } else {
            setNotice(t("failed"));
            setPhase("idle");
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
    const observer = new ResizeObserver(() => {
      setArea({ width: Math.floor(element.clientWidth), height: Math.floor(element.clientHeight) });
    });
    observer.observe(element);
    return () => observer.disconnect();
    // The drawing area exists only once the first directory has loaded.
  }, [phase, hasInfo]);

  // Directory contents: breadcrumb and list.
  useEffect(() => {
    if (phase !== "ready") return;
    let active = true;
    void backend.then(async (api) => {
      const [nodeInfo, children] = await Promise.all([api.node(dir), api.children(dir, LIST_LIMIT)]);
      if (active) {
        setInfo(nodeInfo);
        setList(children);
      }
    });
    return () => {
      active = false;
    };
  }, [phase, dir, done]);

  // Treemap: depends on the directory and on the size of the drawing area.
  useEffect(() => {
    if (phase !== "ready" || area.width < 8 || area.height < 8) return;
    const ticket = ++request.current;
    const started = performance.now();
    void backend.then(async (api) => {
      const result = await api.treemap(dir, area.width, area.height);
      if (ticket !== request.current) return;
      setTiming((current) => ({ ...current, fetch: performance.now() - started }));
      setTiles(result);
    });
  }, [phase, dir, area, done]);

  useEffect(() => {
    if (selected === null) {
      setDetail(null);
      return;
    }
    let active = true;
    void backend.then(async (api) => {
      const nodeInfo = await api.node(selected);
      if (active) setDetail(nodeInfo);
    });
    return () => {
      active = false;
    };
  }, [selected, done]);

  const start = useCallback(async () => {
    if (!root) return;
    const api = await backend;
    setProgress(null);
    setNotice(null);
    setTiles([]);
    setPhase("scanning");
    generation.current = await api.scanStart(root);
  }, [root]);

  const open = (id: number) => {
    setDir(id);
    setSelected(null);
  };

  const parent = info && info.crumbs.length > 1 ? info.crumbs[info.crumbs.length - 2].id : null;
  const shown = detail ?? info;
  const drive = drives.find((item) => item.root === root);

  return (
    <>
      <div className="head">
        <h1>{t("analyze")}</h1>
        <span className="sp" />
        <div className="seg">
          {drives.map((item) => (
            <span
              key={item.root}
              className={item.root === root ? "on" : ""}
              onClick={() => phase !== "scanning" && setRoot(item.root)}
            >
              {item.root.replace(/\\$/, "")}
            </span>
          ))}
        </div>
        {phase === "scanning" ? (
          <button className="btn" onClick={() => void backend.then((api) => api.scanCancel())}>
            {t("cancel")}
          </button>
        ) : (
          <button className="btn pri" disabled={!root} onClick={() => void start()}>
            <Icon name="scan" />
            {phase === "ready" ? t("rescan") : t("scan")}
          </button>
        )}
      </div>

      <div className="cont">
        {phase !== "ready" && (
          <div className="card drivecard">
            {drive && (
              <>
                <div className="row">
                  <b className="dname">{driveName(drive)}</b>
                  <span className="tag p">{drive.file_system}</span>
                  {notice && <span className="tag warn">{notice}</span>}
                </div>
                <div className="row base">
                  <span className="amt num">{size(drive.total_bytes - drive.free_bytes)}</span>
                  <span className="sub">
                    {t("used")} / {size(drive.total_bytes)}
                  </span>
                  <span className="sp" />
                  <span className="sub">
                    {t("free")} <b>{size(drive.free_bytes)}</b>
                  </span>
                </div>
                <div className="bar big">
                  <i style={{ width: `${percent(drive.total_bytes - drive.free_bytes, drive.total_bytes)}%` }} />
                </div>
              </>
            )}
            {phase === "scanning" && (
              <div className="scanning">
                <span className="spin" />
                <b>{t("scanning")}</b>
                <span className="num">
                  {t("files")} {count(progress?.files ?? 0)}
                </span>
                <span className="num">
                  {t("folders")} {count(progress?.dirs ?? 0)}
                </span>
                <span className="num">{size(progress?.bytes ?? 0)}</span>
                <span className="num sub">
                  {(progress?.seconds ?? 0).toFixed(1)} {t("seconds")}
                </span>
              </div>
            )}
          </div>
        )}
        {phase !== "ready" && drives.length > 1 && (
          <div className="drives">
            {drives
              .filter((item) => item.root !== root)
              .map((item) => (
                <div key={item.root} className="card mini" onClick={() => phase !== "scanning" && setRoot(item.root)}>
                  <div className="row">
                    <b>{driveName(item)}</b>
                    <span className="sp" />
                    <span className="sub num">
                      {size(item.total_bytes - item.free_bytes)} / {size(item.total_bytes)}
                    </span>
                  </div>
                  <div className="bar">
                    <i style={{ width: `${percent(item.total_bytes - item.free_bytes, item.total_bytes)}%` }} />
                  </div>
                </div>
              ))}
          </div>
        )}

        {phase === "ready" && info && (
          <>
            <div className="row crumbrow">
              <button className="btn icon" disabled={parent === null} title={t("up")} onClick={() => parent !== null && open(parent)}>
                <Icon name="up" />
              </button>
              <div className="crumb">
                {info.crumbs.map((crumb, index) => (
                  <span key={crumb.id} className={index === info.crumbs.length - 1 ? "cur" : ""} onClick={() => open(crumb.id)}>
                    {crumb.name}
                  </span>
                ))}
              </div>
              <span className="tag p num">
                {size(info.entry.size)} · {t("files")} {count(info.entry.files)}
              </span>
              {notice && <span className="tag warn">{notice}</span>}
              {done && done.errors > 0 && (
                <span className="tag lock num">
                  {t("unread")} {count(done.errors)}
                </span>
              )}
              <span className="sp" />
              {LAB && (
                <span className="sub num lab">
                  {t("layout")} {timing.fetch.toFixed(1)} ms · {t("paint")} {timing.paint.toFixed(1)} ms · {count(tiles.length)} {t("tiles")}
                </span>
              )}
            </div>
            <div className="split">
              <div className="card stage" ref={stage}>
                {area.width > 0 && (
                  <Treemap
                    tiles={tiles}
                    width={area.width}
                    height={area.height}
                    selected={selected}
                    onSelect={(tile) => setSelected(tile && tile.id >= 0 ? tile.id : null)}
                    onOpen={(tile) => open(tile.id)}
                    onPaint={LAB ? (paint) => setTiming((current) => (Math.abs(current.paint - paint) < 0.05 ? current : { ...current, paint })) : undefined}
                  />
                )}
              </div>
              <div className="card side2">
                <div className="hd">
                  <b>{info.crumbs[info.crumbs.length - 1].name}</b>
                  <span className="sub num">
                    {t("items")} {count(list?.total ?? 0)}
                  </span>
                  <span className="sp" />
                  <span className="sub">{t("sortBySize")}</span>
                </div>
                <div className="list">
                  {list?.entries.map((item) => (
                    <div
                      key={item.id}
                      className={`it${item.id === selected ? " on" : ""}`}
                      onClick={() => setSelected(item.id)}
                      onDoubleClick={() => item.dir && open(item.id)}
                    >
                      <i className={item.dir ? "dot dir" : "dot"} style={item.dir ? undefined : { background: KIND_COLORS[item.kind] }} />
                      <div className="grow">
                        <div className="nm">
                          {item.name}
                          {item.incomplete && <span className="tag lock">{t("unread")}</span>}
                          {item.cloud_only && <span className="tag p">{t("cloudOnly")}</span>}
                          {item.link && <span className="tag lock">{t("link")}</span>}
                        </div>
                        <div className="bar">
                          <i style={{ width: `${percent(item.size, info.entry.size)}%`, background: item.dir ? undefined : KIND_COLORS[item.kind] }} />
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
                  <div className="info">
                    <div className="row">
                      <b className="nm">{shown.crumbs[shown.crumbs.length - 1].name}</b>
                      {shown.entry.incomplete && <span className="tag lock">{t("unread")}</span>}
                    </div>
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
                    <button className="btn" onClick={() => void backend.then((api) => api.reveal(shown.path))}>
                      <Icon name="open" />
                      {t("reveal")}
                    </button>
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
