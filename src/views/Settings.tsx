import { useEffect, useRef, useState } from "react";
import { PROTECTED_CHANGED, backend, protectFolder } from "../api";
import type { ProtectedFolders } from "../api";
import { Icon } from "../icons";
import type { IconName } from "../icons";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import * as settings from "../settings";
import * as update from "../update";

function Choice<T extends string>({ value, options, onChange }: { value: T; options: [T, TextKey][]; onChange: (value: T) => void }) {
  return (
    <div className="seg">
      {options.map(([option, label]) => (
        <span key={option} className={option === value ? "on" : ""} onClick={() => onChange(option)}>
          {t(label)}
        </span>
      ))}
    </div>
  );
}

/** The folders nothing is removed, moved or renamed in. */
function Protected() {
  const [list, setList] = useState<ProtectedFolders | null>(null);
  const [note, setNote] = useState<TextKey | null>(null);
  const read = () => void backend.then((api) => api.protectedList()).then(setList, () => setList({ readable: false, folders: [] }));
  useEffect(read, []);
  const done = (found: ProtectedFolders) => {
    setList(found);
    setNote(null);
    window.dispatchEvent(new Event(PROTECTED_CHANGED));
  };
  const failed = (error: unknown) => {
    setNote(error === "listed" ? "alreadyProtected" : error === "unreadable" ? "cannotRead" : "cannotSave");
    read();
  };
  const add = async () => {
    const api = await backend;
    const path = await api.protectedPick().catch(() => null);
    if (!path) return;
    await protectFolder(path).then((found) => {
      setList(found);
      setNote(null);
    }, failed);
  };
  const remove = (path: string) => void backend.then((api) => api.protectedRemove(path)).then(done, failed);
  return (
    <>
      <div className="ophead">
        <b>{t("protectedFolders")}</b>
        {list?.readable && <span className="sub num">{list.folders.length}</span>}
        {list && !list.readable && <span className="tag warn">{t("cannotRead")}</span>}
        {note && <span className="tag warn">{t(note)}</span>}
        <span className="sp" />
        <button className="btn sm" disabled={!list?.readable} onClick={() => void add()}>
          <Icon name="open" />
          {t("addFolder")}
        </button>
      </div>
      {list?.folders.map((folder) => (
        <div key={folder.path} className="prow">
          <Icon name="open" />
          <span className="fit" title={folder.path}>
            {folder.path}
          </span>
          {folder.present ? <span /> : <span className="tag warn">{t("notConnected")}</span>}
          <button className="btn icon plain" title={t("removeFromList")} aria-label={t("removeFromList")} onClick={() => remove(folder.path)}>
            <Icon name="x" />
          </button>
        </div>
      ))}
    </>
  );
}

/** What is protected whatever the settings: nothing there is removed, moved or renamed. */
const BUILT_IN: [TextKey, string][] = [
  ["reasonSystem", "C:\\Windows"],
  ["reasonPrograms", "Program Files · ProgramData"],
  ["reasonAppData", "AppData"],
  ["reasonCredentials", "NPKI · GPKI · Chrome · Edge · Firefox"],
  ["reasonDataStore", ".vhdx · .vmdk · .pst · .ost"],
  ["reasonUserFolder", ""],
  ["reasonDriveRoot", "C:\\ · D:\\"],
];

type Page = "general" | "display" | "organize" | "analyze" | "protection" | "about";
const PAGES: [Page, TextKey, IconName][] = [
  ["general", "setGeneral", "set"],
  ["display", "setDisplay", "sun"],
  ["organize", "organize", "folder"],
  ["analyze", "analyze", "map"],
  ["protection", "setProtection", "shield"],
  ["about", "setAbout", "info"],
];

function Row({ name, children }: { name: TextKey; children: React.ReactNode }) {
  return (
    <div className="option">
      <b>{t(name)}</b>
      <div className="right">{children}</div>
    </div>
  );
}

/** A choice kept among the settings, drawn as a segmented control. */
function Pref<N extends settings.PrefName>({ name, options }: { name: N; options: [settings.PrefValue<N>, TextKey][] }) {
  const [value, setValue] = useState(settings.pref(name));
  return (
    <Choice
      value={value}
      options={options}
      onChange={(next) => {
        settings.setPref(name, next);
        setValue(next);
      }}
    />
  );
}

/** A small picture of a look, in the colours of the mode in use. */
function ThemeCard({ value, on, onPick }: { value: settings.Style; on: boolean; onPick: () => void }) {
  return (
    <div className={`tpick ${value}${on ? " on" : ""}`} role="radio" aria-checked={on} tabIndex={0} onClick={onPick} onKeyDown={(event) => (event.key === "Enter" || event.key === " ") && onPick()}>
      <div className="mini">
        <div className="rail">
          <i className="acc" />
          <i />
          <i />
        </div>
        <div className="body">
          <i className="acc" />
          <i />
          <i />
          <i />
        </div>
      </div>
      <b>
        {t(value === "ocean" ? "styleOcean" : "styleGraphite")}
        <span className="dot" />
      </b>
    </div>
  );
}

