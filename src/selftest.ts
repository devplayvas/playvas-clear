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
  /** What was moved to the Recycle Bin and has to come back. */
  const recycled: string[] = [];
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
    const largest = await api.largeFiles(directory, 0, null, false);
    report.largest = largest.slice(0, 4).map((item) => `${item.name}: ${item.size}`);
    report.largestSorted = largest.every((item, index) => index === 0 || largest[index - 1].size >= item.size);
    report.largestImages = (await api.largeFiles(directory, 0, 1, false)).length;
    // Limited to a folder, only what lies below it is listed.
    const docs = list.entries.find((item) => item.dir && item.name === "docs");
    if (docs) {
      const inDocs = await api.largeFiles(directory, docs.id, null, false);
      report.largestInDocs = inDocs.map((item) => item.name).sort();
      report.largestInDocsOnly = inDocs.every((item) => item.folder.toLowerCase().includes("\\sample\\docs"));
      report.largestWithinFile = await rejected(api.largeFiles(directory, largest[0].id, null, false));
    }
    report.documentsMarked = largest.filter((item) => item.document).map((item) => item.name).sort();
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
      const names = async (path: string) => (await api.orgList(path)).items.map((item) => item.name).sort();
      // Removing in the folder organizer: a document only once confirmed,
      // program data never, and one undo brings everything back.
      const local = `${sandbox}\\Users\\me\\AppData\\Local\\Google\\Chrome\\User Data\\Default\\Login Data`;
      const picked = [`${base}\\docs`, `${base}\\archive.zip`, local];
      const orgPlan = await api.orgRecyclePlan(picked);
      const firstGo = await api.orgRecycle(picked, []);
      const secondGo = await api.orgRecycle([`${base}\\docs`], ["documents"]);
      const whileGone = await walk(base);
      const steps = await api.orgSteps();
      const back = await api.orgUndo(true);
      report.organizeRemoval = {
        plan: orgPlan.map((one) => `${one.name} files=${one.files} document=${one.document} refused=${one.refused ?? "-"}`),
        first: { removed: firstGo.removed.map((path) => path.slice(base.length)), refused: firstGo.refused.map((one) => one.reason) },
        second: secondGo.removed.map((path) => path.slice(base.length)),
        deleted: secondGo.summary.deleted,
        gone: !whileGone.some((path) => path.startsWith("\\docs") || path.startsWith("\\archive.zip")),
        steps: steps.map((step) => `${step.action} ${step.count}`),
        restored: back.restored,
        notRestored: back.failed,
        sameAsBefore: (await walk(base)).join("|") === before.join("|"),
      };
      let removeProgress = 0;
      const stopRemoveProgress = await api.onRemoveProgress(() => {
        removeProgress += 1;
      });

      const other = largest.find((item) => item.name === "other.mp4");
      const aFolder = list.entries.find((item) => item.dir);
      if (!other || !aFolder) throw new Error("sample files are missing");
      // The stored result shows what is left once files are removed.
      const totals = async () => [(await api.results()).find((one) => one.drive === directory)?.bytes ?? -1, (await api.node(directory, 0)).entry.size];
      const otherCrumbs = (await api.node(directory, other.id)).crumbs;
      const otherFolder = otherCrumbs[otherCrumbs.length - 2]?.id ?? 0;
      const totalsBefore = await totals();
      const changedDrives: string[][] = [];
      const stopChanged = await api.onScanChanged((drives) => void changedDrives.push(drives));
      const large = await removal(api, "large", () => api.filesRemove(directory, done.generation, [other.id, other.id], []));
      stopChanged();
      recycled.push(...large.items.flatMap((item) => item.paths));
      const totalsAfter = await totals();
      report.scanAfterRemoval = {
        changed: changedDrives,
        summaryLess: totalsBefore[0] - totalsAfter[0],
        rootLess: totalsBefore[1] - totalsAfter[1],
        removed: large.removed_bytes,
        stillInFolder: (await api.children(directory, otherFolder, 100)).entries.some((entry) => entry.id === other.id),
      };
      report.removeLarge = {
        olderScan: await rejected(api.filesRemove(directory, done.generation + 1000, [other.id], [])),
        folder: await rejected(api.filesRemove(directory, done.generation, [aFolder.id], [])),
        unknownId: await rejected(api.filesRemove(directory, done.generation, [4_000_000_000], [])),
        nothing: await rejected(api.filesRemove(directory, done.generation, [], [])),
        result: { files: large.removed_files, bytes: large.removed_bytes, cancelled: large.cancelled, items: large.items.map((item) => `${item.rule}/${item.method}`) },
        stillListed: (await api.largeFiles(directory, 0, null, false)).some((item) => item.id === other.id),
        folderAfter: await names(`${base}\\docs\\deep`),
        again: await removal(api, "large", () => api.filesRemove(directory, done.generation, [other.id], [])).then((result) => `${result.removed_files} removed, ${result.items[0]?.missing} missing`),
      };

      const group = dupes?.groups.findIndex((item) => item.files.some((file) => file.name === "video copy.mp4")) ?? -1;
      if (!dupes || group < 0) throw new Error("the sample duplicate was not found");
      const copy = dupes.groups[group].files.findIndex((file) => file.name === "video copy.mp4");
      const everyCopy = await rejected(api.dupesRemove(dupes.generation, dupes.revision, [{ group, files: dupes.groups[group].files.map((_, at) => at) }], []));
      const copies = await removal(api, "dupes", () => api.dupesRemove(dupes.generation, dupes.revision, [{ group, files: [copy] }], []));
      recycled.push(...copies.items.flatMap((item) => item.paths));
      const afterCopies = await api.dupesResult();
      report.removeDupes = {
        everyCopy,
        olderResult: await rejected(api.dupesRemove(dupes.generation + 1000, dupes.revision, [{ group, files: [copy] }], [])),
        unknownGroup: await rejected(api.dupesRemove(dupes.generation, dupes.revision, [{ group: 99, files: [0] }], [])),
        result: { files: copies.removed_files, bytes: copies.removed_bytes },
        revisions: [dupes.revision, afterCopies?.revision],
        oldRevision: await rejected(api.dupesRemove(dupes.generation, dupes.revision, [{ group, files: [copy] }], [])),
        groupsAfter: afterCopies?.total_groups,
        reclaimableAfter: afterCopies?.reclaimable,
        docsAfter: await names(`${base}\\docs`),
        topAfter: (await names(base)).includes("video.mp4"),
      };

      // The large file removed above is taken back from the history: the
      // very file, to where it was.
      const fromLarge = (await api.history()).entries.find((entry) => entry.source === "large" && entry.items.some((item) => item.paths.some((path) => path.endsWith("other.mp4"))));
      if (!fromLarge) throw new Error("the removal of the large file is not in the history");
      const plan = await api.revertPlan(fromLarge.id);
      const reverted = await api.revertRun(fromLarge.id, plan.filter((step) => step.status === "ready").map((step) => step.index));
      report.revert = {
        plan: plan.map((step) => `${step.kind} ${step.name} ${step.status}`),
        restored: reverted.restored,
        not: reverted.not.map((step) => step.status),
        back: (await names(`${base}\\docs\\deep`)).includes("other.mp4"),
        again: (await api.revertPlan(fromLarge.id)).length,
        summary: (await api.history()).entries.find((entry) => entry.id === fromLarge.id)?.revert,
      };

      // A document and a file in a synchronized folder are only removed
      // when the request says that each kind was confirmed. The profile is
      // scanned as a location of its own for this.
      const note = largest.find((item) => item.name === "note.pdf");
      if (!note) throw new Error("the sample document is missing");
      const unconfirmedDocument = await rejected(api.filesRemove(directory, done.generation, [note.id], ["synced"]));
      const document = await removal(api, "large", () => api.filesRemove(directory, done.generation, [note.id], ["documents"]));
      recycled.push(...document.items.flatMap((item) => item.paths));
      const profileScan = await new Promise<ScanDone>((resolve) => {
        void api.onDone((event) => event.drive === sandbox && resolve(event)).then(() => api.scanStart(sandbox));
      });
      const cloudFile = (await api.largeFiles(sandbox, 0, null, false)).find((item) => item.name === "family.mp4");
      if (!cloudFile) throw new Error("the sample synchronized file is missing");
      const unconfirmedSynced = await rejected(api.filesRemove(sandbox, profileScan.generation, [cloudFile.id], ["documents"]));
      const synced = await removal(api, "large", () => api.filesRemove(sandbox, profileScan.generation, [cloudFile.id], ["synced"]));
      recycled.push(...synced.items.flatMap((item) => item.paths));
      report.cautions = {
        documentMarked: note.document && !note.synced,
        unconfirmedDocument,
        documentRemoved: document.removed_files,
        syncedMarked: cloudFile.synced && !cloudFile.protected,
        unconfirmedSynced,
        syncedRemoved: synced.removed_files,
      };

      // Startup programs: made-up entries below a key of this application
      // are turned on and off and reverted. The real startup settings are
      // not involved.
      await invoke("lab_startup_seed");
      try {
        const shownAs = (list: { entries: { name: string; enabled: boolean; lock: string | null; changed: boolean }[] }) =>
          list.entries.map((entry) => `${entry.name}:${entry.enabled ? "on" : "off"}${entry.lock ? `/${entry.lock}` : ""}${entry.changed ? "*" : ""}`).sort();
        const seeded = await api.startupList();
        const idOf = (name: string) => seeded.entries.find((entry) => entry.name === name)?.id ?? "";
        const afterOff = await api.startupSet(idOf("Sample Chat"), false);
        const afterOn = await api.startupSet(idOf("Sample Updater"), true);
        const again = await api.startupSet(idOf("Sample Chat"), false);
        // Turned off and on again, an entry is as it was and is no longer marked.
        const backOn = await api.startupSet(idOf("Sample Chat"), true);
        const offAgain = await api.startupSet(idOf("Sample Chat"), false);
        const lockedSecurity = await rejected(api.startupSet(idOf("Sample Guard"), false));
        const lockedMachine = await rejected(api.startupSet(idOf("Sample Driver"), false));
        const missing = await rejected(api.startupSet("user/run/No Such Program", false));
        // Entries of all users and services: made by the helper, which a
        // self-test starts without rights, on the made-up key.
        const before = seeded.entries.map((entry) => `${entry.id}:${entry.enabled}`).sort().join("|");
        const certId = "machine/run32/SmartCert";
        const serviceId = "machine/service/nossvc";
        const state = (list: { entries: { id: string; enabled: boolean }[] }, id: string) => list.entries.find((entry) => entry.id === id)?.enabled;
        const certOff = state(await api.startupSet(certId, false), certId);
        const serviceOff = state(await api.startupSet(serviceId, false), serviceId);
        const serviceOn = state(await api.startupSet(serviceId, true), serviceId);
        const serviceOffAgain = state(await api.startupSet(serviceId, false), serviceId);
        report.startupAdmin = {
          admin: seeded.entries.filter((entry) => entry.admin).map((entry) => `${entry.id}/${entry.lock ?? "-"}`).sort(),
          certOff,
          serviceOff,
          serviceOn,
          serviceOffAgain,
          unknownService: await rejected(api.startupSet("machine/service/WinDefend", false)),
        };
        const reverted = await api.startupUndo();
        report.startupAdminReverted = reverted.list.entries.map((entry) => `${entry.id}:${entry.enabled}`).sort().join("|") === before && reverted.failed === 0 && reverted.kept === 0;
        // Several entries at once, as the optimization does it: those of all
        // users with one request for rights, then turned on again.
        const many = await api.startupOffMany([idOf("Sample Chat"), idOf("Sample Updater"), certId, serviceId, idOf("Sample Guard")]);
        const manyBack = await api.startupOnMany(many.changed);
        report.startupMany = {
          done: [...many.done].sort(),
          changed: [...many.changed].sort(),
          failed: [...many.failed].sort(),
          declined: many.declined,
          offAfter: many.list.entries.filter((entry) => !entry.enabled).map((entry) => entry.id).sort(),
          back: [...manyBack.done].sort(),
          backFailed: manyBack.failed,
          backDeclined: manyBack.declined,
          sameAsBefore: manyBack.list.entries.map((entry) => `${entry.id}:${entry.enabled}`).sort().join("|") === before,
          undoable: manyBack.list.undoable,
        };
        report.startup = {
          seeded: shownAs(seeded),
          ids: seeded.entries.map((entry) => entry.id).sort(),
          paths: seeded.entries.map((entry) => entry.path).sort(),
          afterOff: shownAs(afterOff),
          afterOn: shownAs(afterOn),
          changes: [afterOff.changes, afterOn.changes, again.changes, backOn.changes, offAgain.changes],
          unmarkedWhenBack: shownAs(backOn).filter((row) => row.startsWith("Sample Chat")),
          lockedSecurity,
          lockedMachine,
          missing,
          reverted: { restored: reverted.restored, kept: reverted.kept, failed: reverted.failed, list: shownAs(reverted.list), changes: reverted.list.changes, undoable: reverted.list.undoable },
          sameAsSeeded: shownAs(reverted.list).join("|") === shownAs(seeded).join("|"),
        };
      } finally {
        // Whatever happens above, the key of the test does not stay behind.
        await invoke("lab_startup_clear");
      }
      report.startupAfterClear = (await api.startupList()).entries.length;

      // Settings: made-up ones, kept in memory.
      {
        const value = (list: { settings: { key: string; value: string | null; changed: boolean }[] }, key: string) => {
          const found = list.settings.find((setting) => setting.key === key);
          return `${found?.value}${found?.changed ? "*" : ""}`;
        };
        report.tune = {
          off: value(await api.tuneSet("windowAnimation", "off"), "windowAnimation"),
          high: value(await api.tuneSet("powerPlan", "high"), "powerPlan"),
          unsuitable: await rejected(api.tuneSet("powerPlan", "on")),
          unknown: await rejected(api.tuneSet("registry", "on")),
          openRefused: await rejected(api.tuneOpen("storageSense")),
          reverted: await api.tuneUndo().then((result) => `${value(result.list, "windowAnimation")} ${value(result.list, "powerPlan")} ${result.left}`),
        };
      }

      // Programs: made-up registrations whose uninstaller is a copy of this
      // application. No real program is listed, let alone removed.
      await invoke("lab_programs_seed");
      try {
        const first = await api.programsList();
        const seeded = first.programs;
        const uninstall = (name: string, confirmed: string[] = [], revision = first.revision) => api.programsUninstall(revision, id(name), confirmed);
        if (seeded.length === 0 || seeded.some((program) => !program.name.startsWith("Sample ") && program.name !== "AnySign4PC Sample")) throw new Error("not the made-up programs");
        const id = (name: string) => `user/${name}`;
        const gone = async (name: string) => {
          for (let turn = 0; turn < 20; turn++) {
            if (await api.programsGone(id(name))) return true;
            await new Promise((done) => setTimeout(done, 200));
          }
          return false;
        };
        const refused = {
          runtime: await rejected(uninstall("Sample Runtime")),
          shell: await rejected(uninstall("Sample Shell")),
          missingFile: await rejected(uninstall("Sample Missing")),
          unknown: await rejected(uninstall("No Such")),
          otherList: await rejected(uninstall("Sample One", [], first.revision - 1)),
          unconfirmed: await rejected(uninstall("Sample Cloud")),
        };
        await uninstall("Sample One");
        const twice = await rejected(uninstall("Sample One"));
        const oneGone = await gone("Sample One");
        await uninstall("Sample Cloud", ["synced"]);
        const cloudGone = await gone("Sample Cloud");
        await uninstall("Sample Stays");
        const personalUnconfirmed = await rejected(uninstall("Sample Messenger", ["synced"]));
        await uninstall("Sample Messenger", ["personal"]);
        const personalGone = await gone("Sample Messenger");
        await uninstall("AnySign4PC Sample");
        const recommendedGone = await gone("AnySign4PC Sample");
        const both = "Sample Cloud Messenger";
        const bothRefused = [await rejected(uninstall(both)), await rejected(uninstall(both, ["personal"])), await rejected(uninstall(both, ["synced"]))];
        await uninstall(both, ["personal", "synced"]);
        const bothGone = await gone(both);
        const staysGone = await gone("Sample Stays");
        await invoke("lab_programs_change");
        const changed = await rejected(uninstall("Sample Stays"));
        report.programs = {
          seeded: seeded.map((program) => `${program.name}/${program.lock ?? "-"}${program.synced ? "*" : ""}`),
          command: seeded.find((program) => program.name === "Sample One")?.command,
          refused,
          twice,
          oneGone,
          cloudGone,
          staysGone,
          personalUnconfirmed,
          personalGone,
          personal: seeded.filter((program) => program.personal).map((program) => program.name),
          recommended: seeded.filter((program) => program.recommended).map((program) => `${program.name}/${program.recommended}/${program.lock ?? "-"}`),
          recommendedGone,
          bothRefused,
          bothGone,
          changed,
          left: (await api.programsList()).programs.map((program) => program.name),
        };
      } finally {
        await invoke("lab_programs_clear");
      }

      // Cache cleanup against the made-up profile.
      const found = await api.cleanupScan();
      // The Recycle Bin is tested on its own at the end.
      const chosen = found.items.filter((item) => item.running.length === 0 && item.id !== "recycle.bin");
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
        foundAfter: (await api.cleanupScan()).items.filter((item) => item.running.length === 0 && item.id !== "recycle.bin").map((item) => `${item.id} files=${item.files}`),
      };
      stopRemoveProgress();
      report.removeProgressEvents = removeProgress;
      report.history = (await api.history()).entries.map((entry) => `${entry.source} files=${entry.removed_files}`);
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
  // What the run moved to the Recycle Bin could still be taken back from the
  // history: emptying it needs that confirmed. Nothing is emptied here.
  const sandbox = await invoke<string | null>("selftest_sandbox");
  if (sandbox && recycled.length > 0) {
    const api = await backend;
    const bin = (await api.cleanupScan().catch(() => null))?.items.find((item) => item.id === "recycle.bin");
    const scan = await api.cleanupScan().catch(() => null);
    report.binBefore = {
      restorable: (bin?.cautions ?? []).reduce((sum, one) => sum + one.restorable, 0),
      historyUnconfirmed: scan && bin ? await rejected(api.cleanupRun(scan.scan, [{ rule: bin.id, locations: bin.locations.map((location) => location.index) }], ["documents"])) : "no item",
    };
  }
  // Whatever happened above, nothing of the test stays in the Recycle Bin.
  if (recycled.length > 0) {
    report.restoredFromRecycleBin = await invoke<number>("lab_restore", { paths: recycled }).then(
      (restored) => `${restored}/${recycled.length}`,
      (reason) => `failed: ${String(reason)}`,
    );
  }
  // What the script put into the Recycle Bin from the made-up profile is
  // emptied: a document there has to be confirmed first.
  if (sandbox) {
    try {
      const api = await backend;
      const first = await api.cleanupScan();
      const bin = first.items.find((item) => item.id === "recycle.bin");
      const all = bin ? [{ rule: bin.id, locations: bin.locations.map((location) => location.index) }] : [];
      const second = await api.cleanupScan();
      report.bin = {
        found: bin ? `items=${bin.files} drives=${bin.locations.map((location) => location.path).join(",")} documents=${(bin.cautions ?? []).reduce((sum, one) => sum + one.documents, 0)} restorable=${(bin.cautions ?? []).reduce((sum, one) => sum + one.restorable, 0)}` : "none",
        unconfirmed: bin ? await rejected(api.cleanupRun(second.scan, all)) : "no item",
      };
      if (bin) {
        const third = await api.cleanupScan();
        const emptied = await removal(api, "cleanup", () => api.cleanupRun(third.scan, all, ["documents"]));
        report.bin = {
          ...(report.bin as object),
          result: emptied.items.map((item) => `${item.rule} ${item.method} removed=${item.removed_files} failed=${item.failed} refused=${item.refused} missing=${item.missing}`),
          after: (await api.cleanupScan()).items.some((item) => item.id === "recycle.bin"),
          history: (await api.history()).entries.some((entry) => entry.items.some((item) => item.rule === "recycle.bin" && item.removed_files === 2)),
        };
      }
    } catch (error) {
      report.ok = false;
      report.binError = String(error);
    }
  }
  await invoke("selftest_done", { report: JSON.stringify(report, null, 2) });
  return true;
}

