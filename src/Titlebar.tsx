import { useEffect, useState } from "react";
import { backend, insideApp } from "./api";
import { t } from "./i18n";
import { UPDATE_CHANGED, newerVersion } from "./update";
import type { Newer } from "./update";

type WindowApi = Awaited<typeof import("@tauri-apps/api/window")>;

/** Looked at again this often, so that a window left open asks once a day too. */
const AGAIN = 60 * 60 * 1000;

/** A newer published version while checking is on, followed when the setting changes. */
function useNewer() {
  const [newer, setNewer] = useState<Newer | null>(null);
  useEffect(() => {
    // Only the latest look counts: an answer that arrives after the setting
    // was turned off is not shown.
    let latest = 0;
    const look = () => {
      const mine = ++latest;
      void backend
        .then((api) => api.about())
        .then((about) => newerVersion(about.version))
        .then(
          (found) => mine === latest && setNewer(found),
          () => mine === latest && setNewer(null),
        );
    };
    look();
    const timer = window.setInterval(look, AGAIN);
    window.addEventListener(UPDATE_CHANGED, look);
    return () => {
      latest = -1;
      window.clearInterval(timer);
      window.removeEventListener(UPDATE_CHANGED, look);
    };
  }, []);
  return newer;
}

/** Custom title bar: drag area and the minimise, maximise and close buttons. */
export function Titlebar() {
  const [api, setApi] = useState<WindowApi | null>(null);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!insideApp) return;
    let off: (() => void) | undefined;
    let active = true;
    void import("@tauri-apps/api/window").then(async (module) => {
      if (!active) return;
      setApi(module);
      const current = module.getCurrentWindow();
      setMaximized(await current.isMaximized());
      const stop = await current.onResized(async () => setMaximized(await current.isMaximized()));
      if (active) off = stop;
      else stop();
    });
    return () => {
      active = false;
      off?.();
    };
  }, []);

  const newer = useNewer();
  const current = () => api?.getCurrentWindow();

  return (
    <header className="tbar" data-tauri-drag-region>
      <i className="logo" data-tauri-drag-region />
      <b data-tauri-drag-region>PlayvasClear</b>
      <span className="sp" data-tauri-drag-region />
      {newer && (
        <button className="newver" title={newer.tag} onClick={() => void backend.then((api) => api.updateOpen(newer.tag)).catch(() => {})}>
          {t("newVersion")} <span className="num">{newer.version}</span>
        </button>
      )}
      <button className="wb" aria-label="Minimize" onClick={() => void current()?.minimize()}>
        <svg viewBox="0 0 12 12">
          <path d="M1 6h10" />
        </svg>
      </button>
      <button className="wb" aria-label="Maximize" onClick={() => void current()?.toggleMaximize()}>
        <svg viewBox="0 0 12 12">{maximized ? <path d="M3.5 3.5v-2h7v7h-2M1.5 3.5h7v7h-7z" /> : <rect x="1.5" y="1.5" width="9" height="9" />}</svg>
      </button>
      <button className="wb close" aria-label="Close" onClick={() => void current()?.close()}>
        <svg viewBox="0 0 12 12">
          <path d="M1.5 1.5l9 9M10.5 1.5l-9 9" />
        </svg>
      </button>
    </header>
  );
}
