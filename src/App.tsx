import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { t } from "./i18n";
import type { TextKey } from "./i18n";
import { Icon } from "./icons";
import type { IconName } from "./icons";
import { Titlebar } from "./Titlebar";
import { Analyze } from "./views/Analyze";
import { Clean } from "./views/Clean";
import { Dupes } from "./views/Dupes";
import { History } from "./views/History";
import { Home } from "./views/Home";
import { Large } from "./views/Large";
import { Organize } from "./views/Organize";
import { Settings } from "./views/Settings";
import "./styles.css";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const Lab = LAB ? lazy(() => import("./views/Lab").then((module) => ({ default: module.Lab }))) : null;

type View = "home" | "analyze" | "clean" | "large" | "dupes" | "organize" | "history" | "settings" | "lab";

interface Item {
  key: TextKey;
  icon: IconName;
  view?: View;
}

const MENU: { group?: TextKey; items: Item[] }[] = [
  {
    items: [
      { key: "home", icon: "home", view: "home" },
      { key: "analyze", icon: "map", view: "analyze" },
    ],
  },
  {
    group: "groupClean",
    items: [
      { key: "diskClean", icon: "clean", view: "clean" },
      { key: "bigFiles", icon: "big", view: "large" },
      { key: "duplicates", icon: "dup", view: "dupes" },
      { key: "organize", icon: "folder", view: "organize" },
    ],
  },
  {
    group: "groupManage",
    items: [
      { key: "programs", icon: "app" },
      { key: "startup", icon: "boot" },
    ],
  },
];

const FOOT: Item[] = [
  { key: "history", icon: "log", view: "history" },
  { key: "settings", icon: "set", view: "settings" },
];

function App() {
  const [view, setView] = useState<View>("home");
  // A request from the home screen to show a drive (and folder) on the disk
  // usage screen; the counter makes repeated requests distinct.
  // What the status bar shows; set by the screen that is visible.
  const [status, setStatus] = useState<Partial<Record<View, string[]>>>({});
  // One setter per screen, each of them stable, so that a hidden screen
  // cannot overwrite what the visible one reports.
  const report = useMemo(() => {
    const of = (screen: View) => (parts: string[]) => setStatus((current) => ({ ...current, [screen]: parts }));
    return { analyze: of("analyze"), clean: of("clean"), large: of("large"), dupes: of("dupes") };
  }, []);
  const [jump, setJump] = useState<{ drive: string; folder?: number; scan?: boolean; request: number } | null>(null);
  // A request from the disk usage screen to show a cleanup rule on the disk cleanup screen.
  const [cleanFocus, setCleanFocus] = useState<{ rule: string; request: number } | null>(null);

  // Screens shown before the current one, and the folder trail of the disk
  // usage screen: the back button of the mouse and Alt+Left step through both.
  const trail = useRef<View[]>([]);
  const analyzeBack = useRef<(() => boolean) | null>(null);
  const organizeBack = useRef<(() => boolean) | null>(null);
  const go = (next: View) => {
    if (next === view) return;
    trail.current = [...trail.current, view].slice(-50);
    setView(next);
  };
  const stepBack = useRef(() => {});
  stepBack.current = () => {
    // A window that asks or reports is open; it has to be answered first.
    if (document.querySelector(".veil")) return;
    if (view === "analyze" && analyzeBack.current?.()) return;
    if (view === "organize" && organizeBack.current?.()) return;
    const previous = trail.current.pop();
    if (previous) setView(previous);
  };
  useEffect(() => {
    // Button 3 is the "back" side button; the web view must not act on it itself.
    const onMouse = (event: MouseEvent) => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      if (event.type === "mouseup" && event.button === 3) stepBack.current();
    };
    const onKey = (event: KeyboardEvent) => {
      if (!event.altKey || event.ctrlKey || event.shiftKey || event.code !== "ArrowLeft") return;
      event.preventDefault();
      stepBack.current();
    };
    window.addEventListener("mousedown", onMouse);
    window.addEventListener("mouseup", onMouse);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onMouse);
      window.removeEventListener("mouseup", onMouse);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const scanDrive = (drive: string) => {
    setJump((current) => ({ drive, scan: true, request: (current?.request ?? 0) + 1 }));
    go("analyze");
  };

  const entry = (item: Item) => (
    <a
      key={item.key}
      className={item.view === view ? "on" : item.view ? "" : "off"}
      onClick={() => item.view && go(item.view)}
    >
      <Icon name={item.icon} />
      {t(item.key)}
    </a>
  );

  return (
    <div className="win">
      <Titlebar />
      <div className="body">
      <nav className="side">
        {MENU.map((section, index) => (
          <div key={index} className="sec">
            {section.group && <div className="grp">{t(section.group)}</div>}
            {section.items.map(entry)}
          </div>
        ))}
        <div className="fill" />
        {LAB && entry({ key: "lab", icon: "lab", view: "lab" })}
        {FOOT.map(entry)}
      </nav>
      <main className="main">
        {view === "home" && (
          <div className="screen">
            <Home
              visible
              onOpen={(drive, folder, scan) => {
                setJump((current) => ({ drive, folder, scan, request: (current?.request ?? 0) + 1 }));
                go("analyze");
              }}
            />
          </div>
        )}
        {/* Kept mounted so that scan results survive a visit to another screen. */}
        <div className="screen" hidden={view !== "analyze"}>
          <Analyze
            visible={view === "analyze"}
            jump={jump}
            onStatus={report.analyze}
            backRef={analyzeBack}
            onClean={(rule) => {
              if (rule) setCleanFocus((current) => ({ rule, request: (current?.request ?? 0) + 1 }));
              go("clean");
            }}
          />
        </div>
        {/* Kept mounted so that what was found and selected survives a visit to another screen. */}
        <div className="screen" hidden={view !== "clean"}>
          <Clean visible={view === "clean"} onStatus={report.clean} focus={cleanFocus} />
        </div>
        {view === "large" && (
          <div className="screen">
            <Large onScan={scanDrive} onStatus={report.large} />
          </div>
        )}
        {/* Kept mounted so that a comparison keeps reporting while another screen is shown. */}
        <div className="screen" hidden={view !== "dupes"}>
          <Dupes visible={view === "dupes"} onScan={scanDrive} onStatus={report.dupes} />
        </div>
        {/* Kept mounted so that the folders that are open stay open. */}
        <div className="screen" hidden={view !== "organize"}>
          <Organize visible={view === "organize"} backRef={organizeBack} />
        </div>
        {view === "history" && (
          <div className="screen">
            <History />
          </div>
        )}
        {view === "settings" && (
          <div className="screen">
            <Settings />
          </div>
        )}
        {view === "lab" && Lab && (
          <div className="screen">
            <Suspense fallback={null}>
              <Lab />
            </Suspense>
          </div>
        )}
      </main>
      </div>
      <footer className="statusbar num">
        {(status[view] ?? []).map((part) => (
          <span key={part}>{part}</span>
        ))}
      </footer>
    </div>
  );
}

export default App;
