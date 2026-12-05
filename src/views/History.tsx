import { useCallback, useEffect, useState } from "react";
import { backend } from "../api";
import type { HistoryEntry, HistorySource, RevertStep } from "../api";
import { Check } from "../Check";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { count, parentOf, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Outcome } from "./RemoveDialog";

type SortKey = "date" | "size";
type Group = "all" | "remove" | "moved" | "settings" | "uninstall";

const SOURCES: Record<HistorySource, { name: TextKey; color: string; group: Exclude<Group, "all"> }> = {
  cleanup: { name: "diskClean", color: "#10b981", group: "remove" },
  large: { name: "bigFiles", color: "#3b82f6", group: "remove" },
  dupes: { name: "duplicates", color: "#6366f1", group: "remove" },
  organize: { name: "organize", color: "#f59f00", group: "moved" },
  uninstall: { name: "uninstallProgram", color: "#8b5cf6", group: "uninstall" },
  startup: { name: "startup", color: "#f97316", group: "settings" },
  tune: { name: "optimize", color: "#06b6d4", group: "settings" },
};

const GROUPS: { key: Group; name: TextKey }[] = [
  { key: "all", name: "all" },
  { key: "remove", name: "remove" },
  { key: "moved", name: "moved" },
  { key: "settings", name: "settings" },
  { key: "uninstall", name: "uninstall" },
];

const TUNE_NAMES: Record<string, TextKey> = { windowAnimation: "windowAnimation", controlAnimation: "controlAnimation", dragContents: "dragContents", powerPlan: "powerPlan" };

