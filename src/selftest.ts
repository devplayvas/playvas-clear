// Automated self-test of laboratory builds. Started with
// `--selftest <directory> --selftest-out <file>`, the application scans the
// directory through the real command interface while its window stays hidden,
// writes a report and quits.
import { backend } from "./api";
import type { Backend, RemoveResult, RemoveSource, ScanDone } from "./api";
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

/** Which self-test, if any, the application was started for. */
export async function requestedMode(): Promise<"none" | "commands" | "ui" | "clean"> {
  const { invoke } = await import("@tauri-apps/api/core");
  if (!(await invoke<string | null>("selftest_config"))) return "none";
  if (await invoke<boolean>("selftest_clean")) return "clean";
  return (await invoke<boolean>("selftest_ui")) ? "ui" : "commands";
}

/** Starts a removal and waits for its result. */
async function removal(api: Backend, source: RemoveSource, start: () => Promise<void>): Promise<RemoveResult> {
  let settle: (result: RemoveResult) => void = () => {};
  const finished = new Promise<RemoveResult>((resolve) => {
    settle = resolve;
  });
  const stop = await api.onRemoveDone((event) => {
    if (event.source === source) settle(event);
  });
  try {
    await start();
    return await finished;
  } finally {
    stop();
  }
}

const rejected = (run: Promise<unknown>) => run.then(() => "accepted", (reason) => String(reason));

