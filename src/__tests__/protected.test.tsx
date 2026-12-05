// The folders the user protects: what the settings show, and what a list
// does when a folder becomes protected after it was made.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({
  backend: Promise.resolve(api),
  insideApp: false,
  PROTECTED_CHANGED: "protected-changed",
  protectFolder: async (path: string) => {
    const found = await (api.protectedAdd as (path: string) => Promise<unknown>)(path);
    window.dispatchEvent(new Event("protected-changed"));
    return found;
  },
}));

import { Dupes } from "../views/Dupes";
import { Large } from "../views/Large";
import { Settings } from "../views/Settings";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
const nothing = () => {};

afterEach(() => {
  cleanup();
  for (const key of Object.keys(api)) delete api[key];
});

describe("the settings", () => {
  it("list the folders and mark the ones not connected", async () => {
    api.about = async () => ({ version: "0.2.0", errors: false });
    api.protectedList = async () => ({ readable: true, folders: [{ path: "D:\\가족사진", present: true }, { path: "F:\\백업", present: false }] });
    render(<Settings />);
    fireEvent.click(screen.getByText(t("setProtection"), { selector: ".setnav span" }));
    await settle();
    expect(screen.getByText("D:\\가족사진")).toBeTruthy();
    expect(screen.getAllByText(t("notConnected")).length).toBe(1);
  });

  it("do not offer to change a list that cannot be read", async () => {
    api.about = async () => ({ version: "0.2.0", errors: false });
    api.protectedList = async () => ({ readable: false, folders: [] });
    render(<Settings />);
    fireEvent.click(screen.getByText(t("setProtection"), { selector: ".setnav span" }));
    await settle();
    expect(screen.getByText(t("cannotRead"))).toBeTruthy();
    expect((screen.getByText(t("addFolder")).closest("button") as HTMLButtonElement).disabled).toBe(true);
  });

  it("add the folder chosen in the dialog, and nothing when it is closed", async () => {
    api.about = async () => ({ version: "0.2.0", errors: false });
    let folders: { path: string; present: boolean }[] = [];
    api.protectedList = async () => ({ readable: true, folders });
    const added: string[] = [];
    api.protectedAdd = async (path: string) => {
      added.push(path);
      folders = [...folders, { path, present: true }];
      return { readable: true, folders };
    };
    let chosen: string | null = null;
    api.protectedPick = async () => chosen;
    render(<Settings />);
    fireEvent.click(screen.getByText(t("setProtection"), { selector: ".setnav span" }));
    await settle();
    fireEvent.click(screen.getByText(t("addFolder")));
    await settle();
    expect(added).toEqual([]);
    chosen = "D:\\작업";
    fireEvent.click(screen.getByText(t("addFolder")));
    await settle();
    expect(added).toEqual(["D:\\작업"]);
    expect(screen.getByText("D:\\작업")).toBeTruthy();
  });

  it("say that a folder is protected already", async () => {
    api.about = async () => ({ version: "0.2.0", errors: false });
    api.protectedList = async () => ({ readable: true, folders: [{ path: "D:\\작업", present: true }] });
    api.protectedPick = async () => "D:\\작업";
    api.protectedAdd = async () => Promise.reject("listed");
    render(<Settings />);
    fireEvent.click(screen.getByText(t("setProtection"), { selector: ".setnav span" }));
    await settle();
    fireEvent.click(screen.getByText(t("addFolder")));
    await settle();
    expect(screen.getByText(t("alreadyProtected"))).toBeTruthy();
  });
});

