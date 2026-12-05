// Menus at the pointer on the screens that had none: removing only ever
// asks first, what may not be changed is greyed out, and each item does
// what the same button or key does.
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
/** The name of a menu item, without the keys shown beside it. */
const nameOf = (item: Element) => [...item.childNodes].filter((node) => node.nodeName !== "KBD").map((node) => node.textContent).join("");
const labels = () => [...document.querySelectorAll(".cmenu div")].map((item) => `${nameOf(item)}${item.classList.contains("off") ? " (off)" : ""}`);
const choose = async (label: string) => {
  const item = [...document.querySelectorAll<HTMLElement>(".cmenu div")].find((one) => nameOf(one) === label)!;
  fireEvent.click(item);
  await settle();
};
/** A press of the middle button. */
const middle = (element: Element) => element.dispatchEvent(new MouseEvent("auxclick", { bubbles: true, button: 1 }));
const menuOn = async (element: Element) => {
  fireEvent.contextMenu(element, { clientX: 10, clientY: 10 });
  await settle();
};

afterEach(() => {
  cleanup();
  localStorage.clear();
  guarded.length = 0;
  for (const key of Object.keys(api)) delete api[key];
});

const summary = { moves: 0, renames: 0, folders: 0, steps: 0 };
const item = (name: string, extra: Record<string, unknown> = {}) => ({ name, path: `C:\\Users\\u\\Downloads\\${name}`, dir: false, link: false, size: 10, modified: 0, kind: 0, locked: false, closed: false, ...extra });
const DOWNLOADS = "C:\\Users\\u\\Downloads";
const DOCUMENTS = "C:\\Users\\u\\Documents";
const SORT_LABELS = ["sortKind", "sortDate", "sortName", "sortSize"].map((key) => t(key as Parameters<typeof t>[0]));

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
  api.onFileDrop = async (handler: (event: unknown) => void) => {
    fileDrop = handler;
    return () => {};
  };
}
let progress: (event: unknown) => void = () => {};
let finish: (event: unknown) => void = () => {};
let fileDrop: (event: unknown) => void = () => {};

