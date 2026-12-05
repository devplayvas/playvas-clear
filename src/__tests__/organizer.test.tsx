// The folder organizer of 0.4.1: undoing from the tool bar, removing to the
// Recycle Bin after a confirmation, and the settings it follows.
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({
  backend: Promise.resolve(api),
  insideApp: false,
  protectFolder: async (path: string) => ({ folders: [path] }),
  PROTECTED_CHANGED: "playvas-clear-protected",
}));

import { setPref } from "../settings";
import { Organize } from "../views/Organize";
import { Settings } from "../views/Settings";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
const DOWNLOADS = "C:\\Users\\u\\Downloads";
const DOCUMENTS = "C:\\Users\\u\\Documents";
const item = (name: string, extra: Record<string, unknown> = {}) => ({ name, path: `${DOWNLOADS}\\${name}`, dir: false, link: false, size: 10, modified: 0, kind: 0, locked: false, closed: false, hidden: false, ...extra });
const empty = { moves: 0, renames: 0, folders: 0, copies: 0, deleted: 0, steps: 0 };

afterEach(() => {
  cleanup();
  localStorage.clear();
  for (const key of Object.keys(api)) delete api[key];
});

function backendWith(calls: { recycled: { items: string[]; confirmed: string[] }[]; undone: boolean[]; listed: { path: string; hidden?: boolean }[] }) {
  let summary = { ...empty };
  let items = [item("photos", { dir: true }), item("a.mp4"), item("report.docx"), item(".memo.txt", { hidden: true }), item("desktop.ini", { locked: true })];
  api.orgPlaces = async () => [
    { key: "downloads", path: DOWNLOADS, label: "" },
    { key: "documents", path: DOCUMENTS, label: "" },
  ];
  api.orgSummary = async () => summary;
  api.orgList = async (path: string, hidden?: boolean) => {
    calls.listed.push({ path, hidden });
    const shown = path === DOWNLOADS ? items.filter((one) => hidden || !one.hidden) : [];
    return { path, parent: "C:\\Users\\u", crumbs: [], closed: false, items: shown };
  };
  api.orgRecyclePlan = async (paths: string[]) =>
    paths.map((path) => {
      const found = items.find((one) => one.path === path)!;
      return { path, name: found.name, dir: found.dir, files: found.dir ? 3 : 1, bytes: 100, synced: false, document: path.endsWith(".docx"), refused: found.locked ? "protected" : null };
    });
  api.orgRecycle = async (paths: string[], confirmed: string[]) => {
    calls.recycled.push({ items: paths, confirmed });
    items = items.filter((one) => !paths.includes(one.path));
    summary = { ...summary, deleted: summary.deleted + paths.length, steps: summary.steps + 1 };
    return { removed: paths, refused: [], summary };
  };
  api.orgSteps = async () => [
    { action: "recycle", count: 2, from: `${DOWNLOADS}\\a.mp4`, to: `${DOWNLOADS}\\a.mp4` },
    { action: "rename", count: 1, from: `${DOWNLOADS}\\old.txt`, to: `${DOWNLOADS}\\new.txt` },
  ];
  api.orgUndo = async (all: boolean) => {
    calls.undone.push(all);
    summary = { ...empty };
    return { restored: 1, failed: [], summary };
  };
  api.reveal = async () => {};
  api.onOrgProgress = async () => () => {};
  api.onOrgDone = async () => () => {};
  api.onFileDrop = async () => () => {};
}

const pick = (names: string[]) => {
  const [left] = document.querySelectorAll(".oitems");
  for (const [index, name] of names.entries()) fireEvent.click(left.querySelector(`[data-path$="\\\\${name}"]`)!, { ctrlKey: index > 0 });
};