/** A group of settings, with its name and icon. */
function Group({ page, label, icon, at, children }: { page: Page; label: TextKey; icon: IconName; at: (page: Page, element: HTMLDivElement | null) => void; children: React.ReactNode }) {
  return (
    <div className="card sgroup" data-page={page} ref={(element) => at(page, element)}>
      <h3>
        <Icon name={icon} />
        {t(label)}
      </h3>
      {children}
    </div>
  );
}

export function Settings() {
  const [page, setPage] = useState<Page>("general");
  const groups = useRef(new Map<Page, HTMLDivElement>());
  const at = (key: Page, element: HTMLDivElement | null) => {
    if (element) groups.current.set(key, element);
    else groups.current.delete(key);
  };
  /** Moves to a group and marks it for a moment. */
  const go = (key: Page) => {
    setPage(key);
    const element = groups.current.get(key);
    if (!element) return;
    element.scrollIntoView?.({ block: "nearest" });
    element.classList.remove("flash");
    void element.offsetWidth;
    element.classList.add("flash");
  };
  const [builtIn, setBuiltIn] = useState(false);
  const [language, setLanguage] = useState(settings.language());
  const [theme, setTheme] = useState(settings.theme());
  const [style, setStyle] = useState(settings.style());
  const [checking, setChecking] = useState(update.checking() ? "on" : "off");
  const [about, setAbout] = useState<{ version: string; errors: boolean } | null>(null);
  const [newer, setNewer] = useState<update.Newer | null | "failed" | "asking" | undefined>(undefined);
  const [resetting, setResetting] = useState(false);
  useEffect(() => {
    let active = true;
    void backend.then((api) => api.about()).then((found) => active && setAbout(found), () => {});
    return () => {
      active = false;
    };
  }, []);
  // The answer known so far, without asking.
  useEffect(() => {
    if (!about || newer !== undefined) return;
    void update.newerVersion(about.version).then((found) => setNewer((current) => (current === undefined ? found : current)));
  }, [about, newer]);
  const open = (which: "repo" | "notices") => void backend.then((api) => api.siteOpen(which)).catch(() => {});
  return (
    <>
      <div className="cont settings">
        <div className="setwrap">
          <div className="card setnav" role="tablist">
            {PAGES.map(([key, label, icon]) => (
              <a key={key} role="tab" aria-selected={page === key} className={page === key ? "on" : ""} onClick={() => go(key)}>
                <Icon name={icon} />
                <span>{t(label)}</span>
              </a>
            ))}
          </div>
          <div className="setpage">
            <div className="setcol">
              <Group page="general" label="setGeneral" icon="set" at={at}>
                <Row name="language">
                  <Choice
                    value={language}
                    options={[
                      ["system", "system"],
                      ["ko", "korean"],
                      ["en", "english"],
                    ]}
                    onChange={(value) => {
                      settings.setLanguage(value);
                      setLanguage(value);
                      // Texts are chosen once at start; scan results are kept by the core.
                      window.location.reload();
                    }}
                  />
                </Row>
                <Row name="startView">
                  <Pref
                    name="startView"
                    options={[
                      ["analyze", "analyze"],
                      ["organize", "organize"],
                      ["last", "lastScreen"],
                    ]}
                  />
                </Row>
                <Row name="updateCheck">
                  <Choice
                    value={checking}
                    options={[
                      ["on", "switchOn"],
                      ["off", "switchOff"],
                    ]}
                    onChange={(value) => {
                      update.setChecking(value === "on");
                      setChecking(value);
                    }}
                  />
                </Row>
              </Group>
              <Group page="organize" label="organize" icon="folder" at={at}>
                <Row name="orgStart">
                  <Pref
                    name="orgStart"
                    options={[
                      ["tabs", "lastTabs"],
                      ["favorite", "firstFavorite"],
                    ]}
                  />
                </Row>
                <Row name="defaultView">
                  <Pref
                    name="orgLayout"
                    options={[
                      ["icons", "viewIcons"],
                      ["list", "viewList"],
                    ]}
                  />
                </Row>
                <Row name="defaultPanes">
                  <Pref
                    name="orgPanes"
                    options={[
                      ["one", "onePane"],
                      ["two", "twoPanes"],
                    ]}
                  />
                </Row>
                <Row name="hiddenFiles">
                  <Pref
                    name="orgHidden"
                    options={[
                      ["hide", "hideValue"],
                      ["show", "showValue"],
                    ]}
                  />
                </Row>
                <Row name="extensions">
                  <Pref
                    name="orgExtensions"
                    options={[
                      ["show", "showValue"],
                      ["hide", "hideValue"],
                    ]}
                  />
                </Row>
                <Row name="previews">
                  <Pref
                    name="orgThumbs"
                    options={[
                      ["on", "switchOn"],
                      ["off", "switchOff"],
                    ]}
                  />
                </Row>
                <Row name="sameNameSetting">
                  <Pref
                    name="orgConflict"
                    options={[
                      ["ask", "askValue"],
                      ["keepBoth", "keepBoth"],
                      ["skip", "skip"],
                    ]}
                  />
                </Row>
              </Group>
              <Group page="analyze" label="analyze" icon="map" at={at}>
                <Row name="mapColor">
                  <Pref
                    name="mapColor"
                    options={[
                      ["kind", "colorKind"],
                      ["age", "colorAge"],
                    ]}
                  />
                </Row>
                <Row name="largeFilter">
                  <Pref
                    name="largeFilter"
                    options={[
                      ["unprotected", "hideProtected"],
                      ["all", "all"],
                    ]}
                  />
                </Row>
              </Group>
            </div>
            <div className="setcol">
              <Group page="display" label="setDisplay" icon="sun" at={at}>
                <div className="themes" role="radiogroup" aria-label={t("theme")}>
                  {(["ocean", "graphite"] as const).map((value) => (
                    <ThemeCard
                      key={value}
                      value={value}
                      on={style === value}
                      onPick={() => {
                        settings.setStyle(value);
                        setStyle(value);
                      }}
                    />
                  ))}
                </div>
                <Row name="mode">
                  <Choice
                    value={theme}
                    options={[
                      ["system", "system"],
                      ["light", "light"],
                      ["dark", "dark"],
                    ]}
                    onChange={(value) => {
                      settings.setTheme(value);
                      setTheme(value);
                    }}
                  />
                </Row>
                <Row name="zoom">
                  <ZoomChoice />
                </Row>
              </Group>
              <Group page="protection" label="setProtection" icon="shield" at={at}>
                <Protected />
                <div className="ophead toggle" role="button" aria-expanded={builtIn} onClick={() => setBuiltIn((open) => !open)}>
                  <Icon name={builtIn ? "chevDown" : "chev"} />
                  <b>{t("builtInProtection")}</b>
                  <span className="sub num">{BUILT_IN.length}</span>
                </div>
                {builtIn &&
                  BUILT_IN.map(([label, where]) => (
                    <div key={label} className="prow fixed">
                      <Icon name="lock" />
                      <span className="fit">{t(label)}</span>
                      <span className="sub" title={where}>
                        {label === "reasonUserFolder" ? [t("placeDocuments"), t("placePictures"), t("placeDesktop")].join(" · ") : where}
                      </span>
                    </div>
                  ))}
              </Group>
              <Group page="about" label="setAbout" icon="info" at={at}>
                <div className="about">
                  <i className="logo big" />
                  <div>
                    <b>PlayvasClear</b>
                    <span className="sub num">{about?.version} · GPL-3.0</span>
                  </div>
                </div>
                <Row name="newRelease">
                  {newer === "failed" && <span className="tag warn">{t("refFailed")}</span>}
                  {newer === null && <span className="tag safe">{t("latest")}</span>}
                  {newer && typeof newer === "object" && (
                    <a className="tag p link" onClick={() => void backend.then((api) => api.updateOpen(newer.tag)).catch(() => {})}>
                      {newer.version}
                    </a>
                  )}
                  <button
                    className="btn"
                    disabled={!about || newer === "asking"}
                    onClick={() => {
                      if (!about) return;
                      setNewer("asking");
                      void update.checkNow(about.version).then(setNewer);
                    }}
                  >
                    {t("checkNow")}
                  </button>
                </Row>
                <Row name="sourceCode">
                  <button className="btn" onClick={() => open("repo")}>
                    <Icon name="ext" />
                    GitHub
                  </button>
                </Row>
                <Row name="notices">
                  <button className="btn" onClick={() => open("notices")}>
                    {t("view")}
                  </button>
                </Row>
                <Row name="errorLog">
                  <button className="btn" disabled={!about?.errors} onClick={() => void backend.then((api) => api.errorOpen()).catch(() => {})}>
                    {t("reveal")}
                  </button>
                </Row>
                <Row name="resetSettings">
                  <button className="btn dangerous" onClick={() => setResetting(true)}>
                    {t("reset")}
                  </button>
                </Row>
              </Group>
            </div>
          </div>
        </div>
      </div>
      {resetting && (
        <div className="veil" onClick={() => setResetting(false)}>
          <div className="card ask" onClick={(event) => event.stopPropagation()}>
            <h2>{t("resetSettings")}</h2>
            <div className="askbtns">
              <button className="btn" autoFocus onClick={() => setResetting(false)}>
                {t("cancel")}
              </button>
              <button
                className="btn pri"
                onClick={() => {
                  settings.resetSettings();
                  void backend
                    .then((api) => api.zoomSet(0.9))
                    .catch(() => {})
                    .finally(() => window.location.reload());
                }}
              >
                {t("reset")}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}

/** How large everything is drawn; the application keeps the choice for its next start. */
function ZoomChoice() {
  const [value, setValue] = useState(settings.pref("zoom"));
  return (
    <Choice
      value={value}
      options={[
        ["0.8", "zoom80"],
        ["0.9", "zoom90"],
        ["1", "zoom100"],
        ["1.1", "zoom110"],
      ]}
      onChange={(next) => {
        const before = value;
        setValue(next);
        settings.setPref("zoom", next);
        void backend
          .then((api) => api.zoomSet(Number(next)))
          .catch(() => {
            setValue(before);
            settings.setPref("zoom", before);
          });
      }}
    />
  );
}