describe("the large files", () => {
  const file = (id: number, folder: string, guarded = false) => ({
    drive: "C:\\",
    id,
    name: `f${id}.mp4`,
    path: `${folder}\\f${id}.mp4`,
    folder,
    size: 1000 - id,
    modified: 1_700_000_000,
    kind: 0,
    protected: guarded,
    user_protected: guarded,
    synced: false,
    document: false,
  });

  it("stop selecting files of a folder that became protected, and keep the others", async () => {
    let keep = false;
    api.largeFiles = async () => [file(1, "D:\\가족"), file(2, "D:\\다른", false), file(3, "D:\\가족")].map((one) => (keep && one.folder === "D:\\가족" ? { ...one, protected: true, user_protected: true } : one));
    api.filesProtected = async (paths: string[]) => paths.map((path) => [keep && path.startsWith("D:\\가족\\"), keep && path.startsWith("D:\\가족\\")]);
    api.protectedAdd = async () => {
      keep = true;
      return { readable: true, folders: [] };
    };
    render(<Large drive="C:\\" scanId={1} within={0} onStatus={nothing} onShowInMap={nothing} />);
    await settle();
    // Show protected files too, so that the marks can be seen.
    const alls = screen.getAllByText(t("all"));
    fireEvent.click(alls[alls.length - 1]);
    await settle();
    for (const name of ["f1.mp4", "f2.mp4", "f3.mp4"]) fireEvent.click(screen.getByText(name));
    expect(document.querySelectorAll(".lrow.pick.on").length).toBe(3);
    fireEvent.contextMenu(screen.getByText("f1.mp4"));
    fireEvent.click(screen.getByText(t("protectFolder")));
    await settle();
    expect(document.querySelectorAll(".lrow.pick.on").length).toBe(1);
    expect(screen.getByText("f2.mp4").closest(".lrow")?.classList.contains("on")).toBe(true);
    expect(screen.getAllByText(t("lockProtected")).length).toBe(2);
  });
});

describe("the duplicates", () => {
  it("stop selecting copies in a folder that became protected, without forgetting the rest", async () => {
    let keep = false;
    const copy = (id: number, folder: string) => ({ drive: "C:\\", id, name: `c${id}.mp4`, path: `${folder}\\c${id}.mp4`, folder, size: 10, modified: 1_700_000_000 + id, kind: 0, protected: false, user_protected: false, synced: false, document: false });
    const groups = [
      { size: 10, reclaimable: 20, kind: 0, files: [copy(1, "D:\\원본"), copy(2, "D:\\가족"), copy(3, "D:\\다른")] },
    ];
    api.drives = async () => [{ root: "C:\\", label: "", file_system: "NTFS", total_bytes: 100, free_bytes: 50, kind: "fixed" }];
    api.results = async () => [];
    api.dupesResult = async () => ({ generation: 1, revision: 0, finished_at: 1, seconds: 1, total_groups: 1, skipped: 0, reclaimable: 20, groups });
    api.onDupesProgress = async () => nothing;
    api.onDupesDone = async () => nothing;
    api.filesProtected = async (paths: string[]) => paths.map((path) => [keep && path.startsWith("D:\\가족\\"), keep && path.startsWith("D:\\가족\\")]);
    api.protectedAdd = async () => {
      keep = true;
      return { readable: true, folders: [] };
    };
    render(<Dupes visible onScan={nothing} onStatus={nothing} onReclaimable={nothing} onShowInMap={nothing} />);
    await settle();
    fireEvent.click(screen.getByText("c2.mp4"));
    fireEvent.click(screen.getByText("c3.mp4"));
    expect(document.querySelectorAll(".lrow.dupe.on").length).toBe(2);
    fireEvent.contextMenu(screen.getByText("c2.mp4"));
    fireEvent.click(screen.getByText(t("protectFolder")));
    await settle();
    expect(document.querySelectorAll(".lrow.dupe.on").length).toBe(1);
    expect(screen.getByText("c3.mp4").closest(".lrow")?.classList.contains("on")).toBe(true);
    expect(screen.getByText(t("lockProtected"))).toBeTruthy();
    // A copy that became protected cannot be selected again.
    fireEvent.click(screen.getByText("c2.mp4"));
    expect(screen.getByText("c2.mp4").closest(".lrow")?.classList.contains("on")).toBe(false);
  });
});
