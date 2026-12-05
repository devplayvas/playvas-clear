// Stand-in for the application core, used only when the user interface runs
// in a plain browser during development. Never part of a release build.
import { mockCleaner, removedItem } from "./mockClean";
import { mockOrganizer } from "./mockOrganize";
import { mockPrograms } from "./mockPrograms";
import { mockStartup } from "./mockStartup";
import { mockTune } from "./mockTune";
import type { Backend, DupeGroup, Dupes, DupesProgress, Entry, FoundFile, ScanDone, ScanProgress, Tile } from "./api";

interface MockNode {
  name: string;
  size: number;
  kind: number;
  parent: number;
  children: number[];
  dir: boolean;
  incomplete?: boolean;
}

const GB = 1024 ** 3;
const nodes: MockNode[] = [];

function add(parent: number, name: string, gigabytes: number, kind: number, dir = false, incomplete = false): number {
  const id = nodes.length;
  nodes.push({ name, size: Math.round(gigabytes * GB), kind, parent, children: [], dir, incomplete });
  if (parent >= 0) nodes[parent].children.push(id);
  return id;
}

function build() {
  const root = add(-1, "C:\\", 0, 7, true);
  const users = add(root, "Users", 0, 7, true);
  const me = add(users, "user", 0, 7, true);
  const videos = add(me, "Videos", 0, 7, true);
  [11.8, 9.6, 8.9, 8.1, 7.4, 6.8, 6.2, 5.1, 4.6].forEach((g, i) => add(videos, `녹화_2026-1${i % 2}-${10 + i}.mp4`, g, 0));
  for (let i = 0; i < 60; i += 1) add(videos, `clip-${i}.mp4`, 0.2, 0);
  const downloads = add(me, "Downloads", 0, 7, true);
  add(downloads, "Win11_25H2_Korean.iso", 6.9, 4);
  add(downloads, "게임 설치.zip", 5.8, 4);
  add(downloads, "프로젝트 백업.7z", 4.4, 4);
  for (let i = 0; i < 120; i += 1) add(downloads, `setup-${i}.exe`, 0.08, 5);
  const pictures = add(me, "Pictures", 0, 7, true);
  const trip = add(pictures, "2025 여행", 0, 7, true);
  for (let i = 0; i < 300; i += 1) add(trip, `IMG_${4000 + i}.HEIC`, 0.09, 1);
  const appdata = add(me, "AppData", 0, 7, true, true);
  add(appdata, "Chrome", 9.8, 6);
  add(appdata, "Discord", 2.9, 6);
  add(appdata, "Temp", 2.2, 6);
  const documents = add(me, "Documents", 0, 7, true);
  add(documents, "카카오톡 받은 파일.zip", 6.5, 4);
  add(documents, "보고서.hwpx", 1.9, 3);
  add(documents, "회계 자료 2019-2025.xlsx", 2.3, 3);
  const cloud = add(me, "OneDrive", 0, 7, true);
  add(cloud, "가족 영상 원본.mp4", 8.4, 0);
  add(cloud, "프로젝트 백업.7z", 4.4, 4);
  const programs = add(root, "Program Files", 0, 7, true);
  for (let i = 0; i < 40; i += 1) add(programs, `app-${i}.dll`, 1.4, 5);
  const windows = add(root, "Windows", 0, 7, true, true);
  for (let i = 0; i < 80; i += 1) add(windows, `system-${i}.sys`, 0.45, 6);
  add(root, "pagefile.sys", 18, 6);
  add(root, "hiberfil.sys", 12.7, 6);
  for (let id = nodes.length - 1; id > 0; id -= 1) nodes[nodes[id].parent].size += nodes[id].size;
}
build();

function countFiles(id: number): number {
  const node = nodes[id];
  return node.dir ? node.children.reduce((sum, child) => sum + countFiles(child), 0) : 1;
}

