import { useEffect, useState } from "react";
import { PROTECTED_CHANGED, backend, protectFolder } from "../api";
import type { ProtectedFolders } from "../api";
import { Icon } from "../icons";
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
    <div className="card options protect">
      <div className="ophead">
        <b>{t("protectedFolders")}</b>
        {list?.readable && <span className="sub num">{list.folders.length}</span>}
        {list && !list.readable && <span className="tag warn">{t("cannotRead")}</span>}
        {note && <span className="tag warn">{t(note)}</span>}
        <span className="sp" />
        <button className="btn" disabled={!list?.readable} onClick={() => void add()}>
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
    </div>
  );
}

export function Settings() {
  const [language, setLanguage] = useState(settings.language());
  const [theme, setTheme] = useState(settings.theme());
  const [style, setStyle] = useState(settings.style());
  const [checking, setChecking] = useState(update.checking() ? "on" : "off");
  const [about, setAbout] = useState<{ version: string; errors: boolean } | null>(null);
  useEffect(() => {
    let active = true;
    void backend.then((api) => api.about()).then((found) => active && setAbout(found), () => {});
    return () => {
      active = false;
    };
  }, []);
  return (
    <>
      <div className="cont">
        <div className="card options">
          <div className="option">
            <b>{t("language")}</b>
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
          </div>
          <div className="option">
            <b>{t("theme")}</b>
            <Choice
              value={style}
              options={[
                ["ocean", "styleOcean"],
                ["graphite", "styleGraphite"],
              ]}
              onChange={(value) => {
                settings.setStyle(value);
                setStyle(value);
              }}
            />
          </div>
          <div className="option">
            <b>{t("mode")}</b>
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
          </div>
          <div className="option">
            <b>{t("errorLog")}</b>
            <button className="btn" disabled={!about?.errors} onClick={() => void backend.then((api) => api.errorOpen()).catch(() => {})}>
              {t("reveal")}
            </button>
          </div>
          <div className="option">
            <b>{t("updateCheck")}</b>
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
          </div>
          <div className="option">
            <b>{t("version")}</b>
            <span className="num">{about?.version}</span>
          </div>
        </div>
        <Protected />
      </div>
    </>
  );
}