describe("the folder screen menu", () => {
  it("offers removal, greys out what a locked item may not do, and selects the item pointed at", async () => {
    organizeBackend([]);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left] = document.querySelectorAll(".oitems");
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    expect(labels()).toEqual([t("open"), t("reveal"), t("copyPath"), t("cut"), t("copy"), `${t("paste")} (off)`, t("rename"), t("remove"), t("protectFolder")]);
    expect(left.querySelector('[data-path$="a.mp4"]')!.classList.contains("on")).toBe(true);
    fireEvent.keyDown(window, { key: "Escape" });
    await settle();
    await menuOn(left.querySelector('[data-path$="desktop.ini"]')!);
    expect(labels()).toEqual([t("open"), t("reveal"), t("copyPath"), `${t("cut")} (off)`, `${t("copy")} (off)`, `${t("paste")} (off)`, `${t("rename")} (off)`, `${t("remove")} (off)`, `${t("protectFolder")} (off)`]);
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
    expect(labels()).toEqual([t("newFolder"), t("paste"), t("sort"), t("openInExplorer"), t("openInNewTab"), `${t("addFavorite")} (off)`, t("copyPath")]);
    expect(document.querySelector(".cmenu kbd")!.textContent).toBe("Ctrl+Shift+N");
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
    // While it runs, the tool bar shows how far it is, and undoing waits.
    expect(document.querySelector(".orgbar .carry")).toBeTruthy();
    await act(async () => progress({ done: 5, total: 10, index: 0, count: 1 }));
    expect(document.querySelector<HTMLElement>(".orgbar .carry .bar i")!.style.width).toBe("50%");
    await act(async () => finish({ copy: true, moved: [`${DOCUMENTS}\\a.mp4`], refused: [], cancelled: false, summary: { ...summary, copies: 1, steps: 1 } }));
    await settle();
    expect(document.querySelector(".orgbar .carry")).toBeNull();
    expect(document.querySelector(".orgbar .btn.tool i.num")!.textContent).toBe("1");
    await menuOn(right);
    expect(labels()).toEqual([t("newFolder"), t("paste"), t("sort"), t("openInExplorer"), t("openInNewTab"), `${t("addFavorite")} (off)`, t("copyPath")]);
    expect(document.querySelector(".cmenu kbd")!.textContent).toBe("Ctrl+Shift+N");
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

describe("favorites", () => {
  const OLD = "D:\\Kept";
  const favs = () => [...document.querySelectorAll(".tnode.fav")].map((node) => node.textContent);
  const favNode = (name: string) => [...document.querySelectorAll(".tnode.fav")].find((node) => node.textContent?.startsWith(name))!;

  it("start with the personal folders and the old quick move folders, take folders, keep their order, and move the selection with their keys", async () => {
    localStorage.clear();
    localStorage.setItem("playvas-clear.quick", JSON.stringify([OLD]));
    const moves: { items: string[]; to: string }[] = [];
    organizeBackend(moves);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    // The old quick move folders keep their keys.
    expect(favs()).toEqual(["Kept1", `${t("placeDownloads")}2`, `${t("placeDocuments")}3`]);
    expect(JSON.parse(localStorage.getItem("playvas-clear.favorites")!)).toEqual([OLD, DOWNLOADS, DOCUMENTS]);
    expect(localStorage.getItem("playvas-clear.quick")).toBeNull();

    const [left] = document.querySelectorAll(".oitems");
    // Only folders can be added.
    await menuOn(left.querySelector('[data-path$="a.mp4"]')!);
    expect(labels()).not.toContain(t("addFavorite"));
    fireEvent.keyDown(window, { key: "Escape" });
    await menuOn(left.querySelector('[data-path$="photos"]')!);
    await choose(t("addFavorite"));
    expect(favs()[3]).toBe("photos4");
    await menuOn(left.querySelector('[data-path$="photos"]')!);
    expect(labels()).toContain(`${t("addFavorite")} (off)`);
    fireEvent.keyDown(window, { key: "Escape" });

    fireEvent.click(left.querySelector('[data-path$="b.mp4"]')!);
    fireEvent.keyDown(window, { key: "5" });
    await settle();
    expect(moves).toEqual([]);
    fireEvent.keyDown(window, { key: "4" });
    await settle();
    expect(moves).toEqual([{ items: [`${DOWNLOADS}\\b.mp4`], to: `${DOWNLOADS}\\photos` }]);

    // Moved up a place, its key follows.
    const photos = () => [...document.querySelectorAll(".tnode.fav")].find((node) => node.textContent?.startsWith("photos"))!;
    await menuOn(photos());
    await choose(t("moveUp"));
    expect(favs()[2]).toBe("photos3");
    await menuOn(document.querySelector(".tnode.fav")!);
    expect(labels()).toContain(`${t("moveUp")} (off)`);
    expect(labels()).not.toContain(`${t("moveDown")} (off)`);
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.click(left.querySelector('[data-path$="a.mp4"]')!);
    fireEvent.keyDown(window, { key: "3" });
    await settle();
    expect(moves[1]).toEqual({ items: [`${DOWNLOADS}\\a.mp4`], to: `${DOWNLOADS}\\photos` });

    // With a menu open, a number key moves nothing.
    await menuOn(photos());
    fireEvent.keyDown(window, { key: "3" });
    await settle();
    expect(moves).toHaveLength(2);
    await choose(t("removeFavorite"));
    expect(favs()).toEqual(["Kept1", `${t("placeDownloads")}2`, `${t("placeDocuments")}3`]);
    // Taken out, the personal folders stay out after a restart.
    await menuOn(favNode(t("placeDownloads")));
    await choose(t("removeFavorite"));
    cleanup();
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    expect(favs()).toEqual(["Kept1", `${t("placeDocuments")}2`]);
  });

  it("opens the folder in File Explorer from the address bar and the menu of the empty part, and sorts from there", async () => {
    localStorage.clear();
    const opened: string[] = [];
    organizeBackend([]);
    api.orgOpenFolder = async (path: string) => void opened.push(path);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const [left, right] = document.querySelectorAll(".oitems");
    fireEvent.click(document.querySelectorAll<HTMLElement>(".obar .ext")[1]);
    await settle();
    expect(opened).toEqual([DOCUMENTS]);
    await menuOn(left);
    await choose(t("openInExplorer"));
    expect(opened).toEqual([DOCUMENTS, DOWNLOADS]);

    // The folder shown can be added from its empty part, once.
    await menuOn(right);
    await choose(t("addFavorite"));
    await menuOn(right);
    expect(labels()).toContain(`${t("addFavorite")} (off)`);
    fireEvent.keyDown(window, { key: "Escape" });

    await menuOn(left);
    await choose(t("sort"));
    expect(labels()).toEqual(SORT_LABELS);
    await choose(t("sortSize"));
    expect(document.querySelector(".cmenu")).toBeNull();
    expect(document.querySelector(".orgbar .seg .on")!.textContent).toBe(t("sortSize"));
  });
});

describe("tabs", () => {
  const tabsOf = (pane: number) => [...document.querySelectorAll(".opane")[pane].querySelectorAll(".otab")].map((tab) => `${tab.textContent}${tab.classList.contains("on") ? " *" : ""}`);
  const crumbOf = (pane: number) => document.querySelectorAll(".opane")[pane].querySelector<HTMLElement>(".otab.on")!.title;

  it("open, switch with their own trail, close, follow the keys, and are there again after a restart", async () => {
    organizeBackend([]);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    expect(tabsOf(0)).toEqual([`${t("placeDownloads")} *`]);
    // Into a folder, then the same folder in a new tab from the menu.
    const left = () => document.querySelectorAll(".oitems")[0];
    await menuOn(left().querySelector('[data-path$="photos"]')!);
    await choose(t("openInNewTab"));
    expect(tabsOf(0)).toEqual([t("placeDownloads"), "photos *"]);
    expect(document.querySelectorAll<HTMLButtonElement>(".obar .btn.icon")[0].disabled).toBe(true);
    // The first tab comes back with its own folder; a middle press on a folder opens one too.
    fireEvent.click(document.querySelectorAll(".otab")[0]);
    await settle();
    expect(crumbOf(0)).toBe(DOWNLOADS);
    act(() => void middle(left().querySelector('[data-path$="photos"]')!));
    await settle();
    expect(tabsOf(0)).toEqual([t("placeDownloads"), "photos", "photos *"]);
    // Ctrl+Tab goes round, Ctrl+W closes the tab in use, a middle press closes another.
    fireEvent.keyDown(window, { key: "Tab", ctrlKey: true });
    await settle();
    expect(tabsOf(0)).toEqual([`${t("placeDownloads")} *`, "photos", "photos"]);
    fireEvent.keyDown(window, { key: "Tab", ctrlKey: true, shiftKey: true });
    await settle();
    fireEvent.keyDown(window, { key: "w", ctrlKey: true });
    await settle();
    expect(tabsOf(0)).toEqual([t("placeDownloads"), "photos *"]);
    act(() => void middle(document.querySelectorAll(".otab")[0]));
    await settle();
    expect(tabsOf(0)).toEqual(["photos *"]);
    // The last tab stays; Ctrl+T opens the folder shown.
    fireEvent.keyDown(window, { key: "w", ctrlKey: true });
    fireEvent.keyDown(window, { key: "t", ctrlKey: true });
    await settle();
    expect(tabsOf(0)).toEqual(["photos", "photos *"]);
    fireEvent.click(document.querySelectorAll(".otab")[0]);
    await settle();

    cleanup();
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    expect(tabsOf(0)).toEqual(["photos *", "photos"]);
    expect(tabsOf(1)).toEqual([`${t("placeDocuments")} *`]);
  });

  it("stop at ten in a pane, and a tab whose folder is gone opens nothing else", async () => {
    organizeBackend([]);
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    for (let n = 0; n < 12; n += 1) fireEvent.click(document.querySelector(".opane .tadd")!);
    await settle();
    expect(tabsOf(0)).toHaveLength(10);
    expect((document.querySelector(".opane .tadd") as HTMLButtonElement).disabled).toBe(true);
    cleanup();

    localStorage.setItem("playvas-clear.tabs", JSON.stringify([{ paths: ["C:\\gone", DOWNLOADS, "C:\\gone2"], at: 0 }, { paths: [DOCUMENTS], at: 0 }]));
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    // The folder that is gone falls back to the usual one.
    expect(crumbOf(0)).toBe(DOWNLOADS);
    expect(document.querySelectorAll(".oitems")[0].querySelector('[data-path$="a.mp4"]')).not.toBeNull();
    // Pressing the tab of a folder that is gone leaves both tabs as they were.
    fireEvent.click(document.querySelectorAll(".otab")[2]);
    await settle();
    expect(document.querySelectorAll(".otab")[0].classList.contains("on")).toBe(true);
    expect([...document.querySelectorAll<HTMLElement>(".opane")[0].querySelectorAll<HTMLElement>(".otab")].map((tab) => tab.title)).toEqual([DOWNLOADS, DOWNLOADS, "C:\\gone2"]);
  });
});

describe("dragging in from File Explorer", () => {
  it("moves what comes from the same drive after asking, copies what comes from another, and ignores what lands nowhere", async () => {
    const moves: { items: string[]; to: string }[] = [];
    const carried: { items: string[]; to: string; copy: boolean }[] = [];
    organizeBackend(moves);
    api.orgCarry = async (items: string[], to: string, copy: boolean) => void carried.push({ items, to, copy });
    render(<Organize visible backRef={{ current: null }} />);
    await settle();
    const right = document.querySelectorAll<HTMLElement>(".oitems")[1];
    // jsdom lays nothing out: every point is over the right pane.
    let under: Element | null = right;
    document.elementFromPoint = () => under;

    const near = "C:\\Elsewhere\\note.txt";
    const far = "E:\\Camera\\clip.mp4";
    await act(async () => fileDrop({ type: "over", x: 5, y: 5, paths: [near, far] }));
    expect(right.classList.contains("drop")).toBe(true);
    expect(document.querySelector(".dragchip")!.textContent).toContain(t("copy"));
    await act(async () => fileDrop({ type: "drop", x: 5, y: 5, paths: [near, far] }));
    await settle();
    expect(document.querySelector(".dragchip")).toBeNull();
    expect(carried).toEqual([{ items: [far], to: DOCUMENTS, copy: true }]);
    // Whether the entry is a folder cannot be told, so the move is asked first.
    expect(moves).toEqual([]);
    fireEvent.click(document.querySelector(".ask .btn.pri")!);
    await settle();
    expect(moves).toEqual([{ items: [near], to: DOCUMENTS }]);

    // While the copy goes on, nothing else is taken in.
    await act(async () => fileDrop({ type: "drop", x: 5, y: 5, paths: [`${DOWNLOADS}\\a.mp4`] }));
    await settle();
    expect(moves).toHaveLength(1);
    await act(async () => finish({ copy: true, moved: [], refused: [], cancelled: false, summary }));
    await settle();
    // From two folders, one not known: asked first.
    await act(async () => fileDrop({ type: "drop", x: 5, y: 5, paths: [`${DOWNLOADS}\\a.mp4`, "C:\\Other\\photos"] }));
    await settle();
    expect(document.querySelector(".ask")).not.toBeNull();
    fireEvent.click(document.querySelector(".ask .btn")!);
    await settle();
    // A file of the folder shown, known to be a file, moves at once; a drop on nothing does nothing.
    await act(async () => fileDrop({ type: "drop", x: 5, y: 5, paths: [`${DOWNLOADS}\\a.mp4`] }));
    await settle();
    expect(moves[1]).toEqual({ items: [`${DOWNLOADS}\\a.mp4`], to: DOCUMENTS });
    under = null;
    await act(async () => fileDrop({ type: "over", x: 5, y: 5, paths: [near] }));
    await act(async () => fileDrop({ type: "leave" }));
    expect(document.querySelector(".dragchip")).toBeNull();
    await act(async () => fileDrop({ type: "drop", x: 5, y: 5, paths: [near] }));
    await settle();
    expect(moves).toHaveLength(2);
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
