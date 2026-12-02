// Keeping the copies of a preferred folder: the others are checked, except
// what needs a separate confirmation, what is protected, and groups that
// have no copy in that folder.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false, PROTECTED_CHANGED: "protected-changed", protectFolder: async () => null }));

import { Dupes } from "../views/Dupes";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
const nothing = () => {};

afterEach(() => {
  cleanup();
  for (const key of Object.keys(api)) delete api[key];
});

const file = (name: string, folder: string, marks: Partial<{ protected: boolean; synced: boolean; document: boolean }> = {}) => ({
  drive: "C:\\",
  id: name.length,
  name,
  path: `${folder}\\${name}`,
  folder,
  size: 10,
  modified: 1_700_000_000,
  kind: 0,
  protected: false,
  user_protected: false,
  synced: false,
  document: false,
  ...marks,
});

describe("keeping the copies of a preferred folder", () => {
  it("checks the other copies, but nothing in groups without a copy there", async () => {
    const groups = [
      { size: 10, reclaimable: 20, kind: 0, files: [file("a1.mp4", "D:\\백업\\2025"), file("a2.mp4", "C:\\Users\\me\\Downloads"), file("a3.mp4", "C:\\Users\\me\\AppData", { protected: true })] },
      { size: 10, reclaimable: 20, kind: 0, files: [file("b1.mp4", "C:\\Users\\me\\Videos"), file("b2.mp4", "D:\\백업\\2025\\영상"), file("b3.mp4", "C:\\Users\\me\\OneDrive", { synced: true })] },
      { size: 10, reclaimable: 10, kind: 0, files: [file("c1.mp4", "C:\\one"), file("c2.mp4", "C:\\two")] },
      { size: 10, reclaimable: 10, kind: 0, files: [file("d1.mp4", "C:"), file("d2.mp4", "C:\\four"), file("d3.mp4", "C:\\three")] },
    ];
    api.drives = async () => [];
    api.results = async () => [];
    api.dupesResult = async () => ({ generation: 1, revision: 0, finished_at: 1, seconds: 1, total_groups: 4, skipped: 0, reclaimable: 50, groups });
    api.onDupesProgress = async () => nothing;
    api.onDupesDone = async () => nothing;
    render(<Dupes visible onScan={nothing} onStatus={nothing} onReclaimable={nothing} onShowInMap={nothing} />);
    await settle();
    fireEvent.click(screen.getByText(t("keepFolder")));
    // The folder holding a copy of most groups, its subfolders included, comes first.
    const offered = [...document.querySelectorAll(".cmenu > *")].map((element) => element.textContent ?? "");
    expect(offered[0]).toBe("D:\\백업\\2025 · 2");
    expect(offered.some((label) => label.startsWith("C:\\ "))).toBe(false);
    fireEvent.click(screen.getByText("D:\\백업\\2025 · 2"));
    await settle();
    const checked = [...document.querySelectorAll(".lrow.pick.on")].map((row) => row.querySelector(".nm, b, span")?.textContent ?? row.textContent ?? "");
    expect(checked.join(" ")).toContain("a2.mp4");
    expect(checked.join(" ")).toContain("b1.mp4");
    expect(checked).toHaveLength(2);
    expect(document.querySelector(".btn.keepdir")?.textContent).toBe("D:\\백업\\2025");
  });
});
