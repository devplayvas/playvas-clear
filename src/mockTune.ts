// Stand-in for the settings of Windows, used only when the user interface
// runs in a plain browser during development.
import type { Backend, TuneList, TuneSetting } from "./api";

export function mockTune(): Pick<Backend, "tuneList" | "tuneSet" | "tuneUndo" | "tuneOpen"> {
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
  };
}
