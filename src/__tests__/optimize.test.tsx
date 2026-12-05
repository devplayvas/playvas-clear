// 0.5.0: optimization in one run, the detail panels of the program and
// startup lists, and removing several recommended programs one after another.
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Program, StartupEntry } from "../api";
import { t } from "../i18n";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({
  backend: Promise.resolve(api),
  insideApp: false,
  protectFolder: async (path: string) => ({ folders: [path] }),
  PROTECTED_CHANGED: "playvas-clear-protected",
}));

import { belongs, programOf, surelyBelongs } from "../links";
import { Optimize } from "../views/Optimize";
import { Programs } from "../views/Programs";
import { Startup } from "../views/Startup";

const settle = (ms = 20) => act(async () => void (await new Promise((resolve) => setTimeout(resolve, ms))));
const DAY = 86_400;
const now = () => Math.floor(Date.now() / 1000);

const program = (name: string, extra: Partial<Program> = {}): Program => ({
  id: name,
  name,
  publisher: "",
  version: "",
  installed: null,
  size: null,
  location: null,
  folder: null,
  command: "C:\\x\\uninstall.exe",
  scope: "machine",
  synced: false,
  recommended: null,
  running: false,
  personal: false,
  lock: null,
  ...extra,
});
const entry = (id: string, name: string, path: string | null, extra: Partial<StartupEntry> = {}): StartupEntry => ({
  id,
  name,
  publisher: "",
  command: path ?? name,
  path,
  scope: "user",
  source: "run",
  admin: false,
  enabled: true,
  lock: null,
  changed: false,
  ...extra,
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  for (const key of Object.keys(api)) delete api[key];
});

describe("which program a startup entry belongs to", () => {
  const cert = program("AnySign4PC 1.1.5.0", { location: "C:\\Program Files\\AnySign" });
  it("goes by the install location, but never by a drive root", () => {
    expect(belongs(cert, entry("1", "Launcher", "C:\\Program Files\\AnySign\\bin\\l.exe"))).toBe(true);
    expect(belongs(cert, entry("1", "Launcher", "c:/program files/anysign/l.exe"))).toBe(true);
    expect(belongs(cert, entry("1", "Launcher", "C:\\Program Files\\AnySign2\\l.exe"))).toBe(false);
    expect(belongs(program("Root", { location: "C:\\" }), entry("1", "x", "C:\\x.exe"))).toBe(false);
  });
  it("goes by the registered name followed by a version or nothing", () => {
    expect(belongs(cert, entry("1", "AnySign4PC", null))).toBe(true);
    expect(belongs(program("Steam"), entry("1", "Steam", null))).toBe(true);
    expect(belongs(program("SteamVR"), entry("1", "Steam", null))).toBe(false);
    expect(belongs(program("Go"), entry("1", "Go", null))).toBe(false);
  });
  it("goes by the folder of the uninstaller if no location is registered, but never by a shared folder", () => {
    const anySign = program("AnySign4PC 1.1.5.0", { folder: "C:\\Program Files (x86)\\SoftForum\\XecureWeb\\AnySign" });
    expect(belongs(anySign, entry("1", "AnySign For PC", "C:\\Program Files (x86)\\SoftForum\\XecureWeb\\AnySign\\dll\\AnySign4PC.exe"))).toBe(true);
    expect(belongs(anySign, entry("1", "Other", "C:\\Program Files (x86)\\SoftForum\\XecureWeb\\Other.exe"))).toBe(false);
    for (const wide of ["C:\\Program Files (x86)", "C:\\Program Files\\Common Files", "C:\\Users\\u", "C:\\Users\\u\\AppData\\Local", "C:\\Users\\u\\AppData\\Local\\Programs", "C:\\ProgramData", "D:\\"]) {
      expect(belongs(program("Wide", { folder: wide }), entry("1", "Chat", `${wide}\\Chat\\chat.exe`))).toBe(false);
    }
    // A registered location is used before the folder of the uninstaller.
    const split = program("Split", { location: "C:\\Apps\\Split", folder: "C:\\Apps\\Uninstallers" });
    expect(belongs(split, entry("1", "Helper", "C:\\Apps\\Uninstallers\\helper.exe"))).toBe(false);
  });
  it("checks beforehand only by a folder deep enough to be the program's own", () => {
    const maker = program("Cert Helper", { folder: "C:\\Program Files (x86)\\Maker" });
    const other = entry("1", "Maker Updater", "C:\\Program Files (x86)\\Maker\\Updater\\up.exe");
    expect(belongs(maker, other)).toBe(true);
    expect(surelyBelongs(maker, other)).toBe(false);
    const own = program("Cert Helper", { folder: "C:\\Program Files (x86)\\Maker\\Cert" });
    expect(surelyBelongs(own, entry("1", "Agent", "C:\\Program Files (x86)\\Maker\\Cert\\agent.exe"))).toBe(true);
    // By its name it belongs either way.
    expect(surelyBelongs(maker, entry("1", "Cert Helper", null))).toBe(true);
  });
  it("prefers the program whose location holds the file", () => {
    const owner = programOf(entry("1", "Steam", "D:\\Games\\Steam\\steam.exe"), [program("Steam Tools"), program("Steam", { location: "D:\\Games\\Steam" })]);
    expect(owner?.name).toBe("Steam");
  });
});