export async function runCommandSelftest(): Promise<boolean> {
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

    // Large files and duplicates of the scanned directory.
    const largest = await api.largeFiles(directory, null);
    report.largest = largest.slice(0, 4).map((item) => `${item.name}: ${item.size}`);
    report.largestSorted = largest.every((item, index) => index === 0 || largest[index - 1].size >= item.size);
    report.largestImages = (await api.largeFiles(directory, 1)).length;
    let dupesProgress = 0;
    const stopDupes = await api.onDupesProgress(() => {
      dupesProgress += 1;
    });
    await new Promise<void>((resolve) => {
      void api.onDupesDone(() => resolve()).then(() => api.dupesStart([directory], 1));
    });
    stopDupes();
    const dupes = await api.dupesResult();
    report.dupes = dupes && {
      groups: dupes.total_groups,
      reclaimable: dupes.reclaimable,
      skipped: dupes.skipped,
      cancelled: dupes.cancelled,
      members: dupes.groups.map((group) => group.files.map((item) => item.name).sort()),
      seconds: Number(dupes.seconds.toFixed(2)),
    };
    report.dupesProgressEvents = dupesProgress;

    // The folder organizer, inside the scanned sample directory only.
    const base = directory.replace(/\\$/, "");
    const walk = async (path: string): Promise<string[]> => {
      const found: string[] = [];
      for (const item of (await api.orgList(path)).items) {
        found.push(`${item.path.slice(base.length)}${item.dir ? "\\" : ` (${item.size})`}`);
        if (item.dir) found.push(...(await walk(item.path)));
      }
      return found.sort();
    };
    const code = (run: Promise<unknown>) => run.then(() => "ok", (reason) => String(reason));
    const before = await walk(base);
    const places = await api.orgPlaces();
    const made = await api.orgNewFolder(base, "sorted");
    const first = await api.orgMove([`${base}\\video.mp4`, `${base}\\archive.zip`, `${base}\\photos`], made.path, false, null);
    const renamed = await api.orgRename(`${base}\\docs\\video copy.mp4`, "video.mp4");
    const second = await api.orgMove([renamed.path], made.path, false, null);
    const third = await api.orgMove(second.conflicts, made.path, true, second.step);
    const changed = await walk(base);
    const undone = await api.orgUndo(true);
    const after = await walk(base);
    report.organizer = {
      places: places.map((place) => place.key),
      entries: before.length,
      newFolder: made.path.slice(base.length),
      moved: first.moved.length,
      refused: first.refused,
      conflicts: second.conflicts.length,
      keptBoth: third.moved.map((path) => path.slice(base.length)),
      sameStep: third.step === second.step,
      summaryBeforeUndo: third.summary,
      changedWhileDone: changed.join("|") !== before.join("|"),
      invalidName: await code(api.orgRename(`${base}\\docs\\deep\\note.pdf`, "a:b.pdf")),
      nameTaken: await code(api.orgRename(`${base}\\docs\\deep\\note.pdf`, "other.mp4")),
      intoItself: (await api.orgMove([`${base}\\docs`], `${base}\\docs\\deep`, false, null)).refused.map((item) => item.reason),
      missingFolder: await code(api.orgList(`${base}\\no-such-folder`)),
      restored: undone.restored,
      notRestored: undone.failed,
      summaryAfterUndo: undone.summary,
      sameAsBefore: after.join("|") === before.join("|"),
    };
    // Removing files picked from the lists. Everything removed lies in the
    // sample directory or in the made-up profile, and is taken back out of
    // the Recycle Bin at the end.
    const sandbox = await invoke<string | null>("selftest_sandbox");
    // Never on anything but the sample tree this run created.
    if (sandbox && !/\\playvas-clear-selftest\\sample\\?$/i.test(directory)) throw new Error("removal is only tested on the sample tree");
    if (sandbox) {
      const recycled: string[] = [];
      const names = async (path: string) => (await api.orgList(path)).items.map((item) => item.name).sort();
      let removeProgress = 0;
      const stopRemoveProgress = await api.onRemoveProgress(() => {
        removeProgress += 1;
      });

      const other = largest.find((item) => item.name === "other.mp4");
      const aFolder = list.entries.find((item) => item.dir);
      if (!other || !aFolder) throw new Error("sample files are missing");
      const large = await removal(api, "large", () => api.filesRemove(directory, done.generation, [other.id, other.id]));
      recycled.push(...large.items.flatMap((item) => item.paths));
      report.removeLarge = {
        olderScan: await rejected(api.filesRemove(directory, done.generation + 1000, [other.id])),
        folder: await rejected(api.filesRemove(directory, done.generation, [aFolder.id])),
        unknownId: await rejected(api.filesRemove(directory, done.generation, [4_000_000_000])),
        nothing: await rejected(api.filesRemove(directory, done.generation, [])),
        result: { files: large.removed_files, bytes: large.removed_bytes, cancelled: large.cancelled, items: large.items.map((item) => `${item.rule}/${item.method}`) },
        stillListed: (await api.largeFiles(directory, null)).some((item) => item.id === other.id),
        folderAfter: await names(`${base}\\docs\\deep`),
        again: await removal(api, "large", () => api.filesRemove(directory, done.generation, [other.id])).then((result) => `${result.removed_files} removed, ${result.items[0]?.missing} missing`),
      };

      const group = dupes?.groups.findIndex((item) => item.files.some((file) => file.name === "video copy.mp4")) ?? -1;
      if (!dupes || group < 0) throw new Error("the sample duplicate was not found");
      const copy = dupes.groups[group].files.findIndex((file) => file.name === "video copy.mp4");
      const everyCopy = await rejected(api.dupesRemove(dupes.generation, dupes.revision, [{ group, files: dupes.groups[group].files.map((_, at) => at) }]));
      const copies = await removal(api, "dupes", () => api.dupesRemove(dupes.generation, dupes.revision, [{ group, files: [copy] }]));
      recycled.push(...copies.items.flatMap((item) => item.paths));
      const afterCopies = await api.dupesResult();
      report.removeDupes = {
        everyCopy,
        olderResult: await rejected(api.dupesRemove(dupes.generation + 1000, dupes.revision, [{ group, files: [copy] }])),
        unknownGroup: await rejected(api.dupesRemove(dupes.generation, dupes.revision, [{ group: 99, files: [0] }])),
        result: { files: copies.removed_files, bytes: copies.removed_bytes },
        revisions: [dupes.revision, afterCopies?.revision],
        oldRevision: await rejected(api.dupesRemove(dupes.generation, dupes.revision, [{ group, files: [copy] }])),
        groupsAfter: afterCopies?.total_groups,
        reclaimableAfter: afterCopies?.reclaimable,
        docsAfter: await names(`${base}\\docs`),
        topAfter: (await names(base)).includes("video.mp4"),
      };

      // Disk cleanup against the made-up profile.
      const found = await api.cleanupScan();
      const chosen = found.items.filter((item) => item.running.length === 0);
      const pages = await api.cleanupFiles(chosen[0].id, chosen[0].locations[0].index, 0, 3);
      const cleaned = await removal(api, "cleanup", () =>
        api.cleanupRun(
          found.scan,
          chosen.map((item) => ({ rule: item.id, locations: item.locations.map((location) => location.index) })),
        ),
      );
      recycled.push(`${sandbox}\\Users\\me\\Downloads\\old-setup.exe`);
      report.cleanup = {
        found: found.items.map((item) => `${item.id} ${item.level}/${item.method} files=${item.files} locations=${item.locations.length}${item.running.length ? " running" : ""}`),
        filePage: `${pages.files.length}/${pages.total}`,
        usedScan: await rejected(api.cleanupRun(found.scan, [{ rule: chosen[0].id, locations: [0] }])),
        result: cleaned.items.map((item) => `${item.rule} ${item.method} removed=${item.removed_files} failed=${item.failed} refused=${item.refused} changed=${item.changed}${item.skipped_running ? " skipped" : ""}`),
        freed: cleaned.removed_bytes,
        foundAfter: (await api.cleanupScan()).items.filter((item) => item.running.length === 0).map((item) => `${item.id} files=${item.files}`),
      };
      stopRemoveProgress();
      report.removeProgressEvents = removeProgress;
      report.history = (await api.history()).map((entry) => `${entry.source} files=${entry.removed_files}`);
      report.restoredFromRecycleBin = `${await invoke<number>("lab_restore", { paths: recycled })}/${recycled.length}`;
    }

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

const pause = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds));

