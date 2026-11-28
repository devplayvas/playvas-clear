import { lazy, Suspense, useState } from "react";
import { t } from "./i18n";
import type { TextKey } from "./i18n";
import { Icon } from "./icons";
import type { IconName } from "./icons";
import { Analyze } from "./views/Analyze";
import "./styles.css";

const LAB = import.meta.env.VITE_PC_LAB === "1";
const Lab = LAB ? lazy(() => import("./views/Lab").then((module) => ({ default: module.Lab }))) : null;

type View = "analyze" | "lab";

interface Item {
  key: TextKey;
  icon: IconName;
  view?: View;
}

const MENU: { group?: TextKey; items: Item[] }[] = [
  {
    items: [
      { key: "home", icon: "home" },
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
  { key: "settings", icon: "set" },
];

function App() {
  const [view, setView] = useState<View>("analyze");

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
        {view === "analyze" && <Analyze />}
        {view === "lab" && Lab && (
          <Suspense fallback={null}>
            <Lab />
          </Suspense>
        )}
      </main>
    </div>
  );
}

export default App;
