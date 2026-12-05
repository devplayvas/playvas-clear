import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { backend } from "./api";
import { Boundary } from "./Boundary";
import { t } from "./i18n";
import type { TextKey } from "./i18n";
import { MenuIcon } from "./icons";
import { keyboard } from "./keys";
import { lastView, pref, setLastView } from "./settings";
import type { MenuIconName } from "./icons";
import { Titlebar } from "./Titlebar";
import { Analyze } from "./views/Analyze";
import { Clean } from "./views/Clean";
import { History } from "./views/History";
import { Organize } from "./views/Organize";
import { Settings } from "./views/Settings";
import { Optimize } from "./views/Optimize";
import { Programs } from "./views/Programs";
import { Startup } from "./views/Startup";
import "./styles.css";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const Lab = LAB ? lazy(() => import("./views/Lab").then((module) => ({ default: module.Lab }))) : null;

type View = "analyze" | "clean" | "organize" | "recommended" | "programs" | "startup" | "optimize" | "history" | "settings" | "lab";
/** Screens the application may start on as the one left last time. */
const STARTABLE: View[] = ["analyze", "clean", "organize", "startup", "optimize", "history", "settings"];

interface Item {
  key: TextKey;
  /** The name shown under the icon when the menu is a narrow rail. */
  short: TextKey;
  icon: MenuIconName;
  /** The two colours of the box of the icon, top to bottom. */
  color: [string, string];
  view?: View;
}

const MENU: { group?: TextKey; items: Item[] }[] = [
  {
    items: [
      { key: "analyze", short: "navUsage", icon: "map", color: ["#5b9bff", "#2f6bff"], view: "analyze" },
      { key: "diskClean", short: "navClean", icon: "clean", color: ["#34d7a0", "#0ea371"], view: "clean" },
      { key: "recommended", short: "navRecommended", icon: "star", color: ["#ff7b7b", "#e23b3b"], view: "recommended" },
      { key: "organize", short: "navOrganize", icon: "folder", color: ["#ffc23d", "#f08c00"], view: "organize" },
    ],
  },
  {
    group: "groupManage",
    items: [
      { key: "programs", short: "navPrograms", icon: "app", color: ["#a98bff", "#7247f0"], view: "programs" },
      { key: "startup", short: "navStartup", icon: "boot", color: ["#ff9d4d", "#ee6a0c"], view: "startup" },
      { key: "optimize", short: "navOptimize", icon: "gauge", color: ["#3fd6ee", "#0898b5"], view: "optimize" },
    ],
  },
];

const FOOT: Item[] = [
  { key: "history", short: "navHistory", icon: "log", color: ["#8f9db2", "#56647a"], view: "history" },
  { key: "settings", short: "navSettings", icon: "set", color: ["#8f9db2", "#56647a"], view: "settings" },
];