function dominant(id: number): number {
  const totals = new Array<number>(8).fill(0);
  const walk = (current: number) => {
    const node = nodes[current];
    if (node.dir) node.children.forEach(walk);
    else totals[node.kind] += node.size;
  };
  walk(id);
  const most = Math.max(...totals);
  return most > 0 ? totals.indexOf(most) : 7;
}

/** The last directory of a chain of directories with a single child. */
function chainEnd(id: number): number {
  let current = id;
  while (nodes[current].children.length === 1 && nodes[nodes[current].children[0]].dir) current = nodes[current].children[0];
  return current;
}

/** A made-up modification time: older for entries created earlier in the mock. */
function stamp(id: number): number {
  return Math.round(Date.now() / 1000 - ((id * 37) % 2000) * 86_400);
}

function entry(id: number): Entry {
  const node = nodes[id];
  return {
    id,
    name: node.name,
    size: node.size,
    files: countFiles(id),
    dir: node.dir,
    link: false,
    cloud_only: false,
    unreadable: Boolean(node.incomplete),
    partial: false,
    kind: node.dir ? dominant(id) : node.kind,
    modified: stamp(id),
  };
}

interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

function squarify(items: { id: number; size: number }[], area: Area, emit: (id: number, size: number, rect: Area) => void) {
  let left = items.reduce((sum, item) => sum + item.size, 0);
  let rest = items;
  const box = { ...area };
  while (rest.length && box.w > 0 && box.h > 0 && left > 0) {
    const scale = (box.w * box.h) / left;
    const short = Math.min(box.w, box.h);
    const worst = (sum: number, big: number, small: number) => {
      const row = sum * scale;
      return Math.max((short * short * big * scale) / (row * row), (row * row) / (short * short * small * scale));
    };
    let sum = rest[0].size;
    let n = 1;
    while (n < rest.length && worst(sum + rest[n].size, rest[0].size, rest[n].size) <= worst(sum, rest[0].size, rest[n - 1].size)) {
      sum += rest[n].size;
      n += 1;
    }
    const thick = (sum * scale) / short;
    let offset = 0;
    for (const item of rest.slice(0, n)) {
      const length = (item.size * scale) / thick;
      emit(item.id, item.size, box.w >= box.h ? { x: box.x, y: box.y + offset, w: thick, h: length } : { x: box.x + offset, y: box.y, w: length, h: thick });
      offset += length;
    }
    if (box.w >= box.h) {
      box.x += thick;
      box.w -= thick;
    } else {
      box.y += thick;
      box.h -= thick;
    }
    left -= sum;
    rest = rest.slice(n);
  }
}

function place(dir: number, owner: number, area: Area, depth: number, out: Tile[]) {
  const items = nodes[dir].children.map((id) => ({ id, size: nodes[id].size })).filter((item) => item.size > 0);
  items.sort((a, b) => b.size - a.size || a.id - b.id);
  const total = items.reduce((sum, item) => sum + item.size, 0);
  if (!total) return;
  const scale = (area.w * area.h) / total;
  const visible = items.filter((item) => item.size * scale >= 16);
  const merged = total - visible.reduce((sum, item) => sum + item.size, 0);
  if (merged > 0) {
    const at = visible.findIndex((item) => item.size < merged);
    visible.splice(at < 0 ? visible.length : at, 0, { id: -1, size: merged });
  }
  const first = out.length;
  squarify(visible, area, (id, size, rect) => {
    const node = id < 0 ? null : nodes[id];
    const enter = node?.dir ? chainEnd(id) : id;
    const names: string[] = [];
    for (let cursor = enter; node?.dir && cursor !== id; cursor = nodes[cursor].parent) names.unshift(nodes[cursor].name);
    out.push({
      id,
      parent: owner,
      enter,
      ...rect,
      depth,
      size,
      name: node ? [node.name, ...names].join(" › ") : "",
      dir: Boolean(node?.dir),
      kind: node ? (node.dir ? dominant(id) : node.kind) : dominant(dir),
      unreadable: Boolean(node?.incomplete),
      modified: id < 0 ? 0 : stamp(id),
    });
  });
  const last = out.length;
  for (let index = first; index < last; index += 1) {
    const tile = out[index];
    if (!tile.dir || depth >= 2) continue;
    const inner = { x: tile.x + 2, y: tile.y + 20, w: tile.w - 4, h: tile.h - 22 };
    if (inner.w >= 4 && inner.h >= 4) place(tile.enter, tile.id, inner, depth + 1, out);
  }
}

