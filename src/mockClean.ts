// Stand-in for cache cleanup, removal and history, used only when the user
// interface runs in a plain browser during development.
import type { Backend, CleanItem, HistoryEntry, RemoveProgress, RemoveResult, RemoveSource, RemovedItem, RevertStep } from "./api";

const GB = 1024 ** 3;
const LOCAL = "C:\\Users\\user\\AppData\\Local";

function cache(id: string, ko: string, en: string, program: string, base: string, parts: [string, number, number][], running = false): CleanItem {
  const locations = parts.map(([folder, gigabytes, files], index) => ({ index, path: `${LOCAL}\\${base}\\${folder}`, bytes: Math.round(gigabytes * GB), files }));
  return {
    id,
    level: "safe",
    method: "delete",
    name: { ko, en },
    contents: { ko: "방문한 사이트의 이미지 · 스크립트 사본", en: "Copies of images and scripts from visited sites" },
    after: { ko: "사이트 첫 접속 느려짐 · 자동 재생성", en: "Sites load slower once; rebuilt automatically" },
    keeps: { ko: "로그인 · 비밀번호 · 방문 기록 · 북마크", en: "Sign-ins, passwords, history and bookmarks" },
    bytes: locations.reduce((sum, location) => sum + location.bytes, 0),
    files: locations.reduce((sum, location) => sum + location.files, 0),
    running: running ? [program] : [],
    locations,
  };
}

function plain(id: string, level: "safe" | "review", ko: string, en: string, path: string, gigabytes: number, files: number, texts: [string, string, string]): CleanItem {
  return {
    id,
    level,
    method: level === "safe" ? "delete" : "recycle",
    name: { ko, en },
    contents: { ko: texts[0], en: texts[0] },
    after: { ko: texts[1], en: texts[1] },
    keeps: { ko: texts[2], en: texts[2] },
    bytes: Math.round(gigabytes * GB),
    files,
    running: [],
    locations: [{ index: 0, path, bytes: Math.round(gigabytes * GB), files }],
  };
}

const RULES: CleanItem[] = [
  cache(
    "chrome.cache",
    "Chrome 캐시",
    "Chrome cache",
    "chrome.exe",
    "Google\\Chrome\\User Data",
    [
      ["Default\\Cache", 3.9, 31_020],
      ["Default\\Code Cache", 0.7, 8_114],
      ["Profile 1\\Cache", 1.6, 7_902],
      ["Profile 1\\Code Cache", 0.2, 1_174],
    ],
    true,
  ),
  cache("edge.cache", "Edge 캐시", "Edge cache", "msedge.exe", "Microsoft\\Edge\\User Data", [
    ["Default\\Cache", 1.9, 17_340],
    ["Default\\Code Cache", 0.4, 4_537],
  ]),
  cache("whale.cache", "웨일 캐시", "Whale cache", "whale.exe", "Naver\\Naver Whale\\User Data", [["Default\\Cache", 1.1, 9_402]]),
  plain("temp", "safe", "임시 파일", "Temporary files", `${LOCAL}\\Temp`, 7.1, 12_566, ["프로그램이 작업 중 만든 파일", "변화 없음", "최근 7일 파일 · 사용 중인 파일"]),
  plain("shader.cache", "safe", "그래픽 셰이더 캐시", "Graphics shader cache", `${LOCAL}\\D3DSCache`, 1.4, 3_120, ["게임 · 프로그램의 화면 처리 캐시", "게임 첫 실행 느려짐 · 자동 재생성", "게임 저장 파일 · 설정"]),
  plain("crash.dumps", "safe", "오류 덤프", "Crash dumps", `${LOCAL}\\CrashDumps`, 0.4, 12, ["프로그램 오류 시 저장된 메모리 기록", "변화 없음", "프로그램 · 설정"]),
  {
    id: "recycle.bin",
    level: "review",
    method: "delete",
    name: { ko: "휴지통", en: "Recycle Bin" },
    contents: { ko: "휴지통의 파일", en: "Files in the Recycle Bin" },
    after: { ko: "되돌릴 수 없음", en: "Cannot be undone" },
    keeps: { ko: "보호 폴더에서 온 항목 6", en: "6 items from protected folders" },
    bytes: Math.round(9.4 * GB),
    files: 208,
    running: [],
    locations: [
      { index: 0, path: "C:", bytes: Math.round(6.1 * GB), files: 162 },
      { index: 1, path: "D:", bytes: Math.round(3.3 * GB), files: 46 },
    ],
    cautions: [
      { documents: 12, document: "계약서.docx", restorable: 2 },
      { documents: 0, document: "", restorable: 0 },
    ],
  },
];

