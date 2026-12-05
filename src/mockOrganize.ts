// An in-memory file system standing in for the folder organizer of the
// application core, used only in a plain browser during development.
import type { Backend, OrgCarried, OrgItem, OrgList, OrgLook, OrgProgress, OrgRefused, OrgStep, OrgSummary } from "./api";

interface Entry {
  dir: boolean;
  size: number;
  modified: number;
  kind: number;
  hidden?: boolean;
}

type Organizer = Pick<
  Backend,
  "orgPlaces" | "orgList" | "orgSteps" | "orgRecyclePlan" | "orgRecycle" | "orgMove" | "orgRename" | "orgNewFolder" | "orgUndo" | "orgSummary" | "orgOpen" | "orgOpenFolder" | "orgDragOut" | "onFileDrop" | "orgMeasure" | "orgThumb" | "orgCarry" | "orgCancel" | "onOrgProgress" | "onOrgDone"
>;
type Done = { type: "move" | "rename" | "folder" | "copy" | "transfer" | "recycle"; from: string; to: string; step: number; kept?: [string, Entry][] };

const KINDS: Record<string, number> = { mp4: 0, jpg: 1, png: 1, heic: 1, mp3: 2, pdf: 3, hwpx: 3, xlsx: 3, docx: 3, txt: 3, zip: 4, "7z": 4, exe: 5, msi: 5 };
const parentOf = (path: string) => {
  const at = path.lastIndexOf("\\");
  return at <= 2 ? path.slice(0, 3) : path.slice(0, at);
};
const nameOf = (path: string) => path.slice(path.lastIndexOf("\\") + 1);
const join = (dir: string, name: string) => (dir.endsWith("\\") ? dir + name : `${dir}\\${name}`);