const pause = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds));

/**
 * Drives the real user interface on a real drive, reading only: scans the
 * drive from its card, walks through the tabs of the result and visits the
 * other screens. The one confirmation window it opens is cancelled. A
 * heartbeat is written while it runs, so a user interface that stops
 * responding leaves a trace of where it stopped.
 */
export async function runUiSelftest(): Promise<void> {
  const { invoke } = await import("@tauri-apps/api/core");
  const drive = (await invoke<string | null>("selftest_config")) ?? "";
  const started = performance.now();
  const seconds = () => ((performance.now() - started) / 1000).toFixed(1);
  const errors: string[] = [];
  window.addEventListener("error", (event) => errors.push(`error: ${event.message}`));
  window.addEventListener("unhandledrejection", (event) => errors.push(`rejection: ${String(event.reason)}`));
  const flat = (element: Element | null | undefined) => (element?.textContent ?? "").replace(/\s+/g, " ").trim();
  const text = (selector: string) => flat(document.querySelector(selector));
  const all = (selector: string) => [...document.querySelectorAll(selector)];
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
  const menu = (...labels: string[]) => all(".side a").find((element) => labels.some((label) => element.textContent?.includes(label)));
  const tab = (index: number) => all(".bigtabs > span")[index];
  const folderRow = () => all(".list:not([hidden]) .it").find((row) => row.querySelector(".dot.dir"));
  const back = () => {
    for (const type of ["mousedown", "mouseup"]) window.dispatchEvent(new MouseEvent(type, { button: 3, bubbles: true, cancelable: true }));
  };
  const report: Record<string, unknown> = { mode: "ui", drive };
  const pulse = setInterval(() => beat(`alive | ${text(".mini .scanning") || text(".crumb").slice(0, 80) || "idle"}`), 500);
  try {
    // The first screen: one card per drive, each with its own scan button.
    report.cardsShown = await waitFor(".drives .mini", 10_000);
    report.titleBar = Boolean(document.querySelector(".tbar"));
    report.menu = all(".side a").map(flat);
    report.firstScreen = text(".side a.on");
    report.cards = all(".drives .mini").length;
    const letter = drive.replace(/\\$/, "");
    const card = all(".drives .mini").find((element) => element.textContent?.includes(`(${letter})`));
    report.scanPressed = press(card?.querySelector(".btn.compact"));
    beat("scan pressed");

    const samples = new Set<string>();
    const deadline = performance.now() + 150_000;
    while (performance.now() < deadline && !document.querySelector(".treemap canvas")) {
      const line = text(".mini .scanning");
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
      report.tabs = all(".bigtabs > span").map(flat);
      report.crumbs = text(".crumb");
      report.summary = text(".crumbrow .tag");
      report.usage = text(".dchip.on");
      report.driveChips = all(".dchip").length;
      report.rows = all(".list:not([hidden]) .it").length;
      report.unreadableRows = all(".list:not([hidden]) .it .tag.lock").length;
      const canvas = document.querySelector<HTMLCanvasElement>(".treemap canvas");
      report.canvas = canvas ? [canvas.width, canvas.height] : null;

      const firstFolder = folderRow();
      press(firstFolder);
      await pause(200);
      report.rowSelected = Boolean(document.querySelector(".list .it.on"));
      report.detail = text(".info .nm");
      report.pickedInPath = all(".crumb .picked").map((element) => element.textContent ?? "");
      firstFolder?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      await pause(500);
      report.crumbsAfterOpen = text(".crumb");

      // Advice for well-known entries and the folders cleanup rules cover.
      const api = await backend;
      const advised: Record<string, string> = {};
      for (const row of (await api.children(drive, 0, 40)).entries) {
        const info = await api.node(drive, row.id);
        advised[row.name] = [info.advice.level, info.advice.reason, info.advice.known].filter(Boolean).join("/");
      }
      report.advice = advised;
      const cleanable = await api.cleanable(drive, 0);
      report.cleanable = cleanable.length;
      report.cleanableMegabytes = Math.round(cleanable.reduce((sum, item) => sum + item.size, 0) / 1048576);

      // The back button of the mouse steps back through the folders of
      // this screen and never changes the screen.
      press(all(".crumb span")[0]);
      await pause(400);
      const top = text(".crumb");
      const trail = [top];
      for (let level = 0; level < 3; level += 1) {
        const folder = folderRow();
        if (!folder) break;
        folder.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
        await pause(350);
        trail.push(text(".crumb"));
      }
      const steps = trail.length - 1;
      const returned: string[] = [];
      for (let step = 0; step < steps + 2; step += 1) {
        back();
        await pause(300);
        returned.push(text(".crumb"));
      }
      report.backTrail = { entered: trail, returned };
      report.backRetraced = returned.slice(0, steps).every((crumb, index) => crumb === trail[steps - 1 - index]);
      report.backStayedOnScreen = text(".side a.on") === report.firstScreen && Boolean(document.querySelector(".treemap canvas"));

      // The views of the map and the legend of its colours.
      const colour = all(".stagebar .seg").pop()?.querySelectorAll("span")[1];
      press(colour);
      await pause(300);
      report.legendEntries = all(".stagefoot span").length;
      press(all(".stagebar .seg").pop()?.querySelectorAll("span")[0]);
      press(all(".stagebar .seg span")[1]);
      report.tableRows = (await waitFor(".frow", 5_000)) ? all(".frow").length : 0;
      press(all(".stagebar .seg span")[2]);
      report.kindRows = (await waitFor(".kindrow", 5_000)) ? all(".kindrow").length : 0;
      press(all(".stagebar .seg span")[0]);
      await pause(300);
      press(all(".side2 .tabs span")[1]);
      await pause(200);
      report.growthPanel = flat(document.querySelector(".side2 .list:not([hidden])")).slice(0, 160);
      press(all(".side2 .tabs span")[0]);
      await pause(300);

      // A deep path must not push the rest of the row around.
      const rowBox = () => {
        const row = document.querySelector(".crumbrow");
        return row ? [Math.round(row.getBoundingClientRect().height), row.scrollWidth > row.clientWidth + 1] : null;
      };
      const shallowRow = rowBox();
      for (let level = 0; level < 7; level += 1) {
        const folder = folderRow();
        if (!folder) break;
        folder.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
        await pause(350);
      }
      report.deepCrumbs = all(".crumb span").map((element) => element.textContent ?? "");
      report.rowBoxes = [shallowRow, rowBox()];
      report.overflowing = document.documentElement.scrollWidth > window.innerWidth;
      report.statusBar = text(".statusbar");

      // Large files of the folder that is shown, then of the whole drive.
      press(tab(1));
      await waitFor(".lrow.pick, .lbody .none", 8_000);
      await pause(300);
      report.largeInFolder = { rows: all(".lrow.pick").length, crumb: text(".crumb .cur"), status: text(".statusbar") };
      press(tab(0));
      await pause(200);
      press(all(".crumb span")[0]);
      await pause(400);
      press(tab(1));
      report.largeRows = (await waitFor(".lrow.pick", 8_000)) ? all(".lrow.pick").length : 0;
      await pause(300);
      report.largeFirst = `${text(".lrow .nm")} | ${text(".lrow b.num")}`;
      report.largeStatus = text(".statusbar");
      report.largeMarks = { protected: all(".lrow .tag.lock").length, synced: all(".lrow .tag.p").length, documents: all(".lrow .tag.warn").length, checkable: all(".lrow.pick .chk:not(:disabled)").length };
      report.largeChecked = all(".lrow.pick .chk:checked").length;
      // Protected files are left out until asked for, and a column sorts
      // both ways.
      const firstName = () => text(".lrow.pick .nm > span");
      const firstSize = () => text(".lrow.pick b.num");
      // The hidden duplicates tab has bars of its own; only the list that is shown counts.
      const filter = all(".cont > .card.found .foundbar .seg").pop()?.querySelectorAll("span");
      press(filter?.[0]);
      await pause(900);
      const withProtected = { rows: all(".lrow.pick").length, protected: all(".lrow .tag.lock").length, first: firstSize() };
      press(filter?.[1]);
      await pause(900);
      report.largeFilter = { hidden: report.largeMarks, all: withProtected, backToHidden: all(".lrow .tag.lock").length };
      const heads = all(".lhead.pick .sort");
      const sizeDown = firstSize();
      press(heads[3]);
      await pause(200);
      const sizeUp = firstSize();
      press(heads[0]);
      await pause(200);
      const nameUp = firstName();
      press(heads[0]);
      await pause(200);
      const nameDown = firstName();
      press(heads[3]);
      await pause(200);
      report.largeSort = { sizeDown, sizeUp, sizeTurned: sizeDown !== sizeUp, nameTurned: nameUp !== nameDown, arrow: text(".lhead.pick .sort.on"), backToSize: firstSize() === sizeDown };
      report.selectionBar = flat(document.querySelector(".pickbar"));
      // The menu at the pointer replaces that of the web view. Only entries
      // that change nothing on disk are tried here.
      const rightClick = (element: Element | null) => {
        const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 600, clientY: 300 });
        element?.dispatchEvent(event);
        return event.defaultPrevented;
      };
      const firstRow = document.querySelector(".lrow.pick");
      const webMenuSuppressed = rightClick(firstRow);
      await pause(150);
      const entries = all(".cmenu div").map(flat);
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await pause(150);
      const closedByEscape = !document.querySelector(".cmenu");
      rightClick(firstRow);
      await pause(150);
      press(all(".cmenu div").find((entry) => /체크|Check/.test(entry.textContent ?? "")));
      await pause(150);
      const checkedByMenu = all(".lrow.pick .chk:checked").length;
      // Asked before the menu is opened: the clipboard may take the focus,
      // which closes the menu.
      const copied = await navigator.clipboard.writeText("PlayvasClear self-test").then(() => "ok", (reason) => String(reason));
      rightClick(firstRow);
      await pause(150);
      const mapEntry = all(".cmenu div").find((entry) => /지도에서 보기|Show on the map/.test(entry.textContent ?? ""));
      const mapEntryFound = press(mapEntry);
      await pause(900);
      report.pointerMenu = { webMenuSuppressed, entries, closedByEscape, checkedByMenu, clipboard: copied, mapEntryFound, shownOnMap: [flat(all(".bigtabs > span.on")[0]), text(".info .nm")] };
      press(tab(1));
      await waitFor(".lrow.pick", 5_000);

      // The cache cleanup screen. What it lists is real: the confirmation
      // window is cancelled.
      press(menu("캐시 정리", "Cache cleanup"));
      const shown = () => document.querySelector(".screen:not([hidden])");
      const cleanShown = await waitFor(".screen:not([hidden]) .crow, .screen:not([hidden]) .empty", 30_000);
      await pause(300);
      report.clean = {
        shown: cleanShown,
        screen: text(".side a.on"),
        rows: [...(shown()?.querySelectorAll(".crow") ?? [])].map(flat),
        checked: shown()?.querySelectorAll(".crow .chk:checked").length ?? 0,
        reviewChecked: [...(shown()?.querySelectorAll(".group") ?? [])].filter((group) => group.querySelector(".ghead .tag.warn")).reduce((sum, group) => sum + group.querySelectorAll(".chk:checked").length, 0),
        selection: flat(shown()?.querySelector(".pickbar")),
        status: text(".statusbar"),
      };
      if (press(shown()?.querySelector(".pickbar .btn.review:not(:disabled)"))) {
        await waitFor(".removal", 3_000);
        report.cleanConfirm = { focus: document.activeElement?.textContent ?? "", figures: text(".removal .figures"), rows: all(".removal .planrow").length };
        // Only the button that cancels is ever pressed here.
        const cancel = all(".removal .askbtns .btn").find((button) => !button.classList.contains("pri"));
        press(cancel);
        await pause(200);
        report.cleanConfirmCancelled = !document.querySelector(".removal");
      }

      // Duplicates of the scanned drive.
      press(menu("용량 분석", "Disk usage"));
      await pause(300);
      report.resultKeptAfterOtherScreen = Boolean(document.querySelector(".bigtabs"));
      press(tab(2));
      await pause(400);
      const pane = () => document.querySelector(".tabpane:not([hidden])");
      press(pane()?.querySelectorAll(".foundbar .seg")[1]?.querySelectorAll("span")[2]); // 100 MB or more
      await pause(100);
      report.dupesStarted = press(pane()?.querySelector(".btn.compare"));
      beat("duplicates started");
      const comparing = new Set<string>();
      const limit = performance.now() + 45_000;
      while (performance.now() < limit && !pane()?.querySelector(".group") && !pane()?.querySelector(".lbody .none")) {
        const line = flat(pane()?.querySelector(".comparing"));
        if (line) comparing.add(line);
        await pause(100);
      }
      report.dupesProgressTexts = comparing.size;
      report.dupesFinished = Boolean(pane()?.querySelector(".group") || pane()?.querySelector(".lbody .none"));
      if (report.dupesFinished) {
        report.dupesGroupsShown = pane()?.querySelectorAll(".group").length ?? 0;
        report.dupesTab = flat(tab(2));
        report.dupesFirstGroup = flat(pane()?.querySelector(".ghead"));
        report.dupesChecked = pane()?.querySelectorAll(".chk:checked").length ?? 0;
        report.dupesStatus = text(".statusbar");
      } else {
        press(pane()?.querySelector(".btn.compare"));
        await pause(1_500);
        report.dupesCancelled = !pane()?.querySelector(".comparing");
      }

      // Both styles, light and dark, switched in the settings.
      press(menu("설정", "Settings"));
      await waitFor(".option", 3_000);
      const look = () => `${document.documentElement.dataset.style}/${document.documentElement.dataset.mode} ${getComputedStyle(document.querySelector(".body") as Element).gridTemplateColumns.split(" ")[0]}`;
      const options = all(".option");
      // The settings of the user are put back afterwards.
      const KEYS = ["playvas-clear.style", "playvas-clear.theme"];
      const kept = KEYS.map((key) => localStorage.getItem(key));
      const looks = [look()];
      for (const [option, choice] of [[1, 1], [2, 1], [2, 2], [1, 0]]) {
        press(options[option].querySelectorAll(".seg span")[choice]);
        await pause(150);
        looks.push(look());
      }
      KEYS.forEach((key, index) => (kept[index] === null ? localStorage.removeItem(key) : localStorage.setItem(key, kept[index] as string)));
      report.looks = looks;
      report.settingsRestored = KEYS.map((key) => localStorage.getItem(key));
      report.menuAsRail = all(".side a").every((element) => element.scrollWidth <= element.clientWidth + 1);

      // Startup programs: the real list is only read. No switch is pressed.
      press(menu("시작 프로그램", "Startup"));
      const startupShown = await waitFor(".screen:not([hidden]) .lrow.start, .screen:not([hidden]) .lbody .none", 10_000);
      await pause(300);
      const startRows = [...(shown()?.querySelectorAll(".lrow.start") ?? [])];
      report.startupScreen = {
        shown: startupShown,
        rows: startRows.length,
        on: startRows.filter((row) => row.querySelector(".sw.on")).length,
        locked: startRows.filter((row) => (row.querySelector(".sw") as HTMLButtonElement | null)?.disabled).length,
        locks: [...new Set(startRows.map((row) => flat(row.querySelector(".tag.lock"))).filter(Boolean))],
        withPublisher: startRows.filter((row) => flat(row.querySelectorAll(".pt")[0])).length,
        changed: startRows.filter((row) => row.querySelector(".tag.p:not(.rights)")).length,
        revertDisabled: (shown()?.querySelector(".head .btn") as HTMLButtonElement | null)?.disabled ?? null,
        head: flat(shown()?.querySelector(".head")),
        overflowing: startRows.some((row) => row.scrollWidth > row.clientWidth + 1),
      };

      // Programs: the real list is read and the confirmation opened and
      // cancelled. The button that runs an uninstaller is never pressed.
      press(menu("프로그램", "Programs"));
      const programsShown = await waitFor(".screen:not([hidden]) .lrow.prog", 10_000);
      await pause(300);
      const rowsOf = () => [...(shown()?.querySelectorAll(".lrow.prog") ?? [])];
      const plainRows = rowsOf().length;
      press(shown()?.querySelectorAll(".head .seg span")[1] ?? null);
      await pause(200);
      const programRows = rowsOf();
      // Picked in the list, removed from the side panel.
      const enabled = programRows.filter((row) => !row.classList.contains("locked"));
      press(enabled[0] ?? null);
      await pause(200);
      press(shown()?.querySelector(".dpanel .acts .btn.pri") ?? null);
      await pause(200);
      const askShown = document.querySelector(".veil .unask") !== null;
      const focus = flat(document.activeElement);
      (document.querySelector(".veil .unask .askbtns .btn:not(.pri)") as HTMLButtonElement | null)?.click();
      await pause(200);
      report.programsScreen = {
        shown: programsShown,
        plain: plainRows,
        all: programRows.length,
        removable: enabled.length,
        locks: programRows.map((row) => flat(row.querySelector(".tag.lock"))).filter(Boolean).reduce<Record<string, number>>((sum, lock) => ({ ...sum, [lock]: (sum[lock] ?? 0) + 1 }), {}),
        runRefused: await rejected((await backend).programsUninstall(0, "none", [])),
        synced: programRows.filter((row) => row.querySelector(".tag.p")).length,
        askShown,
        focus,
        askClosed: document.querySelector(".veil") === null,
        overflowing: programRows.some((row) => row.scrollWidth > row.clientWidth + 1),
      };

      // Recommended removals and PC optimization: read, nothing pressed. A
      // change asked for past the screen is refused by the core.
      press(menu("추천 정리", "Recommended"));
      await pause(800);
      const tuneBefore = JSON.stringify((await (await backend).tuneList()).settings);
      const helpers = rowsOf().filter((row) => !row.classList.contains("absent"));
      report.recommendedScreen = {
        rows: helpers.map(flat),
        enabled: helpers.filter((row) => !(row.querySelector(".chk") as HTMLInputElement | null)?.disabled).length,
        absent: shown()?.querySelectorAll(".lrow.prog.rec.absent").length ?? 0,
        catalog: (await (await backend).programsCatalog()).length,
        overflowing: helpers.some((row) => row.scrollWidth > row.clientWidth + 1),
      };
      press(menu("최적화", "Optimize"));
      await waitFor(".screen:not([hidden]) .lrow.trow", 8_000);
      const tuneRows = [...(shown()?.querySelectorAll(".lrow.trow") ?? [])];
      const scan = await (await backend).tuneScan();
      const signed = (await (await backend).startupList()).entries.find((entry) => entry.path);
      report.tuneScreen = {
        rows: tuneRows.map(flat),
        checked: tuneRows.filter((row) => (row.querySelector(".chk") as HTMLInputElement | null)?.checked).length,
        tiles: [...(shown()?.querySelectorAll(".ttile") ?? [])].map(flat),
        drives: scan.drives.map((drive) => `${drive.letter}${drive.system ? "*" : ""} ${drive.last === null ? "none" : "seen"}`),
        unread: scan.unread,
        battery: scan.battery,
        memory: scan.memory !== null,
        facts: signed?.path ? await (await backend).fileFacts(signed.path).then((facts) => `${facts.size === null ? "none" : "size"} ${facts.signature}`) : "none",
        overflowing: tuneRows.some((row) => row.scrollWidth > row.clientWidth + 1),
        changeRefused: await rejected((await backend).tuneSet("windowAnimation", "off")),
        rightsRefused: await rejected((await backend).startupSet("machine/service/nossvc", false)),
        unchanged: JSON.stringify((await (await backend).tuneList()).settings) === tuneBefore,
      };

      // History and the folder organizer are only opened and read.
      press(menu("기록", "History"));
      report.historyShown = await waitFor(".screen:not([hidden]) .lhead.hist", 5_000);
      report.historyRows = shown()?.querySelectorAll(".lrow.hist").length ?? 0;
      press(menu("폴더 정리", "Organize"));
      report.organizerShown = await waitFor(".screen:not([hidden]) .opane .crumb span", 8_000);
      await pause(800);
      report.organizerPanes = [...(shown()?.querySelectorAll(".opane .crumb") ?? [])].map((element) => [...element.querySelectorAll("span")].map((part) => part.textContent ?? "").join(" > "));
      report.organizerTree = [...(shown()?.querySelectorAll(".otree .tnode") ?? [])].map((element) => element.textContent ?? "").length;
      // The window is 1120 x 700 at a zoom of 90 %: about 1244 x 778 of the page's own pixels at a scale of 100 %.
      report.viewport = [window.innerWidth, window.innerHeight, window.devicePixelRatio];
      report.organizerTabs = shown()?.querySelectorAll(".opane .otab").length ?? 0;
      report.organizerFavorites = shown()?.querySelectorAll(".otree .tnode.fav").length ?? 0;
      report.organizerExplorerButtons = shown()?.querySelectorAll(".obar .ext").length ?? 0;
      // On a screen without folders to step back through, the back button does nothing.
      press(menu("기록", "History"));
      await pause(200);
      back();
      await pause(300);
      report.backOnHistory = text(".side a.on");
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
 * Drives the cache cleanup screen through a whole removal. Only used with a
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
    await waitFor(".drives .mini", 10_000);
    press(menu("캐시 정리", "Cache cleanup"));
    report.listShown = await waitFor(".screen:not([hidden]) .crow", 30_000);
    await pause(300);
    report.rows = rows();
    report.presetChecked = shown()?.querySelectorAll(".crow .chk:checked").length ?? 0;
    report.presetSelection = flat(shown()?.querySelector(".pickbar"));
    const groups = [...(shown()?.querySelectorAll(".group") ?? [])];
    const review = groups.find((group) => group.querySelector(".ghead .tag.warn"));
    report.reviewPreset = review?.querySelectorAll(".chk:checked").length ?? -1;
    // The reviewable rule is selected by hand, as a user would; the Recycle
    // Bin, which is reviewable too, is looked at further below.
    const isBin = (row: Element) => /휴지통|Recycle Bin/.test(flat(row.querySelector(".nm")));
    press([...(review?.querySelectorAll(".crow") ?? [])].find((row) => !isBin(row))?.querySelector(".chk"));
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

    // What was just moved to the Recycle Bin is listed there now; emptying it
    // asks first, as the history could still take it back. Only cancelled.
    const binRow = [...(shown()?.querySelectorAll(".crow") ?? [])].find(isBin);
    report.binRow = flat(binRow);
    report.binPreset = binRow?.querySelector<HTMLInputElement>(".chk")?.checked ?? null;
    for (const checked of shown()?.querySelectorAll<HTMLInputElement>(".crow .chk:checked") ?? []) press(checked);
    press(binRow?.querySelector(".chk"));
    press(shown()?.querySelector(".pickbar .btn.review"));
    if (await waitFor(".removal .planrow", 3_000)) {
      report.binConfirm = {
        rows: [...document.querySelectorAll(".removal .planrow")].map(flat),
        cautions: [...document.querySelectorAll(".removal .caution")].map(flat),
        assure: Boolean(document.querySelector(".removal .assure")),
        blocked: document.querySelector<HTMLButtonElement>(".removal .askbtns .btn.pri")?.disabled ?? null,
      };
      press([...document.querySelectorAll(".removal .askbtns .btn")].find((button) => !button.classList.contains("pri")));
      await pause(200);
    }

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