export function mockBackend(): Backend {
  const progress: ((event: ScanProgress) => void)[] = [];
  const done: ((event: ScanDone) => void)[] = [];
  let generation = 0;
  const finished: ScanDone[] = [];
  const dupesProgress: ((event: DupesProgress) => void)[] = [];
  const dupesDone: ((generation: number) => void)[] = [];
  let dupes: Dupes | null = null;
  let dupesRun = 0;
  let dupesTimer: ReturnType<typeof setInterval> | undefined;
  const cleaner = mockCleaner();
  // Files moved to the Recycle Bin, by node id.
  const removed = new Set<number>();
  const folderOf = (id: number): string => {
    const parts: string[] = [];
    for (let at = nodes[id].parent; at >= 0; at = nodes[at].parent) parts.unshift(nodes[at].name.replace(/\\$/, ""));
    return parts.join("\\");
  };
  const guarded = (folder: string) => shielded.some((root) => (folder + "\\").toLowerCase().startsWith(root.replace(/\\?$/, "\\").toLowerCase()));
  const listed = () => ({ readable: true, folders: shielded.map((path) => ({ path, present: !path.startsWith("F:") })) });
  const shielded: string[] = ["D:\\가족사진", "F:\\백업"];
  const found = (id: number, drive: string): FoundFile => ({
    drive,
    id,
    name: nodes[id].name,
    path: `${folderOf(id)}\\${nodes[id].name}`,
    folder: folderOf(id),
    size: nodes[id].size,
    modified: stamp(id),
    kind: nodes[id].kind,
    protected: folderOf(id).includes("Windows") || folderOf(id).includes("AppData") || nodes[id].name.endsWith(".sys") || guarded(folderOf(id)),
    user_protected: guarded(folderOf(id)),
    synced: folderOf(id).includes("OneDrive"),
    document: nodes[id].kind === 3,
  });
  return {
    ...mockOrganizer(),
    ...mockPrograms(),
    ...mockStartup(),
    ...mockTune(),
    ...cleaner.api,
    filesRemove: async (_drive, _generation, ids, confirmed) => {
      const picked = ids.map((id) => found(id, ""));
      if (picked.some((file) => file.synced) && !confirmed.includes("synced")) throw new Error("synchronized files were not confirmed");
      if (picked.some((file) => file.document) && !confirmed.includes("documents")) throw new Error("documents were not confirmed");
      const allowed = ids.filter((id) => !found(id, "").protected);
      const bytes = allowed.reduce((sum, id) => sum + nodes[id].size, 0);
      const item = { ...removedItem("large", { ko: "", en: "" }, "recycle", allowed.length, bytes), refused: ids.length - allowed.length, paths: allowed.map((id) => `${folderOf(id)}\\${nodes[id].name}`) };
      cleaner.play("large", bytes, [item], () => allowed.forEach((id) => removed.add(id)));
    },
    dupesRemove: async (generation, revision, picks, confirmed) => {
      const result = dupes;
      if (!result || result.generation !== generation || result.revision !== revision) throw new Error("the list belongs to an older comparison");
      if (picks.some(({ group, files }) => files.length >= result.groups[group].files.length)) throw new Error("a group must keep one copy");
      const chosen = picks.flatMap(({ group, files: indices }) => indices.map((at) => result.groups[group].files[at]));
      if (chosen.some((file) => file.synced) && !confirmed.includes("synced")) throw new Error("synchronized files were not confirmed");
      if (chosen.some((file) => file.document) && !confirmed.includes("documents")) throw new Error("documents were not confirmed");
      const files = picks.reduce((sum, pick) => sum + pick.files.length, 0);
      const bytes = picks.reduce((sum, pick) => sum + result.groups[pick.group].size * pick.files.length, 0);
      const paths = picks.flatMap(({ group, files: indices }) => indices.map((at) => result.groups[group].files[at].path));
      cleaner.play("dupes", bytes, [{ ...removedItem("dupes", { ko: "", en: "" }, "recycle", files, bytes), paths }], () => {
        const groups = result.groups
          .map((group, index) => {
            const gone = picks.find((pick) => pick.group === index)?.files ?? [];
            const left = group.files.filter((_, at) => !gone.includes(at));
            return { ...group, files: left, reclaimable: group.size * (left.length - 1) };
          })
          .filter((group) => group.files.length > 1);
        dupes = { ...result, revision: result.revision + 1, groups, total_groups: groups.length, reclaimable: groups.reduce((sum, group) => sum + group.reclaimable, 0) };
      });
    },
    largeFiles: async (drive, within, kind, removableOnly) =>
      nodes
        .map((node, id) => ({ node, id }))
        .filter(({ id }) => {
          for (let at = id; at >= 0; at = nodes[at].parent) if (at === within) return true;
          return false;
        })
        .filter(({ node, id }) => !node.dir && !removed.has(id) && (kind === null || node.kind === kind) && !(removableOnly && found(id, drive).protected))
        .sort((a, b) => b.node.size - a.node.size)
        .slice(0, 500)
        .map(({ id }) => found(id, drive)),
    dupesStart: async (drives) => {
      dupesRun += 1;
      const current = dupesRun;
      clearInterval(dupesTimer);
      let step = 0;
      const total = 86 * GB;
      dupesTimer = setInterval(() => {
        step += 1;
        dupesProgress.forEach((handler) => handler({ generation: current, step: step < 3 ? 1 : 2, read_bytes: (Math.min(step, 12) / 12) * total, total_bytes: total, seconds: step * 0.15 }));
        if (step < 12 || new URLSearchParams(location.search).has("hold")) return;
        clearInterval(dupesTimer);
        const files = nodes.map((node, id) => ({ node, id })).filter(({ node }) => !node.dir).sort((a, b) => b.node.size - a.node.size);
        const copy = (id: number, folder: string, name?: string, synced = false): FoundFile => ({ ...found(id, drives[0]), folder, name: name ?? nodes[id].name, path: `${folder}\\${name ?? nodes[id].name}`, protected: false, synced });
        const groups: DupeGroup[] = [0, 3, 8, 14].map((at, index) => {
          const { id, node } = files[at];
          const members = [found(id, drives[0]), copy(id, "D:\\백업\\2025", `사본_${node.name}`)];
          if (index === 0) members.push(copy(id, "C:\\Users\\user\\Downloads", node.name.replace(".", " (1).")));
          if (index === 2) members.push(copy(id, "C:\\Users\\user\\OneDrive\\문서", undefined, true));
          return { size: node.size, reclaimable: node.size * (members.length - 1), kind: node.kind, files: members };
        });
        groups.sort((a, b) => b.reclaimable - a.reclaimable);
        dupes = { generation: current, revision: 0, drives, cancelled: false, skipped: 2, total_groups: groups.length, reclaimable: groups.reduce((sum, group) => sum + group.reclaimable, 0), groups, seconds: 1.8, finished_at: Date.now() };
        dupesDone.forEach((handler) => handler(current));
      }, 150);
      return current;
    },
    dupesCancel: async () => {
      clearInterval(dupesTimer);
      dupesDone.forEach((handler) => handler(dupesRun));
    },
    dupesResult: async () => dupes,
    onDupesProgress: async (handler) => {
      dupesProgress.push(handler);
      return () => dupesProgress.splice(dupesProgress.indexOf(handler), 1);
    },
    onDupesDone: async (handler) => {
      dupesDone.push(handler);
      return () => dupesDone.splice(dupesDone.indexOf(handler), 1);
    },
    about: async () => ({ version: "0.0.0", errors: false }),
    protectedList: async () => listed(),
    protectedAdd: async (path) => {
      if (shielded.some((root) => root.toLowerCase() === path.toLowerCase())) throw "listed";
      shielded.push(path);
      return listed();
    },
    protectedRemove: async (path) => {
      shielded.splice(shielded.findIndex((root) => root.toLowerCase() === path.toLowerCase()), 1);
      return listed();
    },
    protectedPick: async () => "D:\\작업\\2026",
    filesProtected: async (paths) => paths.map((path) => {
      const folder = path.slice(0, path.lastIndexOf("\\"));
      return [folder.includes("AppData") || guarded(folder), guarded(folder)];
    }),
    errorReport: async (text) => console.error(text),
    errorOpen: async () => {},
    drives: async () => [
      { root: "C:\\", label: "로컬 디스크", file_system: "NTFS", total_bytes: 476 * GB, free_bytes: 64 * GB, kind: "fixed" },
      { root: "D:\\", label: "데이터", file_system: "NTFS", total_bytes: 1800 * GB, free_bytes: 600 * GB, kind: "fixed" },
      { root: "G:\\", label: "백업", file_system: "exFAT", total_bytes: 931 * GB, free_bytes: 621 * GB, kind: "fixed" },
    ],
    scanStart: async (drive) => {
      generation += 1;
      const current = generation;
      const hold = new URLSearchParams(location.search).has("hold");
      let step = 0;
      const timer = setInterval(() => {
        step += 1;
        progress.forEach((handler) => handler({ generation: current, drive, files: step * 48_211, dirs: step * 6_120, bytes: step * 21.5 * GB, seconds: step * 0.1 }));
        if (step >= 6 && !hold) {
          clearInterval(timer);
          const event: ScanDone = {
            generation: current,
            drive,
            ok: true,
            cancelled: false,
            root: drive,
            files: countFiles(0),
            dirs: 14,
            bytes: nodes[0].size,
            cloud_only_bytes: 0,
            errors: 611,
            kind_bytes: [0.31, 0.1, 0, 0.03, 0.14, 0.21, 0.19, 0.02].map((share) => share * nodes[0].size),
            seconds: 0.6,
            finished_at: Date.now(),
          };
          finished.push(event);
          done.forEach((handler) => handler(event));
          // A progress event that arrives after the result, as can happen
          // with real event delivery; the screen must ignore it.
          setTimeout(() => progress.forEach((handler) => handler({ generation: current, drive, files: 1, dirs: 1, bytes: 1, seconds: 9.9 })), 30);
        }
      }, 100);
      return current;
    },
    scanCancel: async () => {},
    results: async () => finished,
    cleanable: async (_drive: string, within: number) =>
      [
      { id: nodes.findIndex((node) => node.name === "Chrome"), rule: "chrome.cache", name: { ko: "Chrome 캐시", en: "Chrome cache" }, path: "C:\\Users\\user\\AppData\\Chrome", size: 9.8 * GB, files: 48210, level: "safe" as const, whole: true },
      { id: nodes.findIndex((node) => node.name === "Temp"), rule: "temp", name: { ko: "임시 파일", en: "Temporary files" }, path: "C:\\Users\\user\\AppData\\Temp", size: 2.2 * GB, files: 12566, level: "safe" as const, whole: false },
      ].filter((item) => {
        // Kept when it lies at or below `within`, or when `within` lies in it.
        const inside = (id: number, top: number) => {
          for (let at = id; at >= 0; at = nodes[at].parent) {
            if (at === top) return true;
            if (at === 0) break;
          }
          return false;
        };
        return inside(item.id, within) || inside(within, item.id);
      }),
    overview: async () => ({
      top: [
        { id: 3, path: "Users\\user\\Videos", size: nodes[3].size, kind: 0 },
        { id: nodes.findIndex((node) => node.name === "Program Files"), path: "Program Files", size: 56 * GB, kind: 5 },
        { id: nodes.findIndex((node) => node.name === "Downloads"), path: "Users\\user\\Downloads", size: 26.7 * GB, kind: 4 },
        { id: nodes.findIndex((node) => node.name === "2025 여행"), path: "Users\\user\\Pictures\\2025 여행", size: 27 * GB, kind: 1 },
      ],
      growth: [
        { path: "Users\\user\\Videos", before: 62 * GB, after: 80.5 * GB },
        { path: "Users\\user\\AppData\\Chrome", before: 5.7 * GB, after: 9.8 * GB },
        { path: "Users\\user\\Downloads", before: 23.1 * GB, after: 26.7 * GB },
      ],
      previous_at: Date.now() - 14 * 86_400_000,
    }),
    treemap: async (_drive, root, width, height) => {
      const tiles: Tile[] = [];
      place(root, root, { x: 0, y: 0, w: width, h: height }, 0, tiles);
      return tiles;
    },
    children: async (_drive, id, limit) => {
      const ids = [...nodes[id].children].sort((a, b) => nodes[b].size - nodes[a].size);
      return { name: nodes[id].name, size: nodes[id].size, total: ids.length, entries: ids.slice(0, limit).map(entry) };
    },
    node: async (_drive, id) => {
      const crumbs = [];
      for (let cursor = id; cursor >= 0; cursor = nodes[cursor].parent) crumbs.unshift({ id: cursor, name: nodes[cursor].name });
      const name = nodes[id].name.toLowerCase();
      const advice =
        name === "pagefile.sys"
          ? { level: "protected" as const, reason: "system", rule: null, known: "page_file" }
          : name === "windows" || name === "program files"
            ? { level: "protected" as const, reason: name === "windows" ? "system" : "programs", rule: null, known: null }
            : name === "chrome"
              ? { level: "cleanable" as const, reason: null, rule: { ko: "Chrome 캐시", en: "Chrome cache" }, known: null }
              : name === "temp"
                ? { level: "partly" as const, reason: null, rule: { ko: "임시 파일", en: "Temporary files" }, known: null }
                : { level: crumbs.length > 2 ? ("personal" as const) : ("unknown" as const), reason: null, rule: null, known: null };
      return { entry: entry(id), advice, path: crumbs.length === 1 ? crumbs[0].name : crumbs.map((crumb) => crumb.name.replace(/\\$/, "")).join("\\"), crumbs };
    },
    onProgress: async (handler) => {
      progress.push(handler);
      return () => progress.splice(progress.indexOf(handler), 1);
    },
    onDone: async (handler) => {
      done.push(handler);
      return () => done.splice(done.indexOf(handler), 1);
    },
    onScanChanged: async () => () => {},
    reveal: async () => {},
    // Kept for the page to look at; nothing is written.
    exportCsv: async (name, text) => {
      (window as unknown as { exported?: { name: string; text: string } }).exported = { name, text };
      return `C:\\Users\\user\\Downloads\\${name}`;
    },
    updateCheck: async () => ({ version: "0.3.1", tag: "v0.3.1" }),
    updateOpen: async (tag) => {
      (window as unknown as { opened?: string }).opened = tag;
    },
    zoomSet: async (zoom) => {
      document.body.style.zoom = String(zoom / 0.9);
    },
    siteOpen: async (page) => {
      (window as unknown as { opened?: string }).opened = page;
    },
  };
}
