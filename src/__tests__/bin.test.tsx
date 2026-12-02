// Emptying the Recycle Bin from the cache cleanup: it starts unchecked, is
// listed by drive, and documents and what the history could take back have
// to be confirmed apart. Space freed counts only what is removed for good.
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false }));

import { Clean } from "../views/Clean";
import { RemoveDialog } from "../views/RemoveDialog";

const settle = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
const nothing = () => {};
const GB = 1024 ** 3;

afterEach(() => {
  cleanup();
  for (const key of Object.keys(api)) delete api[key];
});

const text = (value: string) => ({ ko: value, en: value });
const temp = { id: "temp", level: "safe", method: "delete", name: text("Temp"), contents: text(""), after: text(""), keeps: text(""), bytes: GB, files: 10, running: [], locations: [{ index: 0, path: "C:\\Users\\me\\AppData\\Local\\Temp", bytes: GB, files: 10 }] };
const bin = {
  id: "recycle.bin",
  level: "review",
  method: "delete",
  name: text("Bin"),
  contents: text(""),
  after: text(""),
  keeps: text(""),
  bytes: 3 * GB,
  files: 30,
  running: [],
  locations: [
    { index: 0, path: "C:", bytes: 2 * GB, files: 20 },
    { index: 1, path: "D:", bytes: GB, files: 10 },
  ],
  cautions: [
    { documents: 3, document: "contract.docx", restorable: 2 },
    { documents: 0, document: "", restorable: 0 },
  ],
};

function prepare() {
  const runs: { selection: unknown; confirmed: unknown }[] = [];
  api.cleanupScan = async () => ({ scan: 7, items: [temp, bin] });
  api.cleanupRun = async (_scan: number, selection: unknown, confirmed: unknown) => {
    runs.push({ selection, confirmed });
  };
  api.onRemoveProgress = async () => nothing;
  api.onRemoveDone = async () => nothing;
  return runs;
}

// The Recycle Bin is the larger of the two and comes second, as it needs to be reviewed.
const binCheck = () => document.querySelectorAll<HTMLInputElement>(".crow input")[1];

describe("emptying the Recycle Bin", () => {
  it("starts unchecked and asks for documents and the history apart", async () => {
    const runs = prepare();
    render(<Clean visible onStatus={nothing} />);
    await settle();
    expect(binCheck().checked).toBe(false);
    fireEvent.click(binCheck());
    fireEvent.click(screen.getByText(t("removeCaches")));
    await settle();
    const dialog = within(document.querySelector<HTMLElement>(".veil")!);
    expect(dialog.getByText(`C: ${t("methodRecycle")}`)).toBeTruthy();
    expect(dialog.getByText(`D: ${t("methodRecycle")}`)).toBeTruthy();
    expect(dialog.getByText(`contract.docx ${t("more")} 2`)).toBeTruthy();
    expect(dialog.getByText(t("noRevert"))).toBeTruthy();
    // Personal files may be in it: the promise that none are is not shown.
    expect(screen.queryByText(t("notIncluded"))).toBeNull();
    const go = document.querySelector<HTMLButtonElement>(".askbtns .btn.pri")!;
    expect(go.disabled).toBe(true);
    const cautions = document.querySelectorAll<HTMLInputElement>(".caution input");
    fireEvent.click(cautions[0]);
    expect(go.disabled).toBe(true);
    fireEvent.click(cautions[1]);
    expect(go.disabled).toBe(false);
    fireEvent.click(go);
    await settle();
    expect(runs).toHaveLength(1);
    expect(runs[0].confirmed).toEqual(["documents", "history"]);
    expect(runs[0].selection).toEqual(
      expect.arrayContaining([
        { rule: "temp", locations: [0] },
        { rule: "recycle.bin", locations: [0, 1] },
      ]),
    );
    expect(runs[0].selection).toHaveLength(2);
  });

  it("asks nothing apart for a drive that holds neither", async () => {
    prepare();
    render(<Clean visible onStatus={nothing} />);
    await settle();
    fireEvent.click(document.querySelectorAll(".crow")[1]);
    const drives = document.querySelectorAll<HTMLInputElement>(".loc input");
    fireEvent.click(drives[1]);
    fireEvent.click(screen.getByText(t("removeCaches")));
    await settle();
    expect(document.querySelectorAll(".caution").length).toBe(0);
    expect(document.querySelector<HTMLButtonElement>(".askbtns .btn.pri")!.disabled).toBe(false);
  });

  it("does not keep the Recycle Bin checked when scanning again", async () => {
    prepare();
    render(<Clean visible onStatus={nothing} />);
    await settle();
    fireEvent.click(binCheck());
    expect(binCheck().checked).toBe(true);
    fireEvent.click(screen.getByText(t("rescan")));
    await settle();
    expect(binCheck().checked).toBe(false);
    // What the user checked otherwise stays as it was.
    expect(document.querySelectorAll<HTMLInputElement>(".crow input")[0].checked).toBe(true);
  });

  it("counts what goes to the Recycle Bin apart from space freed", () => {
    prepare();
    render(
      <RemoveDialog
        plan={{ source: "large", bytes: 100, figures: [], rows: [{ key: "a", name: "a.mp4", method: "recycle", size: 100 }], start: async () => {} }}
        onClose={nothing}
      />,
    );
    const figures = document.querySelector(".figures")?.textContent ?? "";
    expect(figures).toContain(t("methodRecycle"));
    expect(figures).not.toContain(t("freed"));
  });
});