/**
 * Drives the real user interface: selects the drive, presses the scan
 * button and follows the screen until the result is shown. A heartbeat is
 * written while it runs, so a user interface that stops responding leaves a
 * trace of where it stopped.
 */
export async function runUiSelftest(): Promise<void> {
  const { invoke } = await import("@tauri-apps/api/core");
  const drive = (await invoke<string | null>("selftest_config")) ?? "";
  const started = performance.now();
  const seconds = () => ((performance.now() - started) / 1000).toFixed(1);
  const errors: string[] = [];
  window.addEventListener("error", (event) => errors.push(`error: ${event.message}`));
  window.addEventListener("unhandledrejection", (event) => errors.push(`rejection: ${String(event.reason)}`));
  const text = (selector: string) => document.querySelector(selector)?.textContent?.replace(/\s+/g, " ").trim() ?? "";
  const beat = (note: string) => void invoke("selftest_beat", { line: `${seconds()}s ${note}` });
  const waitFor = async (selector: string, limit: number) => {
    const deadline = performance.now() + limit;
    while (performance.now() < deadline) {
      if (document.querySelector(selector)) return true;
      await pause(50);
    }
    return false;
  };
  const press = (element: Element | null | undefined) => {
    if (!element) return false;
    element.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    return true;
  };

  const menu = (...labels: string[]) => [...document.querySelectorAll(".side a")].find((element) => labels.some((label) => element.textContent?.includes(label)));
  const report: Record<string, unknown> = { mode: "ui", drive };
  const pulse = setInterval(() => beat(`alive | ${text(".scanning") || text(".crumbrow").slice(0, 80) || "idle"}`), 500);
  try {
    report.homeShown = await waitFor(".home .mini", 10_000);
    report.titleBar = Boolean(document.querySelector(".tbar"));
    report.homeDriveButtons = document.querySelectorAll(".home .mini .btn.compact").length;
    press(menu("용량 분석", "Disk usage"));
    report.overviewShown = await waitFor(".drivecard", 10_000);
    const tab = [...document.querySelectorAll(".seg span")].find((element) => element.textContent?.startsWith(drive.replace(/\\$/, "")));
    report.driveTabPressed = press(tab);
    await pause(200);
    report.scanPressed = press(document.querySelector(".btn.pri.large"));
    beat("scan pressed");

    const samples = new Set<string>();
    const deadline = performance.now() + 150_000;
    while (performance.now() < deadline && !document.querySelector(".treemap canvas")) {
      const line = text(".scanning");
      if (line) samples.add(line);
      await pause(50);
    }
    report.progressTextsSeen = samples.size;
    report.lastProgressText = [...samples].pop() ?? "";
    report.resultShown = Boolean(document.querySelector(".treemap canvas"));
    report.resultAfterSeconds = Number(seconds());
    beat(`result shown: ${String(report.resultShown)}`);

    if (report.resultShown) {
      await pause(600);
      report.crumbs = text(".crumb");
      report.summary = text(".crumbrow .tag");
      report.rows = document.querySelectorAll(".list .it").length;
      report.unreadableRows = document.querySelectorAll(".list .it .tag.lock").length;
      const canvas = document.querySelector<HTMLCanvasElement>(".treemap canvas");
      report.canvas = canvas ? [canvas.width, canvas.height] : null;

      const firstFolder = [...document.querySelectorAll(".list .it")].find((row) => row.querySelector(".dot.dir"));
      press(firstFolder);
      await pause(200);
      report.rowSelected = Boolean(document.querySelector(".list .it.on"));
      report.detail = text(".info .nm");
      report.pickedInPath = [...document.querySelectorAll(".crumb .picked")].map((element) => element.textContent ?? "");
      report.listHeaderWhileSelected = text(".side2 .hd b");
      firstFolder?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await pause(500);
      report.crumbsAfterOpen = text(".crumb");
      report.rowsAfterOpen = document.querySelectorAll(".list .it").length;
      press(document.querySelector(".btn.icon"));
      await pause(400);
      report.crumbsAfterUp = text(".crumb");

      // Advice for well-known entries and the folders cleanup rules cover.
      const api = await backend;
      const advised: Record<string, string> = {};
      for (const row of (await api.children(drive, 0, 40)).entries) {
        const info = await api.node(drive, row.id);
        advised[row.name] = [info.advice.level, info.advice.reason, info.advice.known].filter(Boolean).join("/");
      }
      report.advice = advised;
      const cleanable = await api.cleanable(drive, 0);
      report.cleanable = cleanable.map((item) => `${item.name.en}${item.whole ? "" : " (partly)"}: ${Math.round(item.size / 1048576)} MB`);
      report.cleanableChip = text(".crumbrow .tag.safe");
      // Narrowed to a folder, the result is a subset of that of the drive.
      const users = (await api.children(drive, 0, 40)).entries.find((item) => item.name.toLowerCase() === "users");
      if (users) {
        const inside = await api.cleanable(drive, users.id);
        report.cleanableInUsers = inside.length;
        report.cleanableNarrowed = inside.length <= cleanable.length && inside.every((item) => cleanable.some((all) => all.id === item.id));
      }
      const colour = [...document.querySelectorAll(".stagebar .seg")].pop()?.querySelectorAll("span")[1];
      press(colour);
      await pause(300);
      report.ageLegend = document.querySelectorAll(".ages i").length;
      press([...document.querySelectorAll(".stagebar .seg")].pop()?.querySelectorAll("span")[0]);
      const modified = (await api.children(drive, 0, 40)).entries.map((item) => item.modified);
      report.modifiedKnown = `${modified.filter((value) => value > 0).length}/${modified.length}`;
      report.usage = text(".usage");
      press([...document.querySelectorAll(".stagebar .seg span")][1]);
      report.tableShown = await waitFor(".frow", 5_000);
      report.tableRows = document.querySelectorAll(".frow").length;
      press([...document.querySelectorAll(".stagebar .seg span")][2]);
      report.kindRows = (await waitFor(".kindrow", 5_000)) ? document.querySelectorAll(".kindrow").length : 0;
      press([...document.querySelectorAll(".stagebar .seg span")][0]);
      await pause(300);

      // A deep path must not push the rest of the row around.
      const rowHeight = () => Math.round(document.querySelector(".crumbrow")?.getBoundingClientRect().height ?? 0);
      const shallowRow = rowHeight();
      for (let level = 0; level < 7; level += 1) {
        const folder = [...document.querySelectorAll(".list:not([hidden]) .it")].find((row) => row.querySelector(".dot.dir"));
        if (!folder) break;
        folder.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
        await pause(350);
      }
      report.deepCrumbs = [...document.querySelectorAll(".crumb span")].map((element) => element.textContent ?? "");
      report.rowHeights = [shallowRow, rowHeight()];
      report.overflowing = document.documentElement.scrollWidth > window.innerWidth;
      report.statusBar = text(".statusbar");
      for (let step = 0; step < 3; step += 1) {
        press(document.querySelector(".crumbrow .btn.icon"));
        await pause(250);
      }
      report.crumbsAfterBackThrice = text(".crumb");

      // Home and back: the result must still be there.
      press(menu("홈", "Home"));
      report.homeAfterScan = await waitFor(".home .pair", 8_000);
      await pause(400);
      report.homeTopFolders = [...document.querySelectorAll(".home .cul .path")].map((element) => element.textContent ?? "");
      report.homeGrowth = text(".home .pair .box:nth-child(2)").slice(0, 200);
      report.homeLegend = document.querySelectorAll(".home .legend span").length;
      press(document.querySelector(".home .cul"));
      await waitFor(".treemap canvas", 5_000);
      await pause(400);
      report.crumbsAfterHomeJump = text(".crumb");
      press(menu("홈", "Home"));
      await pause(300);
      press(menu("용량 분석", "Disk usage"));
      await pause(400);
      report.resultKeptAfterOtherScreen = Boolean(document.querySelector(".treemap canvas")) && text(".crumb") === report.crumbsAfterHomeJump;
    }
    if (report.resultShown) {
      // Large files, duplicates, and the back button of the mouse.
      press(menu("큰 파일", "Large files"));
      report.largeRows = (await waitFor(".lrow", 8_000)) ? document.querySelectorAll(".lrow").length : 0;
      await pause(200);
      report.largeFirst = text(".lrow .nm") + " | " + text(".lrow b.num");
      report.largeStatus = text(".statusbar");
      press(menu("중복 파일", "Duplicates"));
      await pause(500);
      const shown = () => document.querySelector(".screen:not([hidden])");
      press([...(shown()?.querySelectorAll(".foundbar .seg span") ?? [])][2]); // 100 MB or more
      await pause(100);
      report.dupesStarted = press(shown()?.querySelector(".head .btn.pri"));
      beat("duplicates started");
      const comparing = new Set<string>();
      const limit = performance.now() + 45_000;
      while (performance.now() < limit && !shown()?.querySelector(".group") && !shown()?.querySelector(".lbody .none")) {
        const line = (shown()?.querySelector(".comparing")?.textContent ?? "").replace(/\s+/g, " ").trim();
        if (line) comparing.add(line);
        await pause(100);
      }
      report.dupesProgressTexts = comparing.size;
      report.dupesLastProgress = [...comparing].pop() ?? "";
      report.dupesFinished = Boolean(shown()?.querySelector(".group") || shown()?.querySelector(".lbody .none"));
      if (report.dupesFinished) {
        report.dupesGroupsShown = shown()?.querySelectorAll(".group").length ?? 0;
        report.dupesHead = text(".screen:not([hidden]) .usage");
        report.dupesFirstGroup = (shown()?.querySelector(".ghead")?.textContent ?? "").replace(/\s+/g, " ").trim();
        report.dupesStatus = text(".statusbar");
      } else {
        press(shown()?.querySelector(".head .btn"));
        await pause(1_500);
        report.dupesCancelled = !shown()?.querySelector(".comparing");
      }
      // The folder organizer is only opened and read here: its folders are real.
      press(menu("폴더 정리", "Organize"));
      report.organizerShown = await waitFor(".screen:not([hidden]) .opane .crumb span", 8_000);
      await pause(800);
      report.organizerPanes = [...(shown()?.querySelectorAll(".opane .crumb") ?? [])].map((element) => [...element.querySelectorAll("span")].map((part) => part.textContent ?? "").join(" > "));
      report.organizerCounts = [...(shown()?.querySelectorAll(".opane .ofoot") ?? [])].map((element) => (element.textContent ?? "").replace(/\s+/g, " ").trim());
      report.organizerTree = [...(shown()?.querySelectorAll(".otree .tnode") ?? [])].map((element) => element.textContent ?? "");
      report.organizerFoot = (shown()?.querySelector(".orgfoot")?.textContent ?? "").replace(/\s+/g, " ").trim();
      // Disk cleanup and history are only opened and read here: what the
      // cleanup screen lists is real. The confirmation window is cancelled.
      press(menu("디스크 정리", "Disk cleanup"));
      const cleanShown = await waitFor(".screen:not([hidden]) .crow, .screen:not([hidden]) .empty", 30_000);
      await pause(300);
      report.clean = {
        shown: cleanShown,
        rows: [...(shown()?.querySelectorAll(".crow") ?? [])].map((row) => (row.textContent ?? "").replace(/\s+/g, " ").trim()),
        checked: shown()?.querySelectorAll(".crow .chk:checked").length ?? 0,
        reviewChecked: [...(shown()?.querySelectorAll(".group") ?? [])].filter((group) => group.querySelector(".ghead .tag.warn")).reduce((sum, group) => sum + group.querySelectorAll(".chk:checked").length, 0),
        selection: (shown()?.querySelector(".pickbar")?.textContent ?? "").replace(/\s+/g, " ").trim(),
        status: text(".statusbar"),
      };
      if (press(shown()?.querySelector(".pickbar .btn.review:not(:disabled)"))) {
        await waitFor(".removal", 3_000);
        report.cleanConfirm = { focus: document.activeElement?.textContent ?? "", figures: text(".removal .figures"), rows: document.querySelectorAll(".removal .planrow").length };
        press(document.activeElement);
        await pause(200);
        report.cleanConfirmCancelled = !document.querySelector(".removal");
      }
      press(menu("기록", "History"));
      report.historyShown = await waitFor(".screen:not([hidden]) .lhead.hist", 5_000);
      report.historyRows = shown()?.querySelectorAll(".lrow.hist").length ?? 0;
      press(menu("중복 파일", "Duplicates"));
      await pause(300);
      const back = () => {
        for (const type of ["mousedown", "mouseup"]) window.dispatchEvent(new MouseEvent(type, { button: 3, bubbles: true, cancelable: true }));
      };
      const screens: string[] = [];
      for (let step = 0; step < 3; step += 1) {
        back();
        await pause(300);
        screens.push(text(".side a.on"));
      }
      report.backButtonTrail = screens;
    }
    report.ok = Boolean(report.resultShown);
  } catch (error) {
    report.ok = false;
    report.error = String(error);
  }
  clearInterval(pulse);
  report.errors = errors;
  await invoke("selftest_done", { report: JSON.stringify(report, null, 2) });
}

