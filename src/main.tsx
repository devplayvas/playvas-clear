import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { insideApp } from "./api";

async function start() {
  if (import.meta.env.VITE_PC_LAB === "1" && insideApp) {
    const { runSelftestIfRequested } = await import("./selftest");
    if (await runSelftestIfRequested()) return;
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}

void start();
