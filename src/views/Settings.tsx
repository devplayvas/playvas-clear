import { useEffect, useState } from "react";
import { backend } from "../api";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import * as settings from "../settings";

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

export function Settings() {
  const [language, setLanguage] = useState(settings.language());
  const [theme, setTheme] = useState(settings.theme());
  const [style, setStyle] = useState(settings.style());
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
            <b>{t("version")}</b>
            <span className="num">{about?.version}</span>
          </div>
        </div>
      </div>
    </>
  );
}
