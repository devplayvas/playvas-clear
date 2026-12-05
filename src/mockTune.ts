// Stand-in for the settings of Windows, used only when the user interface
// runs in a plain browser during development.
import type { Backend, TuneList, TuneSetting } from "./api";

export function mockTune(): Pick<Backend, "tuneList" | "tuneSet" | "tuneUndo" | "tuneOpen" | "tuneScan" | "tuneOptimize" | "fileFacts" | "programsCatalog"> {
  const first: Record<string, TuneSetting["value"]> = { windowAnimation: "on", controlAnimation: "on", dragContents: "on", powerPlan: "balanced" };
  const now = { ...first };
  let touched = false;
  const list = (): TuneList => ({
    settings: Object.keys(first).map((key) => ({ key, value: now[key], choices: key === "powerPlan" ? ["balanced", "high"] : ["on", "off"], changed: now[key] !== first[key] })),
    undoable: touched,
  });
  return {
    tuneList: async () => list(),
    tuneSet: async (key, value) => {
      now[key] = value as TuneSetting["value"];
      touched = true;
      return list();
    },
    tuneUndo: async () => {
      Object.assign(now, first);
      touched = false;
      return { list: list(), left: 0 };
    },
    tuneOpen: async () => {},
    tuneScan: async () => ({
      memory: { used: 10_630_000_000, total: 17_179_869_184 },
      battery: false,
      drives: [
        { letter: "C", label: "", total: 511_000_000_000, free: 90_400_000_000, system: true, last: Math.floor(Date.now() / 1000) - 41 * 86_400 },
        { letter: "D", label: "Data", total: 1_000_000_000_000, free: 412_000_000_000, system: false, last: Math.floor(Date.now() / 1000) - 3 * 86_400 },
      ],
      unread: false,
    }),
    tuneOptimize: (letters) => new Promise((done) => setTimeout(() => done({ done: letters, failed: [], declined: false }), 1200)),
    fileFacts: async (path) => ({ size: path.length * 37_000, signature: /\\Windows\\|update/i.test(path) ? "unsigned" : "valid" }),
    programsCatalog: async () => [
      { label: "AnySign4PC", purpose: "certificate" },
      { label: "스마트공동인증", purpose: "certificate" },
      { label: "nProtect Online Security", purpose: "keyboard" },
      { label: "TouchEn nxKey", purpose: "keyboard" },
      { label: "IPinside LWS", purpose: "device" },
      { label: "Veraport", purpose: "installer" },
    ],
  };
}
