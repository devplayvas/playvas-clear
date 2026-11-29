// Development laboratory: drag and drop experiments. Nothing here touches
// real files; the samples are either in-memory items or a throwaway file in
// the temporary directory.
import { useEffect, useRef, useState } from "react";
import { insideApp } from "../api";
import { t } from "../i18n";

const SAMPLES = ["report.pdf", "photo-01.jpg", "photo-02.jpg", "notes.txt", "setup.exe", "archive.zip"];
const FOLDERS = ["Documents", "Pictures", "Archive"];

interface Drag {
  items: string[];
  x: number;
  y: number;
  over: string | null;
}

function folderAt(x: number, y: number): string | null {
  const element = document.elementFromPoint(x, y) as HTMLElement | null;
  return element?.closest<HTMLElement>("[data-folder]")?.dataset.folder ?? null;
}

export function Lab() {
  const [placed, setPlaced] = useState<Record<string, string[]>>({});
  const [picked, setPicked] = useState<string[]>([]);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [incoming, setIncoming] = useState<{ state: string; paths: string[] }>({ state: "", paths: [] });
  const [outgoing, setOutgoing] = useState("");
  const origin = useRef<{ x: number; y: number; item: string } | null>(null);

  const remaining = SAMPLES.filter((item) => !Object.values(placed).some((group) => group.includes(item)));

  // Files dragged in from File Explorer arrive as window events.
  useEffect(() => {
    if (!insideApp) return;
    let off: (() => void) | undefined;
    let active = true;
    void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
      const stop = await getCurrentWebview().onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "leave") setIncoming((current) => ({ ...current, state: "leave" }));
        else if (payload.type === "over") setIncoming((current) => ({ ...current, state: "over" }));
        else setIncoming({ state: payload.type, paths: payload.paths });
      });
      if (active) off = stop;
      else stop();
    });
    return () => {
      active = false;
      off?.();
    };
  }, []);

  const dragOut = async () => {
    if (!insideApp) return;
    const { invoke } = await import("@tauri-apps/api/core");
    try {
      setOutgoing(await invoke<string>("lab_drag_out"));
    } catch (error) {
      setOutgoing(String(error));
    }
  };

  return (
    <>
      <div className="head">
        <h1>{t("lab")}</h1>
      </div>
      <div className="cont labgrid">
        <div className="card labbox">
          <h2>{t("dragInside")}</h2>
          <div className="labrow">
            <div className="tray">
              {remaining.map((item) => (
                <div
                  key={item}
                  className={`chip${picked.includes(item) ? " on" : ""}${drag?.items.includes(item) ? " moving" : ""}`}
                  onPointerDown={(event) => {
                    if (event.button !== 0) return;
                    if (event.ctrlKey) {
                      setPicked((current) => (current.includes(item) ? current.filter((x) => x !== item) : [...current, item]));
                      return;
                    }
                    if (!picked.includes(item)) setPicked([item]);
                    origin.current = { x: event.clientX, y: event.clientY, item };
                    event.currentTarget.setPointerCapture(event.pointerId);
                  }}
                  onPointerMove={(event) => {
                    const from = origin.current;
                    if (!from) return;
                    if (!drag && Math.hypot(event.clientX - from.x, event.clientY - from.y) < 5) return;
                    const items = picked.includes(from.item) ? picked : [from.item];
                    setDrag({ items, x: event.clientX, y: event.clientY, over: folderAt(event.clientX, event.clientY) });
                  }}
                  onPointerUp={(event) => {
                    origin.current = null;
                    if (!drag) return;
                    const target = folderAt(event.clientX, event.clientY);
                    if (target) {
                      setPlaced((current) => ({ ...current, [target]: [...(current[target] ?? []), ...drag.items] }));
                      setPicked([]);
                    }
                    setDrag(null);
                  }}
                  onPointerCancel={() => {
                    origin.current = null;
                    setDrag(null);
                  }}
                >
                  {item}
                </div>
              ))}
            </div>
            <div className="folders">
              {FOLDERS.map((folder) => (
                <div key={folder} data-folder={folder} className={`folder${drag?.over === folder ? " over" : ""}`}>
                  <b>{folder}</b>
                  <span className="num">{placed[folder]?.length ?? 0}</span>
                </div>
              ))}
            </div>
          </div>
          <button
            className="btn"
            onClick={() => {
              setPlaced({});
              setPicked([]);
            }}
          >
            {t("cancel")}
          </button>
        </div>

        <div className={`card labbox drop${incoming.state === "enter" || incoming.state === "over" ? " over" : ""}`}>
          <h2>{t("dragIn")}</h2>
          <div className="dropzone">
            <b>{incoming.state === "drop" ? `${t("dropped")} ${incoming.paths.length}` : t("dropHere")}</b>
            <span className="sub">{incoming.state}</span>
          </div>
          <div className="paths">
            {incoming.paths.slice(0, 8).map((path) => (
              <div key={path} className="path">
                {path}
              </div>
            ))}
          </div>
        </div>

        <div className="card labbox">
          <h2>{t("dragOut")}</h2>
          <div
            className="dropzone source"
            onPointerDown={(event) => {
              if (event.button === 0) void dragOut();
            }}
          >
            <b>{t("dragOutSample")}</b>
          </div>
          <div className="paths">
            <div className="path">{outgoing}</div>
          </div>
        </div>
      </div>
      {drag && (
        <div className="dragghost" style={{ left: drag.x + 12, top: drag.y + 12 }}>
          {drag.items[0]}
          {drag.items.length > 1 && <i>{drag.items.length}</i>}
        </div>
      )}
    </>
  );
}