describe("removing in the folder organizer", () => {
  it("asks with what goes and what stays, and removes only once a document is confirmed", async () => {
    const calls = { recycled: [], undone: [], listed: [] } as Parameters<typeof backendWith>[0];
    backendWith(calls);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    pick(["photos", "report.docx", "desktop.ini"]);
    fireEvent.keyDown(window, { key: "Delete" });
    await settle();
    const dialog = document.querySelector(".card.ask.removal")!;
    expect(dialog.querySelector("h2")!.textContent).toBe(t("reviewRemoval"));
    // The protected file is left out and said so, not listed as going.
    expect([...dialog.querySelectorAll(".planrow b[title]")].map((name) => name.textContent)).toEqual(["photos", "report.docx"]);
    expect(dialog.querySelector(".exclude")!.textContent).toContain("desktop.ini");
    const button = [...dialog.querySelectorAll<HTMLButtonElement>(".askbtns .btn.pri")][0];
    expect(button.disabled).toBe(true);
    // Escape and a press beside it close it; nothing went.
    fireEvent.keyDown(window, { key: "Escape" });
    await settle();
    expect(document.querySelector(".card.ask")).toBeNull();
    expect(calls.recycled).toEqual([]);

    fireEvent.keyDown(window, { key: "Delete" });
    await settle();
    fireEvent.click(document.querySelector(".card.ask .caution")!);
    await settle();
    const ready = document.querySelector<HTMLButtonElement>(".card.ask .askbtns .btn.pri")!;
    expect(ready.disabled).toBe(false);
    fireEvent.click(ready);
    await settle();
    expect(calls.recycled).toEqual([{ items: [`${DOWNLOADS}\\photos`, `${DOWNLOADS}\\report.docx`], confirmed: ["documents"] }]);
    expect(document.querySelector(".card.ask")).toBeNull();
    expect(document.querySelector(`.oitems [data-path$="report.docx"]`)).toBeNull();
    expect(document.querySelector(".orgbar .btn.tool i.num")!.textContent).toBe("1");
  });

  it("removes from the menu of an item, and does nothing for a locked one", async () => {
    const calls = { recycled: [], undone: [], listed: [] } as Parameters<typeof backendWith>[0];
    backendWith(calls);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left] = document.querySelectorAll(".oitems");
    fireEvent.contextMenu(left.querySelector('[data-path$="desktop.ini"]')!, { clientX: 10, clientY: 10 });
    await settle();
    const locked = [...document.querySelectorAll(".cmenu div")].find((one) => one.textContent?.startsWith(t("remove")))!;
    expect(locked.classList.contains("off") && locked.classList.contains("danger")).toBe(true);
    fireEvent.keyDown(window, { key: "Escape" });
    await settle();
    fireEvent.contextMenu(left.querySelector('[data-path$="a.mp4"]')!, { clientX: 10, clientY: 10 });
    await settle();
    const entry = [...document.querySelectorAll<HTMLElement>(".cmenu div")].find((one) => one.textContent?.startsWith(t("remove")))!;
    expect(entry.querySelector("kbd")!.textContent).toBe("Del");
    fireEvent.click(entry);
    await settle();
    fireEvent.click(document.querySelector(".card.ask .askbtns .btn.pri")!);
    await settle();
    expect(calls.recycled).toEqual([{ items: [`${DOWNLOADS}\\a.mp4`], confirmed: [] }]);
  });
});

describe("measuring before a removal", () => {
  it("drops the answer for entries the user stopped asking about", async () => {
    const calls = { recycled: [], undone: [], listed: [] } as Parameters<typeof backendWith>[0];
    backendWith(calls);
    const plan = api.orgRecyclePlan as (paths: string[]) => Promise<unknown[]>;
    const waiting: (() => void)[] = [];
    api.orgRecyclePlan = (paths: string[]) => new Promise((resolve) => waiting.push(() => void plan(paths).then(resolve)));
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    pick(["photos"]);
    fireEvent.keyDown(window, { key: "Delete" });
    await settle();
    fireEvent.keyDown(window, { key: "Escape" });
    await settle();
    pick(["a.mp4"]);
    fireEvent.keyDown(window, { key: "Delete" });
    await settle();
    // The answer about the folder comes last but one: it is not shown.
    waiting[0]();
    await settle();
    expect(document.querySelector(".card.ask .planrow")).toBeNull();
    waiting[1]();
    await settle();
    expect([...document.querySelectorAll(".card.ask .planrow b[title]")].map((name) => name.textContent)).toEqual(["a.mp4"]);
  });
});

describe("undoing from the tool bar", () => {
  it("undoes the last step at once, and asks with every step before undoing all", async () => {
    const calls = { recycled: [], undone: [], listed: [] } as Parameters<typeof backendWith>[0];
    backendWith(calls);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [undo, undoAll] = document.querySelectorAll<HTMLButtonElement>(".orgbar .btn.tool");
    expect(undo.disabled && undoAll.disabled).toBe(true);
    // The line of the session at the bottom is gone.
    expect(document.querySelector(".orgfoot")).toBeNull();
    pick(["a.mp4"]);
    fireEvent.keyDown(window, { key: "Delete" });
    await settle();
    fireEvent.click(document.querySelector(".card.ask .askbtns .btn.pri")!);
    await settle();
    expect(undo.disabled).toBe(false);
    fireEvent.click(undo);
    await settle();
    expect(calls.undone).toEqual([false]);

    // Once more, then all: the window lists what each step did.
    pick(["photos"]);
    fireEvent.keyDown(window, { key: "Delete" });
    await settle();
    fireEvent.click(document.querySelector(".card.ask .askbtns .btn.pri")!);
    await settle();
    fireEvent.click(document.querySelectorAll(".orgbar .btn.tool")[1]);
    await settle();
    const dialog = document.querySelector(".card.ask.wide")!;
    expect(dialog.querySelector("h2")!.textContent).toBe(t("undoAll"));
    const rows = [...dialog.querySelectorAll(".undorow")].map((row) => [...row.children].map((cell) => cell.textContent));
    expect(rows[0][0]).toBe(t("remove"));
    expect(rows[0][1]).toBe(`a.mp4 ${t("more")} 1`);
    expect(rows[1].slice(0, 3)).toEqual([t("renamed"), "old.txt", "new.txt"]);
    expect(calls.undone).toEqual([false]);
    fireEvent.click(dialog.querySelector(".askbtns .btn.pri")!);
    await settle();
    expect(calls.undone).toEqual([false, true]);
  });
});

