import { useState } from "react";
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
        </div>
      </div>
    </>
  );
}