export function mockOrganizer(): Organizer {
  const files = new Map<string, Entry>();
  const day = 86_400;
  const now = Math.round(Date.now() / 1000);
  const put = (path: string, megabytes = 0) => {
    for (let dir = parentOf(path); dir.length > 3 && !files.has(dir); dir = parentOf(dir)) files.set(dir, { dir: true, size: 0, modified: now, kind: 7 });
    const extension = path.includes(".") ? path.slice(path.lastIndexOf(".") + 1).toLowerCase() : "";
    const dir = megabytes === 0 && !extension;
    files.set(path, { dir, size: Math.round(megabytes * 1024 * 1024), modified: now - (files.size * 13 % 900) * day, kind: dir ? 7 : (KINDS[extension] ?? 7) });
  };
  const home = "C:\\Users\\user";
  for (const folder of ["Desktop", "Documents\\계약", "Documents\\급여", "Documents\\가계부", "Documents\\NPKI", "Pictures\\2026", "Videos", "Music", "OneDrive\\문서", "Downloads\\졸업 사진 원본"]) put(`${home}\\${folder}`);
  for (const folder of ["C:\\Windows\\System32", "C:\\Program Files\\App", "D:\\업무\\2026", "D:\\설치 파일"]) put(folder);
  const downloads: [string, number][] = [
    ["KakaoTalk_20261120.jpg", 2.1], ["스크린샷 2026-11-19.png", 0.8], ["영수증_모니터.jpg", 1.4], ["IMG_5102.heic", 3.2],
    ["2026년 10월 급여명세서.pdf", 0.3], ["전세계약서_스캔.pdf", 4.1], ["회의록_1113.hwpx", 0.2], ["가계부 (2).xlsx", 0.1],
    ["ChromeSetup.exe", 9.6], ["게임 설치.zip", 5800], ["녹화_1121.mp4", 1250], ["node-v24.11.0-x64.msi", 31],
    ["건강검진 결과.pdf", 1.1], ["프로필 사진.png", 0.9], ["프로젝트 백업.7z", 4400], ["가계부.xlsx", 0.1],
  ];
  for (const [name, megabytes] of downloads) put(`${home}\\Downloads\\${name}`, megabytes);
  for (let index = 1; index <= 24; index += 1) put(`${home}\\Downloads\\졸업 사진 원본\\IMG_${4800 + index}.jpg`, 3.4);
  for (const [name, megabytes] of [["이력서_최종.docx", 0.2], ["주민등록등본.pdf", 0.4], ["자기소개서.hwpx", 0.1], ["가계부.xlsx", 0.1]] as [string, number][]) put(`${home}\\Documents\\${name}`, megabytes);
  put(`${home}\\Documents\\NPKI\\cert.der`, 0.01);
  put(`${home}\\OneDrive\\문서\\보고서.docx`, 0.5);
  put(`${home}\\Downloads\\숨김 메모.txt`, 0.01);
  files.get(`${home}\\Downloads\\숨김 메모.txt`)!.hidden = true;

  const locked = (path: string) => /^C:\\(Windows|Program Files)(\\|$)/.test(path) || /\\NPKI(\\|$)/.test(path) || /^[A-Z]:\\$/.test(path) || path === "C:\\Users" || parentOf(path) === home || path === home;
  const closed = (path: string) => /^C:\\(Windows|Program Files)(\\|$)/.test(path) || /\\NPKI(\\|$)/.test(path);
  const children = (dir: string) => [...files.keys()].filter((path) => parentOf(path) === dir && path !== dir);
  const item = (path: string): OrgItem => {
    const entry = files.get(path)!;
    return { name: nameOf(path), path, dir: entry.dir, link: false, size: entry.size, modified: entry.modified, kind: entry.kind, locked: locked(path), closed: entry.dir && closed(path), hidden: entry.hidden ?? false };
  };
  /** Moves an entry and everything below it. */
  const relocate = (from: string, to: string) => {
    for (const path of [...files.keys()]) {
      if (path === from || path.startsWith(`${from}\\`)) {
        files.set(to + path.slice(from.length), files.get(path)!);
        files.delete(path);
      }
    }
  };
  const numbered = (path: string, n: number) => {
    const name = nameOf(path);
    const dot = name.lastIndexOf(".");
    const next = dot > 0 && !files.get(path)?.dir ? `${name.slice(0, dot)} (${n})${name.slice(dot)}` : `${name} (${n})`;
    return join(parentOf(path), next);
  };

  /** Copies an entry and everything below it. */
  const duplicate = (from: string, to: string) => {
    for (const path of [...files.keys()]) if (path === from || path.startsWith(`${from}\\`)) files.set(to + path.slice(from.length), { ...files.get(path)! });
  };
  const remove = (root: string) => {
    for (const path of [...files.keys()]) if (path === root || path.startsWith(`${root}\\`)) files.delete(path);
  };
  const bytesOf = (root: string) => [...files.entries()].filter(([path]) => path === root || path.startsWith(`${root}\\`)).reduce((sum, [, entry]) => sum + entry.size, 0);
  const progressHandlers: ((event: OrgProgress) => void)[] = [];
  const doneHandlers: ((event: OrgCarried) => void)[] = [];
  let running: { stop: boolean } | null = null;

  const done: Done[] = [];
  let steps = 0;
  const summary = (): OrgSummary => ({
    moves: done.filter((entry) => entry.type === "move" || entry.type === "transfer").length,
    copies: done.filter((entry) => entry.type === "copy").length,
    renames: done.filter((entry) => entry.type === "rename").length,
    folders: done.filter((entry) => entry.type === "folder").length,
    deleted: done.filter((entry) => entry.type === "recycle").length,
    steps: new Set(done.map((entry) => entry.step)).size,
  });

  return {
    orgPlaces: async () => [
      { key: "desktop", path: `${home}\\Desktop`, label: "" },
      { key: "downloads", path: `${home}\\Downloads`, label: "" },
      { key: "documents", path: `${home}\\Documents`, label: "" },
      { key: "pictures", path: `${home}\\Pictures`, label: "" },
      { key: "videos", path: `${home}\\Videos`, label: "" },
      { key: "drive", path: "C:\\", label: "로컬 디스크" },
      { key: "drive", path: "D:\\", label: "데이터" },
    ],
    orgList: async (path, hidden): Promise<OrgList> => {
      if (!/^[A-Z]:\\$/.test(path) && !files.get(path)?.dir) throw "noDestination";
      const parts = path.split("\\").filter(Boolean);
      const crumbs = parts.map((name, index) => ({ name: index === 0 ? `${name}\\` : name, path: index === 0 ? `${name}\\` : parts.slice(0, index + 1).join("\\") }));
      return { path, parent: path.length > 3 ? parentOf(path) : null, crumbs, closed: closed(path), items: children(path).filter((child) => hidden || !files.get(child)!.hidden).map(item) };
    },
    orgSteps: async (): Promise<OrgStep[]> => {
      const views: OrgStep[] = [];
      let last = -1;
      for (const entry of done) {
        if (entry.step === last) views[views.length - 1].count += 1;
        else views.push({ action: entry.type, count: 1, from: entry.from, to: entry.to });
        last = entry.step;
      }
      return views.reverse();
    },
    orgRecyclePlan: async (items): Promise<OrgLook[]> =>
      items.map((path) => {
        const entry = files.get(path);
        const below = [...files.entries()].filter(([key, other]) => (key === path || key.startsWith(`${path}\\`)) && !other.dir);
        const refused = !entry ? "missing" : locked(path) || below.some(([key]) => locked(key)) ? "protected" : null;
        return {
          path,
          name: nameOf(path),
          dir: entry?.dir ?? false,
          files: refused ? 0 : below.length,
          bytes: refused ? 0 : below.reduce((sum, [, other]) => sum + other.size, 0),
          synced: !refused && path.includes("\\OneDrive\\"),
          document: !refused && below.some(([, other]) => other.kind === 3),
          refused,
        };
      }),
    orgRecycle: async (items, confirmed) => {
      const step = (steps += 1);
      const removed: string[] = [];
      const refused: OrgRefused[] = [];
      for (const path of items) {
        const below = [...files.entries()].filter(([key]) => key === path || key.startsWith(`${path}\\`));
        if (below.length === 0) refused.push({ path, reason: "missing" });
        else if (below.some(([key]) => locked(key))) refused.push({ path, reason: "protected" });
        else if ((path.includes("\\OneDrive\\") && !confirmed.includes("synced")) || (below.some(([, other]) => other.kind === 3) && !confirmed.includes("documents"))) refused.push({ path, reason: "unconfirmed" });
        else {
          remove(path);
          done.push({ type: "recycle", from: path, to: path, step, kept: below.map(([key, other]) => [key, { ...other }]) });
          removed.push(path);
        }
      }
      return { removed, refused, summary: summary() };
    },
    orgMove: async (items, to, keepBoth, step) => {
      const current = step ?? (steps += 1);
      const moved: string[] = [];
      const conflicts: string[] = [];
      const refused: OrgRefused[] = [];
      for (const from of items) {
        let target = join(to, nameOf(from));
        if (!files.has(from)) refused.push({ path: from, reason: "missing" });
        else if (parentOf(from) === to) continue;
        else if (locked(from)) refused.push({ path: from, reason: "protected" });
        else if (closed(to)) refused.push({ path: from, reason: "intoProtected" });
        else if (to === from || to.startsWith(`${from}\\`)) refused.push({ path: from, reason: "intoItself" });
        else if (from[0] !== to[0]) refused.push({ path: from, reason: "otherVolume" });
        else if (from.includes("\\OneDrive\\") && !to.includes("\\OneDrive")) refused.push({ path: from, reason: "leavesCloud" });
        else if (files.has(target) && !keepBoth) conflicts.push(from);
        else {
          for (let n = 2; files.has(target); n += 1) target = numbered(join(to, nameOf(from)), n);
          relocate(from, target);
          done.push({ type: "move", from, to: target, step: current });
          moved.push(target);
        }
      }
      return { moved, conflicts, refused, step: current, summary: summary() };
    },
    orgRename: async (path, name) => {
      const to = join(parentOf(path), name.trim());
      if (!name.trim() || /[\\/:*?"<>|]/.test(name) || /[. ]$/.test(name)) throw "invalidName";
      if (!files.has(path)) throw "missing";
      if (locked(path)) throw "protected";
      if (to === path) throw "samePlace";
      if (files.has(to)) throw "exists";
      relocate(path, to);
      done.push({ type: "rename", from: path, to, step: (steps += 1) });
      return { path: to, summary: summary() };
    },
    orgNewFolder: async (parent, name) => {
      if (closed(parent)) throw "intoProtected";
      let path = join(parent, name);
      for (let n = 2; files.has(path); n += 1) path = join(parent, `${name} (${n})`);
      files.set(path, { dir: true, size: 0, modified: now, kind: 7 });
      done.push({ type: "folder", from: path, to: path, step: (steps += 1) });
      return { path, summary: summary() };
    },
    orgUndo: async (all) => {
      let restored = 0;
      const failed: OrgRefused[] = [];
      const last = () => done[done.length - 1]?.step;
      const until = all ? -1 : last();
      while (done.length > 0 && (all || last() === until)) {
        const entry = done.pop()!;
        if (entry.type === "recycle") {
          if (files.has(entry.from)) failed.push({ path: entry.from, reason: "exists" });
          else {
            for (const [key, other] of entry.kept ?? []) files.set(key, other);
            restored += 1;
          }
        } else if (entry.type === "copy" || (entry.type === "transfer" && !files.has(entry.from))) {
          if (entry.type === "transfer") duplicate(entry.to, entry.from);
          remove(entry.to);
          restored += 1;
        } else if (entry.type === "transfer") failed.push({ path: entry.to, reason: "exists" });
        else if (entry.type === "folder") {
          if (children(entry.to).length > 0) failed.push({ path: entry.to, reason: "notEmpty" });
          else {
            files.delete(entry.to);
            restored += 1;
          }
        } else if (files.has(entry.from)) failed.push({ path: entry.to, reason: "exists" });
        else {
          relocate(entry.to, entry.from);
          restored += 1;
        }
      }
      return { restored, failed, summary: summary() };
    },
    orgSummary: async () => summary(),
    orgOpen: async () => {},
    orgOpenFolder: async () => {},
    orgDragOut: async () => {},
    onFileDrop: async () => () => {},
    orgMeasure: async (items, to) => ({
      files: items.reduce((sum, path) => sum + [...files.entries()].filter(([key, entry]) => (key === path || key.startsWith(`${path}\\`)) && !entry.dir).length, 0),
      folders: items.filter((path) => files.get(path)?.dir).length,
      bytes: items.reduce((sum, path) => sum + bytesOf(path), 0),
      free: to.startsWith("D:") ? 600 * 1024 ** 3 : 64 * 1024 ** 3,
    }),
    // A made-up picture for photos and videos, a sky over a field.
    orgThumb: async (path) => {
      const entry = files.get(path);
      if (!entry || (entry.kind !== 0 && entry.kind !== 1) || path.endsWith(".heic")) return new ArrayBuffer(0);
      const [width, height] = [64, 48];
      const buffer = new ArrayBuffer(8 + width * height * 4);
      const view = new DataView(buffer);
      view.setUint32(0, width, true);
      view.setUint32(4, height, true);
      const pixels = new Uint8Array(buffer, 8);
      const hue = [...path].reduce((sum, letter) => sum + letter.charCodeAt(0), 0) % 60;
      for (let y = 0; y < height; y += 1)
        for (let x = 0; x < width; x += 1) {
          const at = (y * width + x) * 4;
          const sky = y < height * 0.6;
          pixels.set(sky ? [90 + hue, 150 + y, 230, 255] : [70 + hue, 140 - (y - 29) * 2, 60, 255], at);
        }
      return buffer;
    },
    orgCarry: async (items, to, copy) => {
      if (running) throw "busy";
      const job = { stop: false };
      running = job;
      // Runs on its own, as in the application.
      void (async () => {
        const total = items.reduce((sum, path) => sum + bytesOf(path), 0);
        const step = (steps += 1);
        const moved: string[] = [];
        const refused: OrgRefused[] = [];
        // As slow as a real copy of a few gigabytes, so that the bar can be seen.
        for (let index = 0; index < items.length; index += 1) {
          const from = items[index];
          for (let tick = 0; tick < 8 && !job.stop; tick += 1) {
            await new Promise((resolve) => setTimeout(resolve, 120));
            const before = items.slice(0, index).reduce((sum, path) => sum + bytesOf(path), 0);
            progressHandlers.forEach((handler) => handler({ done: before + (bytesOf(from) * (tick + 1)) / 8, total, index, count: items.length }));
          }
          if (job.stop) break;
          if (!files.has(from)) refused.push({ path: from, reason: "missing" });
          else if (locked(from)) refused.push({ path: from, reason: "protected" });
          else if (closed(to)) refused.push({ path: from, reason: "intoProtected" });
          else if (to === from || to.startsWith(`${from}\\`)) refused.push({ path: from, reason: "intoItself" });
          else {
            let target = join(to, nameOf(from));
            for (let n = 2; files.has(target); n += 1) target = numbered(join(to, nameOf(from)), n);
            duplicate(from, target);
            if (!copy) remove(from);
            done.push({ type: copy ? "copy" : "transfer", from, to: target, step });
            moved.push(target);
          }
        }
        running = null;
        const result = { copy, moved, refused, cancelled: job.stop, summary: summary() };
        setTimeout(() => doneHandlers.forEach((handler) => handler(result)), 0);
      })();
    },
    orgCancel: async () => {
      if (running) running.stop = true;
    },
    onOrgProgress: async (handler) => {
      progressHandlers.push(handler);
      return () => void progressHandlers.splice(progressHandlers.indexOf(handler), 1);
    },
    onOrgDone: async (handler) => {
      doneHandlers.push(handler);
      return () => void doneHandlers.splice(doneHandlers.indexOf(handler), 1);
    },
  };
}
