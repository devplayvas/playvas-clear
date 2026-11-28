// Automated self-test of laboratory builds. Started with
// `--selftest <directory> --selftest-out <file>`, the application scans the
// directory through the real command interface while its window stays hidden,
// writes a report and quits.
import { backend } from "./api";
import type { ScanDone } from "./api";
import { paintTiles } from "./views/Treemap";

async function best(run: () => Promise<void> | void, rounds = 7): Promise<number> {
  let fastest = Number.MAX_VALUE;
  for (let round = 0; round < rounds; round += 1) {
    const started = performance.now();
    await run();
    fastest = Math.min(fastest, performance.now() - started);
  }
  return Number(fastest.toFixed(2));
}

export async function runSelftestIfRequested(): Promise<boolean> {
  const { invoke } = await import("@tauri-apps/api/core");
  const directory = await invoke<string | null>("selftest_config");
  if (!directory) return false;

  const report: Record<string, unknown> = {
    directory,
    userAgent: navigator.userAgent,
    pixelRatio: window.devicePixelRatio,
  };
  try {
    const api = await backend;
    const drives = await api.drives();
    report.drives = drives.map((drive) => ({
      root: drive.root,
      fileSystem: drive.file_system,
      kind: drive.kind,
      hasSize: drive.total_bytes > 0,
    }));

    let progressEvents = 0;
    const stopProgress = await api.onProgress(() => {
      progressEvents += 1;
    });
    const done = await new Promise<ScanDone>((resolve) => {
      void api.onDone(resolve).then(() => api.scanStart(directory));
    });
    stopProgress();
    report.scan = done;
    report.progressEvents = progressEvents;

    const [width, height] = [1160, 720];
    const root = await api.node(directory, 0);
    const list = await api.children(directory, 0, 300);
    let tiles = await api.treemap(directory, 0, width, height);
    report.root = { path: root.path, size: root.entry.size, files: root.entry.files, crumbs: root.crumbs.length };
    report.children = {
      total: list.total,
      returned: list.entries.length,
      sortedBySize: list.entries.every((item, index) => index === 0 || list.entries[index - 1].size >= item.size),
    };
    report.tiles = tiles.length;
    report.maxDepth = Math.max(...tiles.map((tile) => tile.depth));
    report.collapsedChains = tiles.filter((tile) => tile.enter !== tile.id).length;
    report.tilesInsideArea = tiles.every(
      (tile) => tile.x >= -0.01 && tile.y >= -0.01 && tile.x + tile.w <= width + 0.01 && tile.y + tile.h <= height + 0.01,
    );
    report.treemapFetchMs = await best(async () => {
      tiles = await api.treemap(directory, 0, width, height);
    });

    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    document.body.appendChild(canvas);
    const context = canvas.getContext("2d");
    if (!context) throw new Error("no 2d context");
    report.paintMs = await best(() => {
      paintTiles(context, tiles, width, height);
      context.getImageData(0, 0, 1, 1); // forces the drawing to finish
    }, 15);
    report.paintedPixel = Array.from(context.getImageData(40, 40, 1, 1).data);

    const folder = list.entries.find((item) => item.dir && item.size > 0);
    if (folder) {
      const inside = await api.node(directory, folder.id);
      const insideTiles = await api.treemap(directory, folder.id, width, height);
      report.folder = {
        crumbs: inside.crumbs.length,
        pathInsideRoot: inside.path.startsWith(root.path.replace(/\\$/, "")),
        tiles: insideTiles.length,
      };
    }
    report.storedResults = (await api.results()).map((result) => result.drive);
    report.unknownDriveRejected = await api.node("no-such-drive", 0).then(
      () => false,
      () => true,
    );
    report.unknownIdRejected = await api.node(directory, 4_000_000_000).then(
      () => false,
      () => true,
    );
    report.ok = true;
  } catch (error) {
    report.ok = false;
    report.error = String(error);
  }
  await invoke("selftest_done", { report: JSON.stringify(report, null, 2) });
  return true;
}
