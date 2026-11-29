// Stand-in for cache cleanup, removal and history, used only when the user
// interface runs in a plain browser during development.
import type { Backend, CleanItem, RemoveProgress, RemoveResult, RemoveSource, RemovedItem } from "./api";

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
  plain("downloads.old", "review", "다운로드 · 90일 지난 파일", "Downloads older than 90 days", "C:\\Users\\user\\Downloads", 19.6, 213, ["내려받은 지 90일 지난 파일", "휴지통 이동 · 복원 가능", "폴더 · 최근 90일 파일"]),
];

export interface MockCleaner {
  api: Pick<Backend, "cleanupScan" | "cleanupFiles" | "cleanupRun" | "removeCancel" | "onRemoveProgress" | "onRemoveDone" | "history">;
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
  const history: RemoveResult[] = [
    {
      source: "cleanup",
      finished_at: Date.now() - 6 * 86_400_000,
      cancelled: false,
      removed_files: 40_211,
      removed_bytes: 11.3 * GB,
      items: [removedItem("temp", { ko: "임시 파일", en: "Temporary files" }, "delete", 9_806, 6.2 * GB), { ...removedItem("edge.cache", { ko: "Edge 캐시", en: "Edge cache" }, "delete", 30_405, 5.1 * GB), failed: 3 }],
    },
    {
      source: "dupes",
      finished_at: Date.now() - 20 * 86_400_000,
      cancelled: false,
      removed_files: 2,
      removed_bytes: 14.8 * GB,
      items: [{ ...removedItem("dupes", { ko: "", en: "" }, "recycle", 2, 14.8 * GB), paths: ["C:\\Users\\user\\Downloads\\여행 편집본 (1).mp4", "D:\\백업\\2025\\최종_여행.mp4"] }],
    },
  ];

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
      history.unshift(result);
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
      cleanupRun: async (id, selection) => {
        if (id !== scan) throw new Error("the selection belongs to an older scan");
        scan += 1;
        const items = selection.map(({ rule, locations }) => {
          const item = RULES.find((other) => other.id === rule)!;
          const chosen = item.locations.filter((location) => locations.includes(location.index));
          const result = removedItem(item.id, item.name, item.method, chosen.reduce((sum, location) => sum + location.files, 0) - 4, chosen.reduce((sum, location) => sum + location.bytes, 0));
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
      history: async () => history,
    },
  };
}