function App() {
  // The screen first shown, as the settings say; one that is opened from another screen only is not started on.
  const [view, setView] = useState<View>(() => {
    const chosen = pref("startView");
    const last = lastView() as View | null;
    if (chosen === "last") return last && STARTABLE.includes(last) ? last : "analyze";
    return chosen;
  });
  useEffect(() => setLastView(view), [view]);
  const [opened, setOpened] = useState(false);
  // The optimization stays mounted once opened: a run goes on while another screen is shown.
  const [optimizeOpened, setOptimizeOpened] = useState(view === "optimize");
  // What the status bar shows; set by the screen that is visible.
  const [status, setStatus] = useState<Partial<Record<View, string[]>>>({});
  // One setter per screen, each of them stable, so that a hidden screen
  // cannot overwrite what the visible one reports.
  const report = useMemo(() => {
    const of = (screen: View) => (parts: string[]) => setStatus((current) => ({ ...current, [screen]: parts }));
    return { analyze: of("analyze"), clean: of("clean"), organize: of("organize") };
  }, []);
  // The back button of the mouse and Alt+Left step back through the folders
  // visited on the screen that is shown. They never change the screen.
  const analyzeBack = useRef<(() => boolean) | null>(null);
  const organizeBack = useRef<(() => boolean) | null>(null);
  const organizeOpen = useRef<((folder: string, pick: string | null) => void) | null>(null);
  // A list just saved, shown in the status bar of the disk usage screen for a while; null as path when saving failed.
  const [exported, setExported] = useState<{ path: string | null } | null>(null);
  useEffect(() => {
    if (!exported) return;
    const timer = setTimeout(() => setExported(null), 30_000);
    return () => clearTimeout(timer);
  }, [exported]);
  const go = (next: View) => {
    if (next === "programs" || next === "recommended") setOpened(true);
    if (next === "optimize") setOptimizeOpened(true);
    if (next !== view) setView(next);
  };
  const win = useRef<HTMLDivElement>(null);
  useEffect(() => (win.current ? keyboard(win.current) : undefined), []);
  const stepBack = useRef(() => {});
  stepBack.current = () => {
    // A window that asks or reports is open; it has to be answered first.
    if (document.querySelector(".veil")) return;
    if (view === "analyze") analyzeBack.current?.();
    if (view === "organize") organizeBack.current?.();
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
    // The menu of the web view (reload, save as, print) has no use here.
    const onMenu = (event: MouseEvent) => {
      if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
    };
    window.addEventListener("contextmenu", onMenu);
    window.addEventListener("mousedown", onMouse);
    window.addEventListener("mouseup", onMouse);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("contextmenu", onMenu);
      window.removeEventListener("mousedown", onMouse);
      window.removeEventListener("mouseup", onMouse);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const entry = (item: Item) => (
    <a
      key={item.key}
      className={item.view === view ? "on" : item.view ? "" : "off"}
      onClick={() => item.view && go(item.view)}
    >
      <MenuIcon name={item.icon} from={item.color[0]} to={item.color[1]} />
      <span className="long">{t(item.key)}</span>
      <span className="short">{t(item.short)}</span>
    </a>
  );

  return (
    <div className="win" ref={win}>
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
        {LAB && entry({ key: "lab", short: "navLab", icon: "lab", color: ["#8f9db2", "#56647a"], view: "lab" })}
        {FOOT.map(entry)}
      </nav>
      <main className="main">
        {/* Kept mounted so that scan results survive a visit to another screen. */}
        <div className="screen" hidden={view !== "analyze"}>
            <Boundary name="analyze">
          <Analyze
            visible={view === "analyze"}
            onStatus={report.analyze}
            backRef={analyzeBack}
            onExported={(path) => setExported({ path })}
            onOrganize={(folder, pick) => {
              go("organize");
              organizeOpen.current?.(folder, pick);
            }}
          />
            </Boundary>
        </div>
        {/* Kept mounted so that what was found and selected survives a visit to another screen. */}
        <div className="screen" hidden={view !== "clean"}>
            <Boundary name="clean">
          <Clean visible={view === "clean"} onStatus={report.clean} />
            </Boundary>
        </div>
        {/* Kept mounted so that the folders that are open stay open. */}
        <div className="screen" hidden={view !== "organize"}>
            <Boundary name="organize">
          <Organize visible={view === "organize"} backRef={organizeBack} openRef={organizeOpen} onStatus={report.organize} />
            </Boundary>
        </div>
        {/* Read when first opened; kept mounted so that a removal under way is still followed. */}
        {opened && (
          <div className="screen" hidden={view !== "programs" && view !== "recommended"}>
            <Boundary name="programs">
            <Programs visible={view === "programs" || view === "recommended"} mode={view === "recommended" ? "recommended" : "all"} onStartup={() => go("startup")} />
            </Boundary>
          </div>
        )}
        {optimizeOpened && (
          <div className="screen" hidden={view !== "optimize"}>
            <Boundary name="optimize">
            <Optimize visible={view === "optimize"} onClean={() => go("clean")} />
            </Boundary>
          </div>
        )}
        {view === "startup" && (
          <div className="screen">
            <Boundary name="startup">
            <Startup onPrograms={() => go("programs")} />
            </Boundary>
          </div>
        )}
        {view === "history" && (
          <div className="screen">
            <Boundary name="history">
            <History />
            </Boundary>
          </div>
        )}
        {view === "settings" && (
          <div className="screen">
            <Boundary name="settings">
            <Settings />
            </Boundary>
          </div>
        )}
        {view === "lab" && Lab && (
          <div className="screen">
            <Boundary name="lab">
            <Suspense fallback={null}>
              <Lab />
            </Suspense>
            </Boundary>
          </div>
        )}
      </main>
      </div>
      <footer className="statusbar num">
        {view === "analyze" && exported ? (
          exported.path ? (
            <>
              <span>
                <b>{t("exported")}</b>
              </span>
              <span title={exported.path}>{exported.path.slice(exported.path.lastIndexOf("\\") + 1)}</span>
              <span>
                <a className="link" onClick={() => void backend.then((api) => api.reveal(exported.path!)).catch(() => {})}>
                  {t("reveal")}
                </a>
              </span>
            </>
          ) : (
            <span className="warn">{t("exportFailed")}</span>
          )
        ) : (
          (status[view] ?? []).map((part) => <span key={part}>{part}</span>)
        )}
      </footer>
    </div>
  );
}

export default App;
