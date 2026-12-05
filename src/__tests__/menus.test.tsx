// Menus at the pointer on the screens that had none: nothing on them
// removes, what may not be changed is greyed out, and each item does what
// the same button or key does.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
const guarded = vi.hoisted(() => [] as string[]);
vi.mock("../api", () => ({
  backend: Promise.resolve(api),
  insideApp: false,
  protectFolder: async (path: string) => {
    guarded.push(path);
    return { folders: [path] };
  },
  PROTECTED_CHANGED: "playvas-clear-protected",
}));

import { History } from "../views/History";
import { Organize } from "../views/Organize";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
const labels = () => [...document.querySelectorAll(".cmenu div")].map((item) => `${item.textContent}${item.classList.contains("off") ? " (off)" : ""}`);
const choose = async (label: string) => {
  const item = [...document.querySelectorAll<HTMLElement>(".cmenu div")].find((one) => one.textContent === label)!;
  fireEvent.click(item);
  await settle();
};
const menuOn = async (element: Element) => {
  fireEvent.contextMenu(element, { clientX: 10, clientY: 10 });
  await settle();
};

afterEach(() => {
  cleanup();
  guarded.length = 0;
  for (const key of Object.keys(api)) delete api[key];
});

const summary = { moves: 0, renames: 0, folders: 0, steps: 0 };
const item = (name: string, extra: Record<string, unknown> = {}) => ({ name, path: `C:\\Users\\u\\Downloads\\${name}`, dir: false, link: false, size: 10, modified: 0, kind: 0, locked: false, closed: false, ...extra });
const DOWNLOADS = "C:\\Users\\u\\Downloads";
const DOCUMENTS = "C:\\Users\\u\\Documents";

function organizeBackend(moves: { items: string[]; to: string }[]) {
  const folders: Record<string, ReturnType<typeof item>[]> = {
    [DOWNLOADS]: [item("photos", { dir: true }), item("a.mp4"), item("b.mp4"), item("desktop.ini", { locked: true })],
    [DOCUMENTS]: [],
    [`${DOWNLOADS}\\photos`]: [],
  };
  api.orgPlaces = async () => [
    { key: "downloads", path: DOWNLOADS, label: "" },
    { key: "documents", path: DOCUMENTS, label: "" },
  ];
  api.orgSummary = async () => summary;
  api.orgList = async (path: string) => {
    if (!(path in folders)) throw "missing";
    return { path, parent: "C:\\Users\\u", crumbs: [], closed: false, items: folders[path] };
  };
  api.orgMove = async (items: string[], to: string) => {
    moves.push({ items, to });
    return { moved: items, conflicts: [], refused: [], step: 1, summary };
  };
  api.reveal = async () => {};
  api.onOrgProgress = async (handler: (event: unknown) => void) => {
    progress = handler;
    return () => {};
  };
  api.onOrgDone = async (handler: (event: unknown) => void) => {
    finish = handler;
    return () => {};
  };
}
let progress: (event: unknown) => void = () => {};
let finish: (event: unknown) => void = () => {};