/**
 * Drives the disk cleanup screen through a whole removal. Only used with a
 * made-up profile (`PLAYVAS_CLEAR_SANDBOX`); refuses to run without one.
 */
export async function runCleanSelftest(): Promise<void> {
  const { invoke } = await import("@tauri-apps/api/core");
  const sandbox = await invoke<string | null>("selftest_sandbox");
  const report: Record<string, unknown> = { mode: "clean", sandbox };
  const errors: string[] = [];
  window.addEventListener("error", (event) => errors.push(`error: ${event.message}`));
  window.addEventListener("unhandledrejection", (event) => errors.push(`rejection: ${String(event.reason)}`));
  const started = performance.now();
  const beat = (note: string) => void invoke("selftest_beat", { line: `${((performance.now() - started) / 1000).toFixed(1)}s ${note}` });
  const shown = () => document.querySelector(".screen:not([hidden])");
  const flat = (element: Element | null | undefined) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
  const waitFor = async (selector: string, limit: number) => {
    const deadline = performance.now() + limit;
    while (performance.now() < deadline) {
      if (document.querySelector(selector)) return true;
      await pause(50);
    }
    return false;
  };
  const press = (element: Element | null | undefined) => {
    if (!element) return false;
    (element as HTMLElement).click();
    return true;
  };
  const menu = (...labels: string[]) => [...document.querySelectorAll(".side a")].find((element) => labels.some((label) => element.textContent?.includes(label)));
  const rows = () => [...(shown()?.querySelectorAll(".crow") ?? [])].map(flat);
  try {
    if (!sandbox) throw new Error("no made-up profile; nothing was touched");
    await waitFor(".home", 10_000);
    press(menu("디스크 정리", "Disk cleanup"));
    report.listShown = await waitFor(".screen:not([hidden]) .crow", 30_000);
    await pause(300);
    report.rows = rows();
    report.presetChecked = shown()?.querySelectorAll(".crow .chk:checked").length ?? 0;
    report.presetSelection = flat(shown()?.querySelector(".pickbar"));
    const groups = [...(shown()?.querySelectorAll(".group") ?? [])];
    const review = groups.find((group) => group.querySelector(".ghead .tag.warn"));
    report.reviewPreset = review?.querySelectorAll(".chk:checked").length ?? -1;
    // The reviewable rule is selected by hand, as a user would.
    press(review?.querySelector(".crow .chk"));
    await pause(150);
    report.detail = flat(shown()?.querySelector(".detail .dhead"));
    report.selection = flat(shown()?.querySelector(".pickbar"));
    press(shown()?.querySelector(".dbtns .btn:last-child"));
    report.fileList = (await waitFor(".filerow", 5_000)) ? document.querySelectorAll(".filerow").length : 0;
    press(document.querySelector(".removal .askbtns .btn"));
    await pause(150);

    press(shown()?.querySelector(".pickbar .btn.review"));
    report.confirmShown = await waitFor(".removal .planrow", 3_000);
    report.confirmFocus = document.activeElement?.textContent ?? "";
    report.confirmFigures = flat(document.querySelector(".removal .figures"));
    report.confirmRows = [...document.querySelectorAll(".removal .planrow")].map(flat);
    report.confirmAssure = Boolean(document.querySelector(".removal .assure"));
    beat("removal confirmed");
    press(document.querySelector(".removal .askbtns .btn.pri"));
    report.doneShown = await waitFor(".removal .outrow", 60_000);
    report.done = flat(document.querySelector(".removal"));
    press(document.querySelector(".removal .askbtns .btn.pri"));
    await pause(1_500);
    report.rowsAfter = rows();
    report.selectionAfter = flat(shown()?.querySelector(".pickbar")) || flat(shown()?.querySelector(".empty"));

    press(menu("기록", "History"));
    report.historyShown = await waitFor(".screen:not([hidden]) .lrow.hist", 5_000);
    report.historyRows = [...(shown()?.querySelectorAll(".lrow.hist") ?? [])].map(flat);
    press(shown()?.querySelector(".lrow.hist"));
    await pause(150);
    report.historyOpen = flat(shown()?.querySelector(".hopen"));
    report.historyTotal = flat(shown()?.querySelector(".usage"));
    report.restoredFromRecycleBin = await invoke<number>("lab_restore", { paths: [`${sandbox}\\Users\\me\\Downloads\\old-setup.exe`] });
    report.ok = Boolean(report.doneShown);
  } catch (error) {
    report.ok = false;
    report.error = String(error);
  }
  report.errors = errors;
  await invoke("selftest_done", { report: JSON.stringify(report, null, 2) });
}