function optimizeBackend(options: { battery?: boolean | null; failDrive?: boolean; declineAdmin?: boolean; keepOff?: boolean; declineBack?: boolean; goneBack?: boolean } = {}) {
  const calls: string[] = [];
  const values: Record<string, string> = { windowAnimation: "on", controlAnimation: "off", dragContents: "on", powerPlan: "balanced" };
  let undoable = false;
  const list = () => ({ settings: Object.entries(values).map(([key, value]) => ({ key, value, choices: key === "powerPlan" ? ["balanced", "high"] : ["on", "off"], changed: false })), undoable });
  api.tuneList = async () => list();
  api.tuneSet = async (key: string, value: string) => {
    calls.push(`set ${key} ${value}`);
    values[key] = value;
    undoable = true;
    return list();
  };
  api.tuneUndo = async () => {
    calls.push("undo");
    undoable = false;
    return { list: list(), left: 0 };
  };
  api.tuneScan = async () => ({
    memory: { used: 8e9, total: 16e9 },
    battery: options.battery === undefined ? false : options.battery,
    drives: [
      { letter: "C", label: "", total: 500e9, free: 80e9, system: true, last: now() - 41 * DAY },
      { letter: "D", label: "", total: 1e12, free: 4e11, system: false, last: now() - 2 * DAY },
    ],
    unread: false,
  });
  api.tuneOptimize = async (letters: string[]) => {
    calls.push(`optimize ${letters.join(" ")}`);
    return options.failDrive ? { done: [], failed: letters, declined: false } : { done: letters, failed: [], declined: false };
  };
  const entries = [
    entry("cert", "AnySign4PC", "C:\\Program Files\\AnySign\\AnySign4PC.exe"),
    entry("machine/service/certsvc", "AnySign4PC Launcher", "C:\\Program Files (x86)\\SoftForum\\XecureWeb\\AnySign\\dll\\Launcher.exe", { scope: "machine", source: "service", admin: true }),
    entry("chat", "Discord", "C:\\Users\\u\\AppData\\Local\\Discord\\Update.exe"),
    entry("off", "Steam", null, { enabled: false }),
    entry("win", "Security", null, { lock: "system" }),
  ];
  const listing = () => ({ entries, changes: 0, undoable: false });
  api.startupList = async () => listing();
  api.startupOffMany = async (ids: string[]) => {
    calls.push(`startup off ${ids.join(" ")}`);
    const outcome = { list: listing(), done: [] as string[], changed: [] as string[], failed: [] as string[], declined: [] as string[] };
    for (const id of ids) {
      const found = entries.find((one) => one.id === id);
      if (found?.admin && options.declineAdmin) outcome.declined.push(id);
      else if (found) {
        found.enabled = false;
        outcome.done.push(id);
        outcome.changed.push(id);
      }
    }
    return outcome;
  };
  api.startupOnMany = async (ids: string[]) => {
    calls.push(`startup on ${ids.join(" ")}`);
    // Stands for a program removed since: its entry is gone.
    if (options.goneBack) entries.splice(entries.findIndex((one) => one.id === "cert"), 1);
    const outcome = { list: listing(), done: [] as string[], changed: [] as string[], failed: [] as string[], declined: [] as string[] };
    for (const id of ids) {
      const found = entries.find((one) => one.id === id);
      if (found?.admin && options.declineBack) outcome.declined.push(id);
      else if (!found || (options.keepOff && id === ids[0])) outcome.failed.push(id);
      else {
        found.enabled = true;
        outcome.done.push(id);
        outcome.changed.push(id);
      }
    }
    return outcome;
  };
  api.programsList = async () => ({
    revision: 1,
    programs: [
      program("AnySign4PC 1.1.5.0", { recommended: "certificate", location: "C:\\Program Files\\AnySign" }),
      program("AnySign Suite", { recommended: "certificate", folder: "C:\\Program Files (x86)\\SoftForum\\XecureWeb\\AnySign" }),
    ],
  });
  return calls;
}