function when(milliseconds: number): string {
  return new Date(milliseconds).toLocaleString(undefined, { year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
}

function sourceOf(entry: HistoryEntry) {
  return SOURCES[entry.source] ?? SOURCES.cleanup;
}

/** A name as shown: settings by their own name. */
function nameOf(entry: HistoryEntry, name: string): string {
  return entry.source === "tune" && TUNE_NAMES[name] ? t(TUNE_NAMES[name]) : name;
}

/** Sent to the Recycle Bin, as opposed to removed for good. */
function inBin(entry: HistoryEntry): number {
  return entry.items.filter((item) => item.method === "recycle").reduce((sum, item) => sum + item.removed_bytes, 0);
}

function details(entry: HistoryEntry): string {
  const names = entry.names ?? [];
  switch (entry.source) {
    case "cleanup":
      return `${t("items")} ${count(entry.items.length)} · ${t("files")} ${count(entry.removed_files)}`;
    case "large":
    case "dupes":
      return `${t("files")} ${count(entry.removed_files)}`;
    case "organize":
      return [
        [entry.moves ?? 0, t("moved")],
        [entry.renames ?? 0, t("renamed")],
        [entry.folders ?? 0, t("newFolder")],
        [entry.copies ?? 0, t("copied")],
      ]
        .filter(([value]) => Number(value) > 0)
        .map(([value, name]) => `${name} ${count(Number(value))}`)
        .join(" · ");
    default:
      return names.length > 1 ? `${nameOf(entry, names[0])} ${t("andMore")} ${count(names.length - 1)}` : nameOf(entry, names[0] ?? "");
  }
}

function Tags({ entry }: { entry: HistoryEntry }) {
  const revert = entry.revert;
  const permanent = entry.source === "cleanup" && entry.items.length > 0 && entry.items.every((item) => item.method === "delete");
  const done = revert && revert.open === 0 && revert.restored > 0;
  const partly = revert && revert.open > 0 && (revert.restored > 0 || revert.given_up > 0 || entry.interrupted || entry.cancelled);
  return (
    <>
      {permanent && <span className="tag lock">{t("methodDelete")}</span>}
      {entry.interrupted && <span className="tag warn">{t("interrupted")}</span>}
      {entry.cancelled && <span className="tag warn">{t("removalCancelled")}</span>}
      {done && <span className="tag safe">{t("restored")}</span>}
      {partly && <span className="tag p">{t("partlyPossible")}</span>}
    </>
  );
}

/** Where a step stands, as a tag. */
export function StatusTag({ step }: { step: RevertStep }) {
  const [key, tone]: [TextKey, string] = {
    ready: [step.kind === "recycled" ? "methodRecycle" : "stPossible", "safe"] as [TextKey, string],
    done: ["restored", "safe"] as [TextKey, string],
    gone: [step.kind === "recycled" ? "stNotInBin" : "stGone", "lock"] as [TextKey, string],
    unclear: ["stUnclear", "lock"] as [TextKey, string],
    occupied: ["stOccupied", "warn"] as [TextKey, string],
    changed: ["stChanged", "warn"] as [TextKey, string],
    refused: ["stRefused", "warn"] as [TextKey, string],
    declined: ["removalCancelled", "lock"] as [TextKey, string],
    failed: ["stFailed", "warn"] as [TextKey, string],
  }[step.status];
  return <span className={`tag ${tone}`}>{t(key)}</span>;
}

function stepName(entry: HistoryEntry, step: RevertStep): string {
  if (step.kind === "tune") return nameOf({ ...entry, source: "tune" }, step.name);
  return step.name;
}

/** Shows what can be taken back of an entry, takes the checked steps back, and shows how that went. */
function RevertDialog({ entry, onClose }: { entry: HistoryEntry; onClose: (changed: boolean) => void }) {
  const [steps, setSteps] = useState<RevertStep[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<{ restored: number; not: RevertStep[] } | null>(null);

  useEffect(() => {
    let active = true;
    void backend.then(async (api) => {
      const found = await api.revertPlan(entry.id).catch(() => null);
      if (!active) return;
      setSteps(found);
      setFailed(found === null);
      setPicked(new Set((found ?? []).filter((step) => step.status === "ready").map((step) => step.index)));
    });
    return () => {
      active = false;
    };
  }, [entry.id]);

  const run = async () => {
    setRunning(true);
    const api = await backend;
    const outcome = await api.revertRun(entry.id, [...picked]).catch(() => null);
    setRunning(false);
    if (outcome) setResult(outcome);
    else setFailed(true);
  };

  const chosen = (steps ?? []).filter((step) => picked.has(step.index));
  const bytes = chosen.reduce((sum, step) => sum + (step.bytes ?? 0), 0);
  const hasBytes = (steps ?? []).some((step) => step.bytes !== null);
  const flip = (step: RevertStep) =>
    setPicked((current) => {
      const next = new Set(current);
      if (!next.delete(step.index)) next.add(step.index);
      return next;
    });

  return (
    <div className="veil">
      <div className="card ask removal back">
        {!result && (
          <>
            <h2>{t("revertConfirm")}</h2>
            {failed && <div className="row"><span className="tag warn">{t("cannotRead")}</span></div>}
            {steps && (
              <>
                <div className="figures">
                  <div>
                    <b className="num">{count(chosen.length)}</b>
                    <span className="sub">{t("restored")}</span>
                  </div>
                  <div>
                    <b className="num">{count(steps.length - chosen.length)}</b>
                    <span className="sub">{t("excluded")}</span>
                  </div>
                  {hasBytes && (
                    <div>
                      <b className="num">{size(bytes)}</b>
                      <span className="sub">{t("size")}</span>
                    </div>
                  )}
                </div>
                <div className="planhead">
                  <span />
                  <span>{t("items")}</span>
                  <span>{t("state")}</span>
                  <span className="r">{hasBytes ? t("size") : ""}</span>
                </div>
                <div className="planrows">
                  {steps.map((step) => {
                    const off = step.status !== "ready";
                    return (
                      <div key={step.index} className={`planrow${off ? " off" : ""}`} onClick={() => !off && flip(step)}>
                        <Check state={picked.has(step.index)} disabled={off} onChange={() => flip(step)} />
                        <div className="who">
                          <b title={stepName(entry, step)}>{stepName(entry, step)}</b>
                          {step.place && (
                            <span className="sub" title={step.place}>
                              {step.place}
                            </span>
                          )}
                        </div>
                        <StatusTag step={step} />
                        <b className="num r">{step.bytes !== null ? size(step.bytes) : ""}</b>
                      </div>
                    );
                  })}
                </div>
              </>
            )}
            <div className="askbtns">
              <button className="btn" autoFocus onClick={() => onClose(false)}>
                {t("cancel")}
              </button>
              <button className="btn pri" disabled={chosen.length === 0 || running} onClick={() => void run()}>
                {t("revertCount").replace("{n}", count(chosen.length))}
              </button>
            </div>
          </>
        )}
        {result && (
          <>
            <h2>
              {t("revertDone")}
              {result.not.length > 0 && <span className="tag warn">{t("partly")}</span>}
            </h2>
            <div className="figures">
              <div>
                <b className="num">{count(result.restored)}</b>
                <span className="sub">{t("restored")}</span>
              </div>
              <div>
                <b className="num">{count(result.not.length)}</b>
                <span className="sub">{t("notRestored")}</span>
              </div>
            </div>
            {result.not.length > 0 && (
              <>
                <div className="planhead done">
                  <span>{t("items")}</span>
                  <span>{t("state")}</span>
                </div>
                <div className="planrows">
                  {result.not.map((step) => (
                    <div key={step.index} className="planrow done">
                      <div className="who">
                        <b title={stepName(entry, step)}>{stepName(entry, step)}</b>
                        {step.place && <span className="sub">{step.place}</span>}
                      </div>
                      <StatusTag step={step} />
                    </div>
                  ))}
                </div>
              </>
            )}
            <div className="askbtns">
              <button className="btn pri" autoFocus onClick={() => onClose(true)}>
                {t("close")}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

/** Past removals and changes, newest first; a row opens to what was done, and what can be taken back is taken back from here. */
export function History() {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [damaged, setDamaged] = useState(0);
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const [group, setGroup] = useState<Group>("all");
  const [sort, setSort] = useState<{ key: SortKey; down: boolean }>({ key: "date", down: true });
  const [reverting, setReverting] = useState<HistoryEntry | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const load = useCallback(() => {
    let active = true;
    void backend.then(async (api) => {
      const found = await api.history().catch(() => null);
      if (!active) return;
      setEntries(found?.entries ?? null);
      setDamaged(found?.damaged ?? 0);
      setFailed(found === null);
    });
    return () => {
      active = false;
    };
  }, []);
  useEffect(load, [load]);

  const all = entries ?? [];
  const binned = all.reduce((sum, entry) => sum + inBin(entry), 0);
  const freed = all.reduce((sum, entry) => sum + entry.removed_bytes, 0) - binned;
  const shown = all.filter((entry) => group === "all" || sourceOf(entry).group === group);
  const value: Record<SortKey, (entry: HistoryEntry) => number> = { date: (entry) => entry.finished_at, size: (entry) => entry.removed_bytes };
  // Each entry keeps its place in the history as a tie-breaker, whatever the order shown.
  const rows = shown.map((entry, index) => ({ entry, index })).sort((a, b) => (value[sort.key](a.entry) - value[sort.key](b.entry)) * (sort.down ? -1 : 1) || a.index - b.index);
  const sortBy = (key: SortKey) => {
    setOpen(null);
    setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: true }));
  };
  const heading = (key: SortKey) => `sort${sort.key === key ? (sort.down ? " on" : " on up") : ""}`;

  return (
    <>
      <div className="head">
        {entries && (
          <div className="seg">
            {GROUPS.map((one) => (
              <span key={one.key} className={group === one.key ? "on" : ""} onClick={() => setGroup(one.key)}>
                {t(one.name)} <b className="num">{count(one.key === "all" ? all.length : all.filter((entry) => sourceOf(entry).group === one.key).length)}</b>
              </span>
            ))}
          </div>
        )}
        <span className="sp" />
        {entries && entries.length > 0 && (
          <div className="usage">
            <span className="sub">{t("freed")}</span>
            <b className="num">{size(freed)}</b>
            <span className="sub">{t("methodRecycle")}</span>
            <b className="num">{size(binned)}</b>
          </div>
        )}
      </div>
      <div className="cont">
        {failed && <div className="card empty sub">{t("cannotRead")}</div>}
        {entries && (
          <div className="card found">
            <div className="lhead hist">
              <span className={heading("date")} onClick={() => sortBy("date")}>
                {t("date")}
              </span>
              <span>{t("source")}</span>
              <span>{t("details")}</span>
              <span className={`r ${heading("size")}`} onClick={() => sortBy("size")}>
                {t("size")}
              </span>
              <span />
            </div>
            <div className="lbody">
              {damaged > 0 && (
                <div className="lrow hist damaged">
                  <span className="who">
                    <span className="tag warn num">
                      {t("cannotRead")} {count(damaged)}
                    </span>
                  </span>
                </div>
              )}
              {shown.length === 0 && damaged === 0 && <div className="sub none">{t("noHistory")}</div>}
              {rows.map(({ entry, index }) => {
                const key = entry.id || `${entry.finished_at}-${index}`;
                const paths = entry.items.flatMap((item) => item.paths ?? []);
                const source = sourceOf(entry);
                const removal = source.group === "remove";
                return (
                  <div key={key} className="group">
                    <div
                      className={`lrow hist${open === key ? " on" : ""}`}
                      onClick={() => setOpen(open === key ? null : key)}
                      onContextMenu={(event) => {
                        event.preventDefault();
                        const first = paths[0];
                        setMenu({
                          x: event.clientX,
                          y: event.clientY,
                          items: [
                            { icon: "back", label: t("revert"), disabled: !(entry.revert && entry.revert.open > 0), run: () => setReverting(entry) },
                            {
                              icon: "open",
                              label: t("openPlace"),
                              disabled: !first,
                              // What was moved away is no longer there; its folder still is, as a rule.
                              run: () => void backend.then((api) => api.reveal(first).catch(() => api.reveal(parentOf(first)))).catch(() => {}),
                            },
                            { icon: "log", label: t("fileList"), disabled: open === key, run: () => setOpen(key) },
                          ],
                        });
                      }}
                    >
                      <span className="num who">
                        <i className={`twist${open === key ? " open" : ""}`} />
                        {when(entry.finished_at)}
                      </span>
                      <span className="knd">
                        <i style={{ background: source.color }} />
                        {t(source.name)}
                      </span>
                      <span className="what">
                        <span className="fit" title={details(entry)}>
                          {details(entry)}
                        </span>
                        <Tags entry={entry} />
                      </span>
                      <b className="num r">{removal ? size(entry.removed_bytes) : ""}</b>
                      {entry.revert && entry.revert.open > 0 ? (
                        <button
                          className="btn"
                          onClick={(event) => {
                            event.stopPropagation();
                            setReverting(entry);
                          }}
                        >
                          {t("revert")}
                        </button>
                      ) : (
                        <span />
                      )}
                    </div>
                    {open === key && (
                      <div className="hopen">
                        {removal && entry.items.map((item) => <Outcome key={item.rule} item={item} />)}
                        {paths.map((path) => (
                          <div key={path} className="path one" title={path}>
                            {path}
                          </div>
                        ))}
                        {!removal &&
                          (entry.names ?? []).map((name) => (
                            <div key={name} className="path one">
                              {nameOf(entry, name)}
                            </div>
                          ))}
                        {!removal && !(entry.names ?? []).length && <div className="path one">{details(entry)}</div>}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
      {reverting && (
        <RevertDialog
          entry={reverting}
          onClose={(changed) => {
            setReverting(null);
            if (changed) load();
          }}
        />
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}
