import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { Program, StartupEntry, TuneList, TuneScan } from "../api";
import { cacheTotal, onCacheTotal } from "../cacheTotal";
import { Check } from "../Check";
import { count, size } from "../format";
import { localized, t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon, MenuIcon } from "../icons";
import { programOf, surelyBelongs } from "../links";

type Group = "tuneStartup" | "tuneScreen" | "tunePower" | "tuneStorage";
type Tab = "optimize" | "done" | "manual";
/** `declined`: the request for administrator rights was declined; that is no failure. */
type State = "running" | "done" | "failed" | "declined";

/** What a row changes or runs. */
type Act = { kind: "startup"; id: string } | { kind: "tune"; key: string; value: string } | { kind: "drive"; letter: string };

/** Something the optimization changes or runs. */
interface Candidate {
  id: string;
  group: Group;
  name: string;
  /** A short mark after the name. */
  mark: TextKey | null;
  now: string;
  to: string;
  effect: TextKey;
  /** Checked from the start: it changes nothing anyone relies on, and can be taken back or needs none. */
  safe: boolean;
  act: Act;
}

/** Something that is as it should be already. */
interface Settled {
  id: string;
  name: string;
  effect: TextKey;
  state: string;
}

const SHORT: Record<NonNullable<Program["recommended"]>, TextKey> = { certificate: "purposeShortCert", keyboard: "purposeShortKey", device: "purposeShortDevice", installer: "purposeShortInstaller" };
const GROUPS: Group[] = ["tuneStartup", "tuneScreen", "tunePower", "tuneStorage"];
const SCREEN: [key: string, effect: TextKey][] = [
  ["windowAnimation", "effectSpeed"],
  ["controlAnimation", "effectSpeed"],
  ["dragContents", "effectScreen"],
];
/** Pages of Windows for what is not changed here. */
const MANUAL: [key: string, effect: TextKey][] = [
  ["transparency", "effectScreen"],
  ["powerMode", "effectPower"],
  ["backgroundApps", "effectMemory"],
  ["notifications", "effectSmall"],
  ["storageSense", "effectSpace"],
];
/** A drive optimized within this many days needs nothing; Windows runs it weekly by itself. */
const FRESH_DAYS = 7;
const DAY = 86_400;

function since(last: number, now: number): string {
  const days = Math.max(0, Math.floor((now - last) / DAY));
  return days === 0 ? t("today") : localized({ ko: `${days}일 전`, en: days === 1 ? "1 day ago" : `${days} days ago` });
}

interface Found {
  tune: TuneList;
  scan: TuneScan;
  startup: StartupEntry[];
  programs: Program[];
  at: number;
}

/**
 * Optimization of Windows: a scan lists what can be made faster, what is
 * safe is checked, and one button changes all that is checked. Nothing is
 * removed; settings and startup entries can be taken back.
 */
