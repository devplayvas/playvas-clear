import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { insideApp } from "./api";
import { applyTheme } from "./settings";

applyTheme();

async function start() {
  let afterRender: (() => void) | undefined;
  if (import.meta.env.VITE_PC_LAB === "1" && insideApp) {
    const selftest = await import("./selftest");
    const mode = await selftest.requestedMode();
    if (mode === "commands") {
      await selftest.runCommandSelftest();
      return;
    }
    if (mode === "ui") afterRender = () => void selftest.runUiSelftest();
    if (mode === "clean") afterRender = () => void selftest.runCleanSelftest();
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
  afterRender?.();
}

void start();