const row = (name: string) => screen.getByText(name, { selector: ".lrow.trow .nm span" }).closest(".lrow") as HTMLElement;
const checked = (name: string) => (within(row(name)).getByRole("checkbox") as HTMLInputElement).checked;

describe("the optimization", () => {
  it("lists what can be made faster and checks only what is safe", async () => {
    optimizeBackend();
    render(<Optimize />);
    await settle();
    expect(checked("AnySign4PC")).toBe(true);
    // A service of all users goes with the others, with one request for rights.
    expect(checked("AnySign4PC Launcher")).toBe(true);
    expect(checked("Discord")).toBe(false);
    expect(checked(t("windowAnimation"))).toBe(true);
    expect(checked(t("dragContents"))).toBe(true);
    expect(checked(t("powerPlan"))).toBe(true);
    expect(checked(`${t("optimizeDrives")} · C:`)).toBe(true);
    // Already as it should be, off, or locked: not offered.
    expect(screen.queryByText(t("controlAnimation"), { selector: ".lrow.trow .nm span" })).toBeNull();
    expect(screen.queryByText(`${t("optimizeDrives")} · D:`, { selector: ".lrow.trow .nm span" })).toBeNull();
    expect(screen.queryByText("Steam", { selector: ".lrow.trow .nm span" })).toBeNull();
    expect(screen.queryByText("Security", { selector: ".lrow.trow .nm span" })).toBeNull();
    // The settled ones are on their own tab.
    fireEvent.click(screen.getByText(t("tabDone")));
    expect(screen.getByText(t("controlAnimation"))).toBeTruthy();
    expect(screen.getByText(`${t("optimizeDrives")} · D:`)).toBeTruthy();
  });

  it("leaves the power plan unchecked on a computer with a battery", async () => {
    optimizeBackend({ battery: true });
    render(<Optimize />);
    await settle();
    expect(checked(t("powerPlan"))).toBe(false);
  });

  it("changes what is checked, one after the other, and takes it all back", async () => {
    const calls = optimizeBackend();
    render(<Optimize />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    await settle(50);
    expect(calls).toEqual(["startup off cert machine/service/certsvc", "set windowAnimation off", "set dragContents off", "set powerPlan high", "optimize C"]);
    expect(document.querySelectorAll(".tstate .ok").length).toBe(6);
    // A run is not repeated before a new scan.
    expect((screen.getByText(t("optimizeRun"), { selector: ".btn.go" }) as HTMLButtonElement).disabled).toBe(true);
    calls.length = 0;
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(calls).toEqual(["undo", "startup on cert machine/service/certsvc"]);
    expect(document.querySelectorAll(".tstate .ok").length).toBe(0);
    expect(document.querySelector(".thero .tag.warn")).toBeNull();
  });

  it("does not call a declined request for rights a failure", async () => {
    optimizeBackend({ declineAdmin: true });
    render(<Optimize />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    await settle(50);
    expect(within(row("AnySign4PC Launcher")).queryByText(t("failedMark"))).toBeNull();
    expect(within(row("AnySign4PC Launcher")).queryByText(t("doneMark"))).toBeNull();
    expect(within(row("AnySign4PC Launcher")).getByText(t("removalCancelled"))).toBeTruthy();
    expect(within(row("AnySign4PC")).getByText(t("doneMark"))).toBeTruthy();
  });

  it("does not count a declined request for rights while taking back as a failure, and can try again", async () => {
    const calls = optimizeBackend({ declineBack: true });
    render(<Optimize />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    await settle(50);
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(document.querySelector(".thero .tag.warn")).toBeNull();
    calls.length = 0;
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(calls).toEqual(["startup on machine/service/certsvc"]);
  });

  it("keeps a run and what it can take back while another screen is shown", async () => {
    const calls = optimizeBackend();
    const { rerender } = render(<Optimize visible />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    rerender(<Optimize visible={false} />);
    await settle(50);
    rerender(<Optimize visible />);
    await settle(50);
    // The finished run is still on view, and not started again.
    expect(document.querySelectorAll(".tstate .ok").length).toBe(6);
    expect(calls.filter((call) => call.startsWith("optimize")).length).toBe(1);
    calls.length = 0;
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(calls).toContain("startup on cert machine/service/certsvc");
  });

  it("tells what could not be taken back, and keeps it to be tried again", async () => {
    const calls = optimizeBackend({ keepOff: true });
    render(<Optimize />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    await settle(50);
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(document.querySelector(".thero .tag.warn")?.textContent).toBe(`${t("notRestored")} 1`);
    calls.length = 0;
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(calls).toEqual(["startup on cert"]);
  });

  it("does not keep what is gone since as not taken back", async () => {
    const calls = optimizeBackend({ goneBack: true });
    render(<Optimize />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    await settle(50);
    fireEvent.click(screen.getByText(t("revert")));
    await settle(50);
    expect(calls).toContain("startup on cert machine/service/certsvc");
    expect(document.querySelector(".thero .tag.warn")).toBeNull();
  });

  it("is not started while a scan goes on", async () => {
    optimizeBackend();
    render(<Optimize />);
    await settle();
    api.tuneScan = () => new Promise(() => {});
    fireEvent.click(screen.getByText(t("rescan")));
    await settle();
    expect((screen.getByText(t("optimizeRun"), { selector: ".btn.go" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("goes on after a step that fails and marks it", async () => {
    optimizeBackend({ failDrive: true });
    render(<Optimize />);
    await settle();
    fireEvent.click(screen.getByText(t("optimizeRun"), { selector: ".btn.go" }));
    await settle(50);
    expect(within(row(`${t("optimizeDrives")} · C:`)).getByText(t("failedMark"))).toBeTruthy();
    expect(document.querySelectorAll(".tstate .ok").length).toBe(5);
  });
});

describe("the recommended cleanup", () => {
  function recommendedBackend() {
    const asked: string[] = [];
    api.programsList = async () => ({
      revision: 1,
      programs: [program("AnySign4PC 1.1.5.0", { recommended: "certificate" }), program("스마트공동인증", { recommended: "certificate" }), program("Other")],
    });
    api.startupList = async () => ({ entries: [], changes: 0, undoable: false });
    api.programsCatalog = async () => [
      { label: "AnySign4PC", purpose: "certificate" },
      { label: "스마트공동인증", purpose: "certificate" },
      { label: "Veraport", purpose: "installer" },
    ];
    api.programsUninstall = async (_revision: number, id: string) => void asked.push(id);
    api.programsGone = async () => false;
    return asked;
  }

  it("shows the products not installed and removes the checked ones one after another", async () => {
    const asked = recommendedBackend();
    render(<Programs visible mode="recommended" />);
    await settle();
    expect(screen.getByText("Veraport")).toBeTruthy();
    expect(screen.queryByText("Other")).toBeNull();
    for (const box of document.querySelectorAll<HTMLInputElement>(".lbody .lrow.prog.rec:not(.absent) .chk")) fireEvent.click(box);
    const remove = screen.getByText(t("uninstall"), { selector: ".head .btn.pri" }) as HTMLButtonElement;
    expect(remove.textContent).toContain("2");
    fireEvent.click(remove);
    await settle();
    expect(document.querySelector(".unask b")?.textContent).toBe("AnySign4PC 1.1.5.0");
    fireEvent.click(screen.getByText(t("runUninstaller")));
    await settle();
    expect(asked).toEqual(["AnySign4PC 1.1.5.0"]);
    // Closed while its uninstaller runs: the next one is asked about.
    fireEvent.click(screen.getByText(t("closeWindow")));
    await settle();
    expect(document.querySelector(".unask b")?.textContent).toBe("스마트공동인증");
  });

  it("passes over a checked one that was removed with another", async () => {
    recommendedBackend();
    let programs = [program("AnySign4PC 1.1.5.0", { recommended: "certificate" }), program("AnySign Plus", { recommended: "certificate" }), program("스마트공동인증", { recommended: "certificate" })];
    api.programsList = async () => ({ revision: 1, programs });
    render(<Programs visible mode="recommended" />);
    await settle();
    for (const box of document.querySelectorAll<HTMLInputElement>(".lbody .lrow.prog.rec:not(.absent) .chk")) fireEvent.click(box);
    fireEvent.click(screen.getByText(t("uninstall"), { selector: ".head .btn.pri" }));
    await settle();
    expect(document.querySelector(".unask b")?.textContent).toBe("AnySign Plus");
    fireEvent.click(screen.getByText(t("runUninstaller")));
    await settle();
    // Its uninstaller took the second one with it.
    programs = programs.filter((one) => !one.name.startsWith("AnySign4PC"));
    fireEvent(window, new Event("focus"));
    await settle();
    fireEvent.click(screen.getByText(t("closeWindow")));
    await settle(50);
    expect(document.querySelector(".unask b")?.textContent).toBe("스마트공동인증");
  });

  it("stops the checked ones that are left when one is cancelled", async () => {
    recommendedBackend();
    render(<Programs visible mode="recommended" />);
    await settle();
    for (const box of document.querySelectorAll<HTMLInputElement>(".lbody .lrow.prog.rec:not(.absent) .chk")) fireEvent.click(box);
    fireEvent.click(screen.getByText(t("uninstall"), { selector: ".head .btn.pri" }));
    await settle();
    fireEvent.click(screen.getByText(t("cancel")));
    await settle();
    expect(document.querySelector(".unask")).toBeNull();
  });
});

describe("the detail panels", () => {
  it("show where a startup entry is registered, its signature and its program", async () => {
    const looked: string[] = [];
    api.startupList = async () => ({
      entries: [entry("user/run/a", "Alpha", "C:\\A\\a.exe"), entry("machine/service/nossvc", "Guard", "C:\\G\\nossvc.exe", { scope: "machine", source: "service", admin: true })],
      changes: 0,
      undoable: false,
    });
    api.programsList = async () => ({ revision: 1, programs: [program("Guard Suite", { location: "C:\\G", size: 3 * 1024 * 1024 })] });
    api.fileFacts = async (path: string) => {
      looked.push(path);
      return { size: 2048, signature: path.includes("nossvc") ? "valid" : "unsigned" };
    };
    render(<Startup />);
    await settle();
    const panel = () => document.querySelector(".dpanel") as HTMLElement;
    expect(within(panel()).getByText("HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run")).toBeTruthy();
    expect(within(panel()).getByText(t("sigUnsigned"))).toBeTruthy();
    fireEvent.click(screen.getByText("Guard"));
    await settle();
    expect(within(panel()).getByText("HKLM\\SYSTEM\\CurrentControlSet\\Services\\nossvc")).toBeTruthy();
    expect(within(panel()).getByText(t("sigValid"))).toBeTruthy();
    expect(within(panel()).getByText("Guard Suite")).toBeTruthy();
    expect(looked).toEqual(["C:\\A\\a.exe", "C:\\G\\nossvc.exe"]);
  });

  it("show the share, location and startup entries of a program, and nothing twice", async () => {
    api.programsList = async () => ({
      revision: 1,
      programs: [program("Big", { size: 900, location: "D:\\Big", command: "MsiExec.exe /X{1}" }), program("Small", { size: 100 })],
    });
    api.startupList = async () => ({ entries: [entry("e", "Big Helper", "D:\\Big\\helper.exe", { enabled: false })], changes: 0, undoable: false });
    render(<Programs visible mode="all" />);
    await settle();
    fireEvent.click(screen.getAllByText("Big")[0].closest(".lrow") as HTMLElement);
    const panel = document.querySelector(".dpanel") as HTMLElement;
    expect(within(panel).getByText("90%")).toBeTruthy();
    expect(within(panel).getByText("D:\\Big")).toBeTruthy();
    expect(within(panel).getByText(t("byMsi"))).toBeTruthy();
    expect(within(panel).getByText(`${t("startup")} · Big Helper`)).toBeTruthy();
    // The size and the date are in the list already.
    expect(within(panel).queryByText(t("size"))).toBeNull();
    expect(screen.getByText(t("sum"), { exact: false, selector: ".headsum" }).textContent).toContain("1000");
  });
});
