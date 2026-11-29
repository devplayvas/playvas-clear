import { lazy, Suspense, useState } from "react";
import { t } from "./i18n";
import type { TextKey } from "./i18n";
import { Icon } from "./icons";
import type { IconName } from "./icons";
import { Titlebar } from "./Titlebar";
import { Analyze } from "./views/Analyze";
import { Home } from "./views/Home";
import { Settings } from "./views/Settings";
import "./styles.css";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const Lab = LAB ? lazy(() => import("./views/Lab").then((module) => ({ default: module.Lab }))) : null;

type View = "home" | "analyze" | "settings" | "lab";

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
      { key: "diskClean", icon: "clean" },
      { key: "bigFiles", icon: "big" },
      { key: "duplicates", icon: "dup" },
      { key: "organize", icon: "folder" },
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
  { key: "history", icon: "log" },
  { key: "settings", icon: "set", view: "settings" },
];

function App() {
  const [view, setView] = useState<View>("home");
  // A request from the home screen to show a drive (and folder) on the disk
  // usage screen; the counter makes repeated requests distinct.
  // What the status bar shows; set by the screen that is visible.
  const [status, setStatus] = useState<string[]>([]);
  const [jump, setJump] = useState<{ drive: string; folder?: number; scan?: boolean; request: number } | null>(null);

  const entry = (item: Item) => (
    <a
      key={item.key}
      className={item.view === view ? "on" : item.view ? "" : "off"}
      onClick={() => item.view && setView(item.view)}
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
                setView("analyze");
              }}
            />
          </div>
        )}
        {/* Kept mounted so that scan results survive a visit to another screen. */}
        <div className="screen" hidden={view !== "analyze"}>
          <Analyze visible={view === "analyze"} jump={jump} onStatus={setStatus} />
        </div>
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
        {(view === "analyze" ? status : []).map((part) => (
          <span key={part}>{part}</span>
        ))}
      </footer>
    </div>
  );
}

export default App;