export interface MockCleaner {
  api: Pick<Backend, "cleanupScan" | "cleanupFiles" | "cleanupRun" | "removeCancel" | "onRemoveProgress" | "onRemoveDone" | "history" | "revertPlan" | "revertRun">;
  /** Plays a removal: progress events, then the result, which is also added to the history. */
  play(source: RemoveSource, bytes: number, items: RemovedItem[], after?: () => void): void;
}

export function removedItem(rule: string, name: { ko: string; en: string }, method: "delete" | "recycle", files: number, bytes: number): RemovedItem {
  return { rule, name_ko: name.ko, name_en: name.en, method, removed_files: files, removed_bytes: bytes, missing: 0, changed: 0, refused: 0, failed: 0, skipped_running: false, messages: [], paths: [] };
}

export function mockCleaner(): MockCleaner {
  const progress: ((event: RemoveProgress) => void)[] = [];
  const done: ((event: RemoveResult) => void)[] = [];
  // Locations that were cleaned, as `rule:index`.
  const cleaned = new Set<string>();
  let scan = 0;
  let cancelled = false;
  const day = 86_400_000;
  const entry = (id: string, source: HistoryEntry["source"], ago: number, rest: Partial<HistoryEntry>): HistoryEntry => ({ id, source, finished_at: Date.now() - ago, cancelled: false, removed_files: 0, removed_bytes: 0, items: [], ...rest });
  const history: HistoryEntry[] = [
    entry("m-dupes", "dupes", 2 * 3_600_000, {
      removed_files: 3,
      removed_bytes: 14.8 * GB,
      items: [{ ...removedItem("dupes", { ko: "", en: "" }, "recycle", 3, 14.8 * GB), paths: ["D:\\영상\\사본\\제주여행.mp4", "D:\\영상\\사본\\생일.mp4", "C:\\Users\\user\\Downloads\\설치파일.zip"] }],
      revert: { open: 3, restored: 0, given_up: 0 },
    }),
    entry("m-startup", "startup", 3 * 3_600_000, { names: ["KakaoTalk", "Discord"], revert: { open: 2, restored: 0, given_up: 0 } }),
    entry("m-organize", "organize", 5 * 3_600_000, { moves: 18, folders: 2, revert: { open: 20, restored: 0, given_up: 0 } }),
    entry("m-cleanup", "cleanup", day, {
      removed_files: 46_977,
      removed_bytes: 12.3 * GB,
      items: [removedItem("temp", { ko: "임시 파일", en: "Temporary files" }, "delete", 16_572, 7.2 * GB), { ...removedItem("edge.cache", { ko: "Edge 캐시", en: "Edge cache" }, "delete", 30_405, 5.1 * GB), failed: 3 }],
    }),
    entry("m-large", "large", day + 3_600_000, {
      interrupted: true,
      removed_files: 4,
      removed_bytes: 2.8 * GB,
      items: [{ ...removedItem("large", { ko: "", en: "" }, "recycle", 4, 2.8 * GB), paths: ["D:\\영상\\녹화_0412.mp4", "C:\\Users\\user\\Downloads\\강의자료.zip", "D:\\영상\\녹화_0410.mp4", "D:\\작업\\메모.zip"] }],
      revert: { open: 4, restored: 0, given_up: 0 },
    }),
    entry("m-uninstall", "uninstall", 2 * day, { names: ["예시 쇼핑 도우미"] }),
    entry("m-tune", "tune", 2 * day + 1_800_000, { names: ["windowAnimation", "dragContents"], revert: { open: 2, restored: 0, given_up: 0 } }),
    entry("m-startup-old", "startup", 3 * day, { names: ["Steam"], revert: { open: 0, restored: 1, given_up: 0 } }),
    entry("m-cleanup-old", "cleanup", 6 * day, {
      removed_files: 40_211,
      removed_bytes: 11.3 * GB,
      items: [removedItem("temp", { ko: "임시 파일", en: "Temporary files" }, "delete", 9_806, 6.2 * GB), { ...removedItem("edge.cache", { ko: "Edge 캐시", en: "Edge cache" }, "delete", 30_405, 5.1 * GB), failed: 3 }],
    }),
  ];
  // What each entry can take back, as the real side keeps it.
  const step = (index: number, kind: RevertStep["kind"], name: string, place: string, bytes: number | null, status: RevertStep["status"] = "ready"): RevertStep => ({ index, kind, name, place, bytes, status });
  const steps: Record<string, RevertStep[]> = {
    "m-dupes": [step(0, "recycled", "제주여행.mp4", "D:\\영상\\사본", 9.6 * GB), step(1, "recycled", "생일.mp4", "D:\\영상\\사본", 4.1 * GB), step(2, "recycled", "설치파일.zip", "C:\\Users\\user\\Downloads", 1.1 * GB)],
    "m-large": [step(0, "recycled", "녹화_0412.mp4", "D:\\영상", 1.4 * GB), step(1, "recycled", "강의자료.zip", "C:\\Users\\user\\Downloads", 700 * 1024 ** 2), step(2, "recycled", "녹화_0410.mp4", "D:\\영상", 450 * 1024 ** 2, "gone"), step(3, "recycled", "메모.zip", "D:\\작업", 250 * 1024 ** 2, "occupied")],
    "m-startup": [step(0, "startup", "KakaoTalk", "", null), step(1, "startup", "Discord", "", null)],
    "m-tune": [step(0, "tune", "windowAnimation", "", null), step(1, "tune", "dragContents", "", null, "changed")],
    "m-organize": [
      ...Array.from({ length: 18 }, (_, at) => step(at, "moved", `사진_${String(at + 1).padStart(2, "0")}.jpg`, "C:\\Users\\user\\Downloads", null, at === 17 ? "changed" : "ready")),
      step(18, "folder", "2026 여행", "D:\\사진", null),
      step(19, "folder", "정리", "D:\\사진", null),
    ],
  };
  const revertApi: Pick<Backend, "revertPlan" | "revertRun"> = {
    revertPlan: async (id) => (steps[id] ?? []).map((one) => ({ ...one })),
    revertRun: async (id, picked) => {
      const all = steps[id] ?? [];
      let restored = 0;
      const not: RevertStep[] = [];
      for (const one of all.filter((one) => picked.includes(one.index))) {
        if (one.status === "ready") {
          one.status = "done";
          restored += 1;
        } else not.push(one);
      }
      const found = history.find((one) => one.id === id);
      if (found?.revert) {
        const open = all.filter((one) => one.status !== "done" && one.status !== "gone").length;
        steps[id] = all.filter((one) => one.status !== "done");
        found.revert = { open, restored: found.revert.restored + restored, given_up: all.filter((one) => one.status === "gone").length };
      }
      return { restored, not };
    },
  };

  const found = (): CleanItem[] =>
    RULES.map((rule) => {
      const locations = rule.locations.filter((location) => !cleaned.has(`${rule.id}:${location.index}`));
      return { ...rule, locations, bytes: locations.reduce((sum, location) => sum + location.bytes, 0), files: locations.reduce((sum, location) => sum + location.files, 0) };
    }).filter((rule) => rule.locations.length > 0);

  const play: MockCleaner["play"] = (source, bytes, items, after) => {
    cancelled = false;
    let step = 0;
    const steps = new URLSearchParams(location.search).has("hold") ? Number.MAX_SAFE_INTEGER : 8;
    const timer = setInterval(() => {
      step += 1;
      const share = Math.min(step, 8) / 8;
      progress.forEach((handler) => handler({ source, files: Math.round(items.reduce((sum, item) => sum + item.removed_files, 0) * share), bytes: Math.round(bytes * share) }));
      if (step < steps && !cancelled) return;
      clearInterval(timer);
      after?.();
      const result: RemoveResult = {
        source,
        finished_at: Date.now(),
        cancelled,
        removed_files: items.reduce((sum, item) => sum + item.removed_files, 0),
        removed_bytes: items.reduce((sum, item) => sum + item.removed_bytes, 0),
        items,
      };
      history.unshift({ ...result, id: `m-${Date.now()}` });
      done.forEach((handler) => handler(result));
      // A progress event after the result, as real event delivery can produce.
      setTimeout(() => progress.forEach((handler) => handler({ source, files: 1, bytes: 1 })), 30);
    }, 150);
  };

  return {
    play,
    api: {
      cleanupScan: async () => {
        await new Promise((resolve) => setTimeout(resolve, 350));
        scan += 1;
        return { scan, items: found() };
      },
      cleanupFiles: async (rule, index, offset, limit) => {
        const location = RULES.find((item) => item.id === rule)?.locations[index];
        if (!location) throw new Error("unknown location");
        const total = location.files;
        const files = [];
        for (let at = offset; at < Math.min(total, offset + limit); at += 1) {
          files.push({ path: `${location.path}\\${at % 7 === 0 ? "sub\\" : ""}f_${String(at).padStart(6, "0")}`, size: Math.round((location.bytes / total) * (2 - at / total)) });
        }
        return { total, files };
      },
      cleanupRun: async (id, selection, confirmed = []) => {
        if (id !== scan) throw new Error("the selection belongs to an older scan");
        const bin = selection.find(({ rule }) => rule === "recycle.bin");
        const marks = bin ? bin.locations.map((index) => RULES.find((item) => item.id === "recycle.bin")?.cautions?.[index]) : [];
        if (marks.some((one) => one && one.documents > 0) && !confirmed.includes("documents")) throw new Error("unconfirmed");
        if (marks.some((one) => one && one.restorable > 0) && !confirmed.includes("history")) throw new Error("unconfirmed");
        scan += 1;
        const items = selection.map(({ rule, locations }) => {
          const item = RULES.find((other) => other.id === rule)!;
          const chosen = item.locations.filter((location) => locations.includes(location.index));
          const result = removedItem(item.id, item.name, item.method, chosen.reduce((sum, location) => sum + location.files, 0) - 4, chosen.reduce((sum, location) => sum + location.bytes, 0));
          if (item.id === "recycle.bin") return { ...result, removed_files: result.removed_files + 4 };
          return item.running.length > 0 ? { ...result, removed_files: 0, removed_bytes: 0, skipped_running: true } : { ...result, failed: 4 };
        });
        play(
          "cleanup",
          items.reduce((sum, item) => sum + item.removed_bytes, 0),
          items,
          () => {
            for (const { rule, locations } of selection) {
              if (RULES.find((item) => item.id === rule)?.running.length) continue;
              for (const index of locations) cleaned.add(`${rule}:${index}`);
            }
          },
        );
      },
      removeCancel: async () => {
        cancelled = true;
      },
      onRemoveProgress: async (handler) => {
        progress.push(handler);
        return () => progress.splice(progress.indexOf(handler), 1);
      },
      onRemoveDone: async (handler) => {
        done.push(handler);
        return () => done.splice(done.indexOf(handler), 1);
      },
      history: async () => ({ entries: history.map((one) => ({ ...one })), damaged: 0 }),
      ...revertApi,
    },
  };
}