export function Optimize({ visible = true, onClean }: { visible?: boolean; onClean?: () => void }) {
  const [found, setFound] = useState<Found | null>(null);
  const [unread, setUnread] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [tab, setTab] = useState<Tab>("optimize");
  const [checked, setChecked] = useState<string[]>([]);
  /** While and after a run: the rows as they were when it started, and how each went. */
  const [run, setRun] = useState<{ rows: Candidate[]; states: Record<string, State>; finished: boolean } | null>(null);
  /** Startup entries this screen turned off, to turn on again when reverting. */
  const turnedOff = useRef<string[]>([]);
  /** What the last revert could not take back; `0` if all, `null` if there was none. */
  const [notReverted, setNotReverted] = useState<number | null>(null);
  const runRef = useRef(run);
  runRef.current = run;
  const [cache, setCache] = useState(cacheTotal());
  useEffect(() => onCacheTotal(() => setCache(cacheTotal())), []);

  const working = useRef(false);
  const round = useRef(0);
  const read = useCallback(async (fresh: boolean) => {
    if (working.current) return;
    const mine = ++round.current;
    setScanning(true);
    const api = await backend;
    const [tune, scan, startup, programs] = await Promise.all([
      api.tuneList().catch(() => null),
      api.tuneScan().catch(() => null),
      api.startupList().catch(() => null),
      api.programsList().catch(() => null),
    ]);
    if (mine !== round.current || working.current) return;
    setScanning(false);
    if (!tune || !scan) {
      setUnread(true);
      return;
    }
    setUnread(false);
    const next: Found = { tune, scan, startup: startup?.entries ?? [], programs: programs?.programs ?? [], at: Date.now() };
    setFound(next);
    if (fresh) {
      setRun(null);
      setChecked(candidatesOf(next).filter((candidate) => candidate.safe).map((candidate) => candidate.id));
    }
  }, []);
  // Read again whenever the screen is shown, unless a run goes on. A finished
  // run stays on view; only the tiles and tabs are brought up to date.
  useEffect(() => {
    if (visible && !working.current) void read(runRef.current === null);
  }, [visible, read]);

  const candidates = useMemo(() => (found ? candidatesOf(found) : []), [found]);
  const settled = useMemo(() => (found ? settledOf(found) : []), [found]);
  const rows = run?.rows ?? candidates;
  const picked = rows.filter((candidate) => checked.includes(candidate.id));
  const running = run !== null && !run.finished;
  const undoable = (found?.tune.undoable ?? false) || turnedOff.current.length > 0;

  const optimize = async () => {
    if (working.current || scanning || picked.length === 0) return;
    working.current = true;
    round.current += 1;
    setNotReverted(null);
    const states: Record<string, State> = {};
    const show = (finished = false) => setRun({ rows, states: { ...states }, finished });
    const mark = (list: Candidate[], state: State) => {
      for (const candidate of list) states[candidate.id] = state;
      show();
    };
    show();
    const api = await backend;
    const of = <K extends Act["kind"]>(kind: K) => picked.filter((candidate): candidate is Candidate & { act: Extract<Act, { kind: K }> } => candidate.act.kind === kind);
    // Startup entries together: those that need administrator rights with one request for them.
    const startups = of("startup");
    if (startups.length > 0) {
      mark(startups, "running");
      const outcome = await api.startupOffMany(startups.map((candidate) => candidate.act.id)).catch(() => null);
      for (const candidate of startups) {
        const id = candidate.act.id;
        states[candidate.id] = !outcome ? "failed" : outcome.done.includes(id) ? "done" : outcome.declined.includes(id) ? "declined" : "failed";
      }
      for (const id of outcome?.changed ?? []) if (!turnedOff.current.includes(id)) turnedOff.current.push(id);
      show();
    }
    for (const candidate of of("tune")) {
      mark([candidate], "running");
      states[candidate.id] = await api.tuneSet(candidate.act.key, candidate.act.value).then(
        () => "done" as const,
        () => "failed" as const,
      );
      show();
    }
    // All drives with one run of the optimizer, and one request for rights.
    const drives = of("drive");
    if (drives.length > 0) {
      mark(drives, "running");
      const outcome = await api.tuneOptimize(drives.map((candidate) => candidate.act.letter)).catch(() => null);
      for (const candidate of drives) states[candidate.id] = !outcome ? "failed" : outcome.declined ? "declined" : outcome.done.includes(candidate.act.letter) ? "done" : "failed";
    }
    show(true);
    working.current = false;
    // The tiles and the tabs show what is true now; the rows stay as they were run.
    void read(false);
  };

  const revert = async () => {
    if (working.current) return;
    working.current = true;
    round.current += 1;
    let left = 0;
    try {
      const api = await backend;
      if (found?.tune.undoable) {
        const tune = await api.tuneUndo().catch(() => null);
        left += tune ? tune.left : 1;
      }
      if (turnedOff.current.length > 0) {
        // What this screen turned off was on just before: it is turned on
        // again. A declined request for rights is not counted as a failure;
        // what is left can be taken back with another press.
        const back = await api.startupOnMany([...turnedOff.current]).catch(() => null);
        if (back) {
          // An entry that is gone since, as with a removed program, has nothing to take back.
          const failed = back.failed.filter((id) => back.list.entries.some((entry) => entry.id === id));
          turnedOff.current = [...failed, ...back.declined];
          left += failed.length;
        } else {
          left += turnedOff.current.length;
        }
      }
    } finally {
      working.current = false;
      await read(true);
      setNotReverted(left);
    }
  };

  const done = run ? Object.values(run.states).filter((state) => state === "done").length : 0;
  const current = run && !run.finished ? run.rows.find((candidate) => run.states[candidate.id] === "running") : undefined;
  const system = found?.scan.drives.find((drive) => drive.system) ?? found?.scan.drives[0];
  const on = found?.startup.filter((entry) => entry.enabled).length ?? 0;
  const memory = found?.scan.memory;

  return (
    <>
      <div className="head">
        <div className="seg">
          {(["optimize", "done", "manual"] as const).map((option) => (
            <span key={option} className={tab === option ? "on" : ""} onClick={() => setTab(option)}>
              {t(option === "optimize" ? "tabOptimize" : option === "done" ? "tabDone" : "tabManual")}
              <b className="num">{count(option === "optimize" ? rows.length : option === "done" ? settled.length : MANUAL.length)}</b>
            </span>
          ))}
        </div>
        <span className="sp" />
      </div>
      <div className="cont tune">
        {found && (
          <div className="ttiles">
            <div className="card ttile">
              <span className="lb">{t("startup")}</span>
              <b className="num">
                {t("switchOn")} {count(on)}
                <small>/ {count(found.startup.length)}</small>
              </b>
              <div className="bar">
                <i style={{ width: `${found.startup.length ? (on / found.startup.length) * 100 : 0}%`, background: "var(--warn)" }} />
              </div>
            </div>
            <div className="card ttile">
              <span className="lb">{t("memory")}</span>
              {memory ? (
                <>
                  <b className="num">
                    {Math.round((memory.used / memory.total) * 100)}%<small>{`${size(memory.used)} / ${size(memory.total)}`}</small>
                  </b>
                  <div className="bar">
                    <i style={{ width: `${(memory.used / memory.total) * 100}%` }} />
                  </div>
                </>
              ) : (
                <b className="sub">{t("unread")}</b>
              )}
            </div>
            <div className="card ttile">
              <span className="lb">{system ? `${system.letter}: ${t("freeSpace")}` : t("freeSpace")}</span>
              {system ? (
                <>
                  <b className="num">
                    {size(system.free)}
                    <small>/ {size(system.total)}</small>
                  </b>
                  <div className="bar">
                    <i style={{ width: `${system.total ? ((system.total - system.free) / system.total) * 100 : 0}%` }} />
                  </div>
                </>
              ) : (
                <b className="sub">{t("unread")}</b>
              )}
            </div>
            <div className="card ttile">
              <span className="lb">
                {t("cache")}
                <span className="sp" />
                <a onClick={() => onClean?.()}>{t("diskClean")}</a>
              </span>
              <b className="num">{cache === null ? "—" : size(cache)}</b>
              <div className="bar" hidden={cache === null}>
                <i style={{ width: `${cache && system && system.total > system.free ? Math.min(100, (cache / (system.total - system.free)) * 100) : 0}%`, background: "var(--safe)" }} />
              </div>
            </div>
          </div>
        )}
        {unread && <div className="card empty sub">{t("unread")}</div>}
        {found && tab === "optimize" && (
          <div className="card found tlist">
            <div className="thero">
              <MenuIcon name="gauge" from="#3fd6ee" to="#0898b5" />
              <div className="tbig">
                {run ? (
                  <b className="num">
                    {count(done)} / {count(picked.length)}
                  </b>
                ) : (
                  <b className="num">
                    {t("selectedNum")} {count(picked.length)} / {count(rows.length)}
                  </b>
                )}
                <span className="sub num">
                  {t("scannedAt")} {new Date(found.at).toLocaleString(undefined, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })}
                  {notReverted !== null && notReverted > 0 && (
                    <span className="tag warn">
                      {t("notRestored")} {count(notReverted)}
                    </span>
                  )}
                </span>
              </div>
              {run && !run.finished && (
                <div className="tprog">
                  <div className="bar">
                    <i style={{ width: `${(Object.values(run.states).filter((state) => state !== "running").length / Math.max(1, picked.length)) * 100}%` }} />
                  </div>
                  <span className="sub">{current?.name}</span>
                </div>
              )}
              <span className="sp" />
              {undoable && (
                <button className="btn" disabled={running || scanning} onClick={() => void revert()}>
                  <Icon name="back" />
                  {t("revert")}
                </button>
              )}
              <button className="btn" disabled={running || scanning} onClick={() => void read(true)}>
                <Icon name="scan" />
                {t("rescan")}
              </button>
              <button className="btn pri go" disabled={running || scanning || picked.length === 0 || (run?.finished ?? false)} onClick={() => void optimize()}>
                {t(running ? "optimizing" : "optimizeRun")}
              </button>
            </div>
            <div className="lhead trow">
              <Check
                state={picked.length === 0 ? false : picked.length === rows.length ? true : "some"}
                disabled={run !== null || rows.length === 0}
                onChange={(on) => setChecked(on ? rows.map((candidate) => candidate.id) : [])}
              />
              <span>{t("itemName")}</span>
              <span>{t("change")}</span>
              <span>{t("effect")}</span>
              <span>{t("grade")}</span>
              <span>{run ? t("state") : ""}</span>
            </div>
            <div className="lbody">
              {rows.length === 0 && <div className="sub none">{t("tabDone")}</div>}
              {GROUPS.map((group) => {
                const inGroup = rows.filter((candidate) => candidate.group === group);
                return inGroup.length === 0 ? null : (
                  <div key={group}>
                    <div className="tunegroup">
                      {t(group)}
                      <span className="num">{count(inGroup.length)}</span>
                    </div>
                    {inGroup.map((candidate) => {
                      const on = checked.includes(candidate.id);
                      const state = run?.states[candidate.id];
                      return (
                        <div key={candidate.id} className="lrow trow" onClick={() => run === null && setChecked((now) => (on ? now.filter((id) => id !== candidate.id) : [...now, candidate.id]))}>
                          <Check state={on} disabled={run !== null} onChange={(next) => setChecked((now) => (next ? [...now, candidate.id] : now.filter((id) => id !== candidate.id)))} />
                          <span className="nm">
                            <span title={candidate.name}>{candidate.name}</span>
                            {candidate.mark && <span className="tag lock">{t(candidate.mark)}</span>}
                          </span>
                          <span className="tchange">
                            <span className="sub">{candidate.now}</span>
                            <span className="arrow">→</span>
                            <b>{candidate.to}</b>
                          </span>
                          <span className="pt">{t(candidate.effect)}</span>
                          <span>{candidate.safe ? <span className="tag safe">{t("safe")}</span> : <span className="tag lock">{t("gradeOptional")}</span>}</span>
                          <span className="tstate">
                            {state === "done" && (
                              <span className="ok">
                                <Icon name="check" />
                                {t("doneMark")}
                              </span>
                            )}
                            {state === "failed" && <span className="tag warn">{t("failedMark")}</span>}
                            {state === "declined" && <span className="tag">{t("removalCancelled")}</span>}
                            {state === "running" && <span className="sub">{t("optimizing")}</span>}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                );
              })}
            </div>
          </div>
        )}
        {found && tab === "done" && (
          <div className="card found tlist">
            <div className="lhead tsimple">
              <span>{t("itemName")}</span>
              <span>{t("effect")}</span>
              <span className="r">{t("state")}</span>
            </div>
            <div className="lbody">
              {settled.map((item) => (
                <div key={item.id} className="lrow tsimple">
                  <span className="nm">
                    <span>{item.name}</span>
                  </span>
                  <span className="pt">{t(item.effect)}</span>
                  <span className="r ok">
                    <Icon name="check" />
                    {item.state}
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}
        {found && tab === "manual" && (
          <div className="card found tlist">
            <div className="lhead tsimple">
              <span>{t("itemName")}</span>
              <span>{t("effect")}</span>
              <span />
            </div>
            <div className="lbody">
              {MANUAL.map(([key, effect]) => (
                <div key={key} className="lrow tsimple">
                  <span className="nm">
                    <span>{t(key as TextKey)}</span>
                  </span>
                  <span className="pt">{t(effect)}</span>
                  <span className="r">
                    <button className="btn unbtn" onClick={() => void backend.then((api) => api.tuneOpen(key)).catch(() => {})}>
                      {t("openSettings")}
                    </button>
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </>
  );
}

const value = (list: TuneList, key: string) => list.settings.find((setting) => setting.key === key);

function candidatesOf(found: Found): Candidate[] {
  const list: Candidate[] = [];
  const on = t("switchOn");
  const off = t("switchOff");
  const startup: Candidate[] = [];
  for (const entry of found.startup) {
    if (!entry.enabled || entry.lock !== null) continue;
    const owner = programOf(entry, found.programs);
    // Checked beforehand only if it surely belongs to the program.
    const recommended = owner && surelyBelongs(owner, entry) ? owner.recommended : null;
    startup.push({
      id: `startup:${entry.id}`,
      group: "tuneStartup",
      name: entry.name,
      mark: recommended === null ? null : SHORT[recommended],
      now: on,
      to: off,
      effect: "effectBoot",
      // Only what the recommended cleanup lists: banks install it again when it is needed.
      safe: recommended !== null,
      act: { kind: "startup", id: entry.id },
    });
  }
  // What is checked comes first.
  list.push(...startup.filter((candidate) => candidate.safe), ...startup.filter((candidate) => !candidate.safe));
  for (const [key, effect] of SCREEN) {
    if (value(found.tune, key)?.value !== "on") continue;
    list.push({ id: `tune:${key}`, group: "tuneScreen", name: t(key as TextKey), mark: null, now: on, to: off, effect, safe: true, act: { kind: "tune", key, value: "off" } });
  }
  const plan = value(found.tune, "powerPlan");
  if (plan?.value === "balanced" && plan.choices.includes("high")) {
    list.push({
      id: "tune:powerPlan",
      group: "tunePower",
      name: t("powerPlan"),
      mark: null,
      now: t("planBalanced"),
      to: t("planHigh"),
      effect: "effectPower",
      // On a battery it runs out sooner.
      safe: found.scan.battery === false,
      act: { kind: "tune", key: "powerPlan", value: "high" },
    });
  }
  if (!found.scan.unread) {
    const now = found.at / 1000;
    for (const drive of found.scan.drives) {
      if (drive.last !== null && now - drive.last < FRESH_DAYS * DAY) continue;
      list.push({
        id: `drive:${drive.letter}`,
        group: "tuneStorage",
        name: `${t("optimizeDrives")} · ${drive.letter}:`,
        mark: null,
        now: drive.last === null ? t("noRecord") : since(drive.last, now),
        to: t("runNow"),
        effect: "effectDisk",
        // A drive Windows never optimized may be one it cannot.
        safe: drive.last !== null,
        act: { kind: "drive", letter: drive.letter },
      });
    }
  }
  return list;
}

function settledOf(found: Found): Settled[] {
  const list: Settled[] = [];
  for (const [key, effect] of SCREEN) {
    if (value(found.tune, key)?.value === "off") list.push({ id: key, name: t(key as TextKey), effect, state: t("switchOff") });
  }
  if (value(found.tune, "powerPlan")?.value === "high") list.push({ id: "powerPlan", name: t("powerPlan"), effect: "effectPower", state: t("planHigh") });
  if (!found.scan.unread) {
    const now = found.at / 1000;
    for (const drive of found.scan.drives) {
      if (drive.last !== null && now - drive.last < FRESH_DAYS * DAY) list.push({ id: `drive:${drive.letter}`, name: `${t("optimizeDrives")} · ${drive.letter}:`, effect: "effectDisk", state: since(drive.last, now) });
    }
  }
  return list;
}