describe("the folder screen menu", () => {
  it("offers no removal, greys out what a locked item may not do, and selects the item pointed at", async () => {
    organizeBackend([]);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left] = document.querySelectorAll(".oitems");
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    expect(labels()).toEqual([t("open"), t("reveal"), t("copyPath"), t("cut"), t("copy"), `${t("paste")} (off)`, t("rename"), t("protectFolder")]);
    expect(left.querySelector('[data-path$="a.mp4"]')!.classList.contains("on")).toBe(true);
    fireEvent.keyDown(window, { key: "Escape" });
    await settle();
    await menuOn(left.querySelector('[data-path$="desktop.ini"]')!);
    expect(labels()).toEqual([t("open"), t("reveal"), t("copyPath"), `${t("cut")} (off)`, `${t("copy")} (off)`, `${t("paste")} (off)`, `${t("rename")} (off)`, `${t("protectFolder")} (off)`]);
  });

  it("cuts with the menu and pastes into the folder pointed at, or into the empty part of a pane", async () => {
    const moves: { items: string[]; to: string }[] = [];
    organizeBackend(moves);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left, right] = document.querySelectorAll(".oitems");
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    await choose(t("cut"));
    await menuOn(left.querySelector('[data-path$="photos"]')!);
    await choose(t("paste"));
    expect(moves).toEqual([{ items: [`${DOWNLOADS}\\a.mp4`], to: `${DOWNLOADS}\\photos` }]);

    await menuOn(left.querySelector('[data-path$="b.mp4"]')!);
    await choose(t("cut"));
    await menuOn(right);
    expect(labels()).toEqual([t("paste"), t("newFolder")]);
    await choose(t("paste"));
    expect(moves[1]).toEqual({ items: [`${DOWNLOADS}\\b.mp4`], to: DOCUMENTS });
  });

  it("protects the folder pointed at, or the folder a file is in", async () => {
    organizeBackend([]);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left] = document.querySelectorAll(".oitems");
    await menuOn(left.querySelector('[data-path$="photos"]')!);
    await choose(t("protectFolder"));
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    await choose(t("protectFolder"));
    expect(guarded).toEqual([`${DOWNLOADS}\\photos`, DOWNLOADS]);
  });

  it("shows a folder asked for by another screen, even before the first visit has finished", async () => {
    organizeBackend([]);
    const openRef: { current: ((folder: string, pick: string | null) => void) | null } = { current: null };
    const { rerender } = render(<Organize visible={false} backRef={{ current: null }} openRef={openRef} />);
    openRef.current!(DOWNLOADS, `${DOWNLOADS}\\b.mp4`);
    rerender(<Organize visible backRef={{ current: null }} openRef={openRef} />);
    await settle();
    await settle();
    const active = document.querySelector(".opane.on")!;
    expect(active.querySelector(".oitems")!.getAttribute("data-drop")).toBe(DOWNLOADS);
    expect([...active.querySelectorAll(".oit.on")].map((one) => one.getAttribute("data-path"))).toEqual([`${DOWNLOADS}\\b.mp4`]);
    // Later requests go straight to the pane in use.
    openRef.current!(DOCUMENTS, null);
    await settle();
    expect(document.querySelector(".opane.on .oitems")!.getAttribute("data-drop")).toBe(DOCUMENTS);
  });
});

