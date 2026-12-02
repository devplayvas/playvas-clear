// The history: every kind of change in one list, and taking back only what
// was checked and can be taken back.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false }));

import { History } from "../views/History";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));

afterEach(() => {
  cleanup();
  for (const key of Object.keys(api)) delete api[key];
});

const base = { cancelled: false, removed_files: 0, removed_bytes: 0, items: [] };
const recycled = (bytes: number) => ({ rule: "large", name_ko: "", name_en: "", method: "recycle", removed_files: 2, removed_bytes: bytes, missing: 0, changed: 0, refused: 0, failed: 0, skipped_running: false, messages: [], paths: ["D:\\a.mp4", "D:\\b.mp4"] });
const deleted = (bytes: number) => ({ ...recycled(bytes), rule: "temp", method: "delete", paths: [] });

describe("the history", () => {
  it("shows removals and changes, and counts space freed apart from the Recycle Bin", async () => {
    api.history = async () => ({
      damaged: 0,
      entries: [
        { ...base, id: "a", source: "large", finished_at: 3, removed_files: 2, removed_bytes: 100, items: [recycled(100)], revert: { open: 2, restored: 0, given_up: 0 } },
        { ...base, id: "b", source: "cleanup", finished_at: 2, removed_files: 2, removed_bytes: 40, items: [deleted(40)] },
        { ...base, id: "c", source: "startup", finished_at: 1, names: ["Steam", "Discord"], revert: { open: 0, restored: 2, given_up: 0 } },
        { ...base, id: "d", source: "organize", finished_at: 0, moves: 3, folders: 1, revert: { open: 4, restored: 0, given_up: 0 } },
      ],
    });
    render(<History />);
    await settle();
    expect(screen.getByText(`Steam ${t("andMore")} 1`)).toBeTruthy();
    expect(screen.getByText(`${t("moved")} 3 · ${t("newFolder")} 1`)).toBeTruthy();
    expect(screen.getByText(t("methodDelete"))).toBeTruthy();
    // Taken back already: no button, a mark instead.
    expect(screen.getAllByText(t("revert")).length).toBe(2);
    const usage = document.querySelector(".usage")?.textContent ?? "";
    expect(usage).toContain(`${t("freed")}40 B`);
    expect(usage).toContain(`${t("methodRecycle")}100 B`);
    fireEvent.click(screen.getByText(new RegExp(`^${t("settings")}`)));
    expect(document.querySelectorAll(".lrow.hist").length).toBe(1);
  });

  it("takes back only the checked steps that are ready, then reads the history again", async () => {
    let reads = 0;
    let sent: number[] = [];
    api.history = async () => {
      reads += 1;
      return { damaged: 0, entries: [{ ...base, id: "a", source: "large", finished_at: 3, removed_files: 3, removed_bytes: 30, items: [recycled(30)], revert: { open: 3, restored: 0, given_up: 0 } }] };
    };
    api.revertPlan = async () => [
      { index: 0, kind: "recycled", name: "one.mp4", place: "D:\\", bytes: 10, status: "ready" },
      { index: 1, kind: "recycled", name: "two.mp4", place: "D:\\", bytes: 10, status: "ready" },
      { index: 2, kind: "recycled", name: "gone.mp4", place: "D:\\", bytes: 10, status: "gone" },
      { index: 3, kind: "recycled", name: "taken.mp4", place: "D:\\", bytes: 10, status: "occupied" },
    ];
    api.revertRun = async (_id: string, picked: number[]) => {
      sent = picked;
      return { restored: 1, not: [] };
    };
    render(<History />);
    await settle();
    fireEvent.click(screen.getByText(t("revert")));
    await settle();
    expect(screen.getByText(t("stNotInBin"))).toBeTruthy();
    expect(screen.getByText(t("stOccupied"))).toBeTruthy();
    // What is not ready cannot be checked.
    fireEvent.click(screen.getByText("gone.mp4"));
    fireEvent.click(screen.getByText("two.mp4"));
    fireEvent.click(screen.getByText(t("revertCount").replace("{n}", "1")));
    await settle();
    expect(sent).toEqual([0]);
    expect(screen.getByText(t("revertDone"))).toBeTruthy();
    fireEvent.click(screen.getByText(t("close")));
    await settle();
    expect(reads).toBe(2);
  });

  it("does nothing when cancelled", async () => {
    let ran = false;
    api.history = async () => ({ damaged: 0, entries: [{ ...base, id: "t", source: "tune", finished_at: 1, names: ["powerPlan"], revert: { open: 1, restored: 0, given_up: 0 } }] });
    api.revertPlan = async () => [{ index: 0, kind: "tune", name: "powerPlan", place: "", bytes: null, status: "ready" }];
    api.revertRun = async () => {
      ran = true;
      return { restored: 1, not: [] };
    };
    render(<History />);
    await settle();
    expect(screen.getByText(t("powerPlan"))).toBeTruthy();
    fireEvent.click(screen.getByText(t("revert")));
    await settle();
    fireEvent.click(screen.getByText(t("cancel")));
    await settle();
    expect(ran).toBe(false);
    expect(document.querySelector(".veil")).toBeNull();
  });
});
