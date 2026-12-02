// A failure must look like a failure: never like an empty list, and never
// like work that is still going on.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false, PROTECTED_CHANGED: "protected-changed", protectFolder: async () => ({ readable: true, folders: [] }) }));

const titlebar = vi.hoisted(() => ({ broken: false }));
vi.mock("../Titlebar", () => ({
  Titlebar: () => {
    if (titlebar.broken) throw new Error("broken title bar");
    return null;
  },
}));

import { Boundary } from "../Boundary";
import { Analyze } from "../views/Analyze";
import { Dupes } from "../views/Dupes";
import { FolderTable } from "../views/FolderTable";
import { History } from "../views/History";
import { Large } from "../views/Large";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
const fails = () => Promise.reject(new Error("no"));
const nothing = () => {};
const drive = { root: "C:\\", label: "", file_system: "NTFS", total_bytes: 100, free_bytes: 50, kind: "fixed" };
const listens = { onProgress: async () => nothing, onDone: async () => nothing, onScanChanged: async () => nothing, onDupesProgress: async () => nothing, onDupesDone: async () => nothing };

afterEach(() => {
  cleanup();
  for (const key of Object.keys(api)) delete api[key];
});

describe("history", () => {
  it("does not take an unreadable history for an empty one", async () => {
    api.history = fails;
    render(<History />);
    await settle();
    expect(screen.queryByText(t("noHistory"))).toBeNull();
    expect(screen.getByText(t("cannotRead"))).toBeTruthy();
  });

  it("says how many entries it cannot read", async () => {
    api.history = async () => ({ entries: [], damaged: 2 });
    render(<History />);
    await settle();
    expect(screen.queryByText(t("noHistory"))).toBeNull();
    expect(screen.getByText(`${t("cannotRead")} 2`)).toBeTruthy();
  });

  it("marks a removal that was cut off", async () => {
    api.history = async () => ({ entries: [{ source: "cleanup", finished_at: 1, cancelled: false, interrupted: true, removed_files: 1, removed_bytes: 1, items: [] }], damaged: 0 });
    render(<History />);
    await settle();
    expect(screen.getByText(t("interrupted"))).toBeTruthy();
  });
});

describe("an error of a screen", () => {
  it("is written down, stays in that screen, and the screen can be opened again", async () => {
    const reported = vi.fn(async () => {});
    api.errorReport = reported;
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    let broken = true;
    const Part = () => {
      if (broken) throw new Error("broken part");
      return <p>fine</p>;
    };
    render(
      <>
        <p>menu</p>
        <Boundary name="part">
          <Part />
        </Boundary>
      </>,
    );
    await settle();
    expect(screen.getByText("menu")).toBeTruthy();
    expect(screen.getByText(t("screenError"))).toBeTruthy();
    expect(reported).toHaveBeenCalledWith(expect.stringContaining("part: Error: broken part"));
    broken = false;
    fireEvent.click(screen.getByText(t("openAgain")));
    expect(screen.getByText("fine")).toBeTruthy();
    quiet.mockRestore();
  });
});

describe("a title bar that fails", () => {
  it("does not take the notice along", async () => {
    api.errorReport = async () => {};
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    const Broken = () => {
      throw new Error("broken");
    };
    titlebar.broken = true;
    render(
      <Boundary name="window" whole>
        <Broken />
      </Boundary>,
    );
    await settle();
    titlebar.broken = false;
    expect(screen.getByText(t("screenError"))).toBeTruthy();
    quiet.mockRestore();
  });
});

describe("large files", () => {
  it("does not take an unreadable list for an empty one", async () => {
    api.largeFiles = fails;
    render(<Large drive={"C:\\"} scanId={1} within={0} onStatus={nothing} onShowInMap={nothing} />);
    await settle();
    expect(screen.queryByText(t("noFiles"))).toBeNull();
    expect(screen.getByText(t("cannotRead"))).toBeTruthy();
  });
});

describe("a comparison that cannot start", () => {
  it("gives the button back and says so", async () => {
    Object.assign(api, listens, { drives: async () => [drive], results: async () => [{ drive: "C:\\" }], dupesResult: async () => null, dupesStart: fails });
    const { container } = render(<Dupes visible onScan={nothing} onStatus={nothing} onReclaimable={nothing} onShowInMap={nothing} />);
    await settle();
    fireEvent.click(container.querySelector(".btn.compare")!);
    await settle();
    expect(container.querySelector(".comparing")).toBeNull();
    expect(screen.getByText(t("failed"))).toBeTruthy();
  });
});

describe("a scan that cannot start", () => {
  it("gives the button back and says so", async () => {
    Object.assign(api, listens, { drives: async () => [drive], results: async () => [], dupesResult: async () => null, scanStart: fails });
    const { container } = render(<Analyze visible onStatus={nothing} backRef={{ current: null }} />);
    await settle();
    fireEvent.click(container.querySelector(".card.mini .btn")!);
    await settle();
    expect(screen.queryByText(t("cancel"))).toBeNull();
    expect(screen.getByText(t("failed"))).toBeTruthy();
  });
});

describe("folder table", () => {
  it("shows dates of the local calendar", async () => {
    expect(new Date(0).getTimezoneOffset()).toBe(-540); // run in the Korean time zone
    const early = new Date(2026, 11, 1, 3, 0).getTime() / 1000;
    const entry = { id: 1, name: "early", size: 10, files: 1, dirs: 0, dir: false, kind: 0, modified: early, crumbs: [] };
    api.children = async () => ({ name: "C:\\", size: 10, entries: [entry], total: 1, rest_bytes: 0 });
    const props = { drive: "C:\\", root: 0, rootSize: 10, scanId: 1, selected: null, total: 10, onSelect: nothing, onOpen: nothing };
    const { container } = render(<FolderTable {...(props as never as React.ComponentProps<typeof FolderTable>)} />);
    await settle();
    expect(container.textContent).toContain("2026-12-01");
  });
});