describe("copying and moving to another drive", () => {
  it("pastes a copy with the copy command, and keeps what was copied for another paste", async () => {
    organizeBackend([]);
    const carried: { items: string[]; to: string; copy: boolean }[] = [];
    api.orgCarry = async (items: string[], to: string, copy: boolean) => void carried.push({ items, to, copy });
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left, right] = document.querySelectorAll(".oitems");
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    await choose(t("copy"));
    // A copy leaves the original as it is: not dimmed as cut.
    expect(left.querySelector('[data-path$="a.mp4"]')!.classList.contains("cut")).toBe(false);
    await menuOn(right);
    await choose(t("paste"));
    expect(carried).toEqual([{ items: [`${DOWNLOADS}\\a.mp4`], to: DOCUMENTS, copy: true }]);
    // While it runs, the bar replaces the line of the session, and nothing else is pasted.
    expect(document.querySelector(".orgfoot.carry")).toBeTruthy();
    await act(async () => progress({ done: 5, total: 10, index: 0, count: 1 }));
    expect(document.querySelector<HTMLElement>(".orgfoot.carry .bar i")!.style.width).toBe("50%");
    await act(async () => finish({ copy: true, moved: [`${DOCUMENTS}\\a.mp4`], refused: [], cancelled: false, summary: { ...summary, copies: 1, steps: 1 } }));
    await settle();
    expect(document.querySelector(".orgfoot.carry")).toBeNull();
    expect(document.querySelector(".orgfoot")!.textContent).toContain(`${t("copied")} 1`);
    await menuOn(right);
    expect(labels()).toEqual([t("paste"), t("newFolder")]);
  });

  it("asks before moving to another drive, shows the originals going to the Recycle Bin, and refuses without space", async () => {
    const moves: { items: string[]; to: string }[] = [];
    organizeBackend(moves);
    const carried: { items: string[]; to: string; copy: boolean }[] = [];
    api.orgCarry = async (items: string[], to: string, copy: boolean) => void carried.push({ items, to, copy });
    let free = 10;
    api.orgMeasure = async (items: string[]) => ({ files: 1, folders: 0, bytes: items[0].endsWith("a.mp4") ? 6 : 3, free });
    const pane = (path: string) => async () => ({ path, parent: null, crumbs: [], closed: false, items: [] });
    const list = api.orgList as (path: string) => Promise<unknown>;
    api.orgList = async (path: string) => (path === "D:\\Videos" ? pane(path)() : list(path));
    api.orgPlaces = async () => [
      { key: "downloads", path: DOWNLOADS, label: "" },
      { key: "documents", path: "D:\\Videos", label: "" },
    ];
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left, right] = document.querySelectorAll(".oitems");
    fireEvent.click(left.querySelector('[data-path$="a.mp4"]')!);
    fireEvent.click(left.querySelector('[data-path$="b.mp4"]')!, { ctrlKey: true });
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    await choose(t("cut"));
    await menuOn(right);
    await choose(t("paste"));
    expect(moves).toEqual([]);
    expect(screen.getByText(t("transferTitle"))).toBeTruthy();
    expect(screen.getAllByText(t("methodRecycle")).length).toBe(2);
    fireEvent.click(screen.getByText(t("moveCount").replace("{n}", "2")));
    await settle();
    expect(carried).toEqual([{ items: [`${DOWNLOADS}\\a.mp4`, `${DOWNLOADS}\\b.mp4`], to: "D:\\Videos", copy: false }]);
    await act(async () => finish({ copy: false, moved: [], refused: [], cancelled: true, summary }));
    await settle();

    // Not enough space where they would go: the move cannot be started.
    free = 5;
    fireEvent.click(left.querySelector('[data-path$="a.mp4"]')!);
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    await choose(t("cut"));
    await menuOn(right);
    await choose(t("paste"));
    expect((screen.getByText(t("moveCount").replace("{n}", "1")) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("quick move", () => {
  it("adds a folder with the menu, keeps it, and moves the selection there with its key", async () => {
    localStorage.clear();
    const moves: { items: string[]; to: string }[] = [];
    organizeBackend(moves);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left] = document.querySelectorAll(".oitems");
    // Only folders can be added.
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    expect(labels()).not.toContain(t("addQuick"));
    fireEvent.keyDown(window, { key: "Escape" });
    await menuOn(left.querySelector('[data-path$="photos"]')!);
    await choose(t("addQuick"));
    expect(JSON.parse(localStorage.getItem("playvas-clear.quick")!)).toEqual([`${DOWNLOADS}\\photos`]);
    expect(document.querySelector(".tnode.quick")!.textContent).toBe(`1${DOWNLOADS}\\photos`);
    await menuOn(left.querySelector('[data-path$="photos"]')!);
    expect(labels()).toContain(`${t("addQuick")} (off)`);
    fireEvent.keyDown(window, { key: "Escape" });

    fireEvent.click(left.querySelector('[data-path$="b.mp4"]')!);
    fireEvent.keyDown(window, { key: "2" });
    await settle();
    expect(moves).toEqual([]);
    fireEvent.keyDown(window, { key: "1" });
    await settle();
    expect(moves).toEqual([{ items: [`${DOWNLOADS}\\b.mp4`], to: `${DOWNLOADS}\\photos` }]);

    await menuOn(document.querySelector(".tnode.quick")!);
    await choose(t("removeQuick"));
    expect(document.querySelector(".tnode.quick")).toBeNull();
    expect(localStorage.getItem("playvas-clear.quick")).toBe("[]");
  });
});

describe("the history menu", () => {
  const base = { cancelled: false, removed_files: 0, removed_bytes: 0, items: [] };
  const moved = { ...base, id: "m", source: "organize", finished_at: 2, moves: 1, folders: 0, revert: { open: 1, restored: 0, given_up: 0 }, items: [{ rule: "organize", name_ko: "", name_en: "", method: "recycle", removed_files: 0, removed_bytes: 0, missing: 0, changed: 0, refused: 0, failed: 0, skipped_running: false, messages: [], paths: ["D:\\gone\\a.mp4"] }] };
  const done = { ...base, id: "s", source: "startup", finished_at: 1, names: ["Steam"], revert: { open: 0, restored: 1, given_up: 0 } };

  it("takes back, opens the place of what changed, and opens the list of files", async () => {
    const revealed: string[] = [];
    api.history = async () => ({ damaged: 0, entries: [moved, done] });
    // The file is no longer there; its folder is.
    api.reveal = async (path: string) => {
      revealed.push(path);
      if (path.endsWith(".mp4")) throw "missing";
    };
    api.revertPlan = async () => [];
    render(<History />);
    await settle();
    const [first, second] = document.querySelectorAll(".lrow.hist");
    await menuOn(second);
    expect(labels()).toEqual([`${t("revert")} (off)`, `${t("openPlace")} (off)`, t("fileList")]);
    fireEvent.keyDown(window, { key: "Escape" });
    await menuOn(first);
    expect(labels()).toEqual([t("revert"), t("openPlace"), t("fileList")]);
    await choose(t("openPlace"));
    expect(revealed).toEqual(["D:\\gone\\a.mp4", "D:\\gone"]);
    await menuOn(first);
    await choose(t("fileList"));
    expect(screen.getByText("D:\\gone\\a.mp4")).toBeTruthy();
    await menuOn(first);
    await choose(t("revert"));
    expect(screen.getByText(t("revertConfirm"))).toBeTruthy();
  });
});