describe("settings the organizer follows", () => {
  it("lists hidden files and hides extensions when the settings say so", async () => {
    const calls = { recycled: [], undone: [], listed: [] } as Parameters<typeof backendWith>[0];
    backendWith(calls);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    expect(document.querySelector('.oitems [data-path$=".memo.txt"]')).toBeNull();
    expect(calls.listed.every((call) => call.hidden === false)).toBe(true);
    act(() => setPref("orgHidden", "show"));
    await settle();
    const hidden = document.querySelector('.oitems [data-path$=".memo.txt"]')!;
    expect(hidden.classList.contains("hid")).toBe(true);
    act(() => setPref("orgExtensions", "hide"));
    await settle();
    expect(document.querySelector('.oitems [data-path$="a.mp4"] .nm')!.textContent).toBe("a");
    // A folder keeps its whole name.
    expect(document.querySelector('.oitems [data-path$="photos"] .nm')!.textContent).toBe("photos");
  });

  it("starts with one pane and the list view when the settings say so", async () => {
    setPref("orgPanes", "one");
    setPref("orgLayout", "list");
    backendWith({ recycled: [], undone: [], listed: [] });
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    expect(document.querySelectorAll(".opane").length).toBe(1);
    expect(document.querySelector(".oitems")!.classList.contains("list")).toBe(true);
  });
});

describe("the settings screen", () => {
  it("shows every group on one screen, moves to one from the list, and keeps each choice", async () => {
    api.about = async () => ({ version: "0.4.1", errors: false });
    const zooms: number[] = [];
    api.zoomSet = async (zoom: number) => void zooms.push(zoom);
    api.protectedList = async () => ({ readable: true, folders: [] });
    render(<Settings />);
    await settle();
    // Every group is there at once, in two columns.
    expect(document.querySelectorAll(".setcol").length).toBe(2);
    expect(document.querySelectorAll(".sgroup").length).toBe(6);
    expect(screen.getByText(t("language"))).toBeTruthy();
    expect(screen.getByText(t("hiddenFiles"))).toBeTruthy();
    expect(screen.getByText(t("mapColor"))).toBeTruthy();
    // The list on the left marks the group it moved to.
    fireEvent.click(screen.getByText(t("organize"), { selector: ".setnav span" }));
    expect(screen.getByText(t("organize"), { selector: ".setnav span" }).closest("a")?.classList.contains("on")).toBe(true);
    expect(document.querySelector('.sgroup[data-page="organize"]')?.classList.contains("flash")).toBe(true);
    const hidden = screen.getByText(t("hiddenFiles")).closest(".option") as HTMLElement;
    fireEvent.click(within(hidden).getByText(t("showValue")));
    expect(localStorage.getItem("playvas-clear.org-hidden")).toBe("show");
    fireEvent.click(screen.getByText("110%"));
    await settle();
    expect(zooms).toEqual([1.1]);
    expect(localStorage.getItem("playvas-clear.zoom")).toBe("1.1");
    // The built-in protection is one line until it is opened.
    expect(document.querySelectorAll(".sgroup .prow.fixed").length).toBe(0);
    fireEvent.click(screen.getByText(t("builtInProtection")));
    expect(document.querySelectorAll(".sgroup .prow.fixed").length).toBe(7);
  });

  it("puts every setting back after a confirmation, keeping the favorites", async () => {
    api.about = async () => ({ version: "0.4.1", errors: false });
    const zooms: number[] = [];
    api.zoomSet = async (zoom: number) => void zooms.push(zoom);
    const reload = vi.fn();
    vi.stubGlobal("location", { ...window.location, reload });
    localStorage.setItem("playvas-clear.org-hidden", "show");
    localStorage.setItem("playvas-clear.style", "graphite");
    localStorage.setItem("playvas-clear.favorites", '["C:\\\\Work"]');
    render(<Settings />);
    await settle();
    fireEvent.click(screen.getByText(t("reset"), { selector: ".option .btn" }));
    await settle();
    expect(localStorage.getItem("playvas-clear.org-hidden")).toBe("show");
    fireEvent.click(screen.getByText(t("reset"), { selector: ".askbtns .btn" }));
    await settle();
    expect(localStorage.getItem("playvas-clear.org-hidden")).toBeNull();
    expect(localStorage.getItem("playvas-clear.style")).toBeNull();
    expect(localStorage.getItem("playvas-clear.favorites")).toBe('["C:\\\\Work"]');
    expect(zooms).toEqual([0.9]);
    expect(reload).toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
