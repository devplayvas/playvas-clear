import { useEffect, useRef, useState } from "react";
import { backend } from "../api";
import type { Backend, FoundFile, RemoveResult, RemoveSource, RemovedItem } from "../api";
import { Check } from "../Check";
import { count, percent, size } from "../format";
import { localized, t } from "../i18n";

export interface RemoveRow {
  key: string;
  name: string;
  note?: string;
  method: "delete" | "recycle";
  size: number;
  synced?: boolean;
  document?: boolean;
  /** Removed for good though it is not regenerated, like the Recycle Bin. */
  warn?: boolean;
}

/** A kind of file the user has to confirm separately before it is removed. */
export interface Caution {
  key: "synced" | "documents" | "history";
  count: number;
  note: string;
}

/** What is about to be removed, as the confirmation window lists it. */
export interface RemovePlan {
  source: RemoveSource;
  bytes: number;
  /** The figures above the list, e.g. the number of items and of files. */
  figures: { value: string; label: string }[];
  rows: RemoveRow[];
  /** Each of these has to be ticked before the removal can start. */
  cautions?: Caution[];
  /** Personal files may be among what is removed, as in the Recycle Bin. */
  personal?: boolean;
  /** Asks the core to start, naming what was confirmed; the outcome arrives as an event. */
  start: (api: Backend, confirmed: string[]) => Promise<void>;
}

/** Marks a file in a synchronized folder and a document. */
export function Marks({ synced, document }: { synced?: boolean; document?: boolean }) {
  return (
    <>
      {synced && <span className="tag p">{t("synced")}</span>}
      {document && <span className="tag warn">{t("kindDocument")}</span>}
    </>
  );
}

/** What has to be confirmed separately for a selection of files. */
export function cautionsOf(files: FoundFile[]): Caution[] {
  const synced = files.filter((file) => file.synced);
  const documents = files.filter((file) => file.document);
  const names = (list: FoundFile[]) => list.slice(0, 2).map((file) => file.name).join(" · ") + (list.length > 2 ? ` ${t("more")} ${count(list.length - 2)}` : "");
  const found: Caution[] = [];
  if (synced.length > 0) found.push({ key: "synced", count: synced.length, note: t("syncedNote") });
  if (documents.length > 0) found.push({ key: "documents", count: documents.length, note: names(documents) });
  return found;
}

/** The rule id of emptying the Recycle Bin. */
export const BIN_RULE = "recycle.bin";

const sum = (rows: RemoveRow[], method: RemoveRow["method"]) => rows.filter((row) => row.method === method).reduce((total, row) => total + row.size, 0);

interface Props {
  plan: RemovePlan;
  /** `result` is null unless something was removed; `stale` tells that the lists must be read again. */
  onClose: (result: RemoveResult | null, stale: boolean) => void;
}

export function itemName(item: RemovedItem): string {
  if (item.rule === "large") return t("bigFiles");
  if (item.rule === "dupes") return t("duplicates");
  return localized({ ko: item.name_ko, en: item.name_en });
}

const CAUTION_TAGS: Record<Caution["key"], [string, "synced" | "kindDocument" | "history"]> = { synced: ["p", "synced"], documents: ["warn", "kindDocument"], history: ["p", "history"] };

/** Space freed is what was removed for good; what went to the Recycle Bin is still taken. */
function Amounts({ freed, binned, rest }: { freed: number; binned: number; rest: { value: string; label: string }[] }) {
  return (
    <div className="figures">
      {(freed > 0 || binned === 0) && (
        <div>
          <b className="num">{size(freed)}</b>
          <span className="sub">{t("freed")}</span>
        </div>
      )}
      {binned > 0 && (
        <div>
          <b className="num">{size(binned)}</b>
          <span className="sub">{t("methodRecycle")}</span>
        </div>
      )}
      {rest.map((figure) => (
        <div key={figure.label}>
          <b className="num">{figure.value}</b>
          <span className="sub">{figure.label}</span>
        </div>
      ))}
    </div>
  );
}

export function Method({ method, warn }: { method: "delete" | "recycle"; warn?: boolean }) {
  return <span className={`tag ${warn ? "warn" : method === "delete" ? "safe" : "p"}`}>{t(method === "delete" ? "methodDelete" : "methodRecycle")}</span>;
}

/** What a removal did for one item, with what it left alone and why. */
export function Outcome({ item }: { item: RemovedItem }) {
  return (
    <div className="outrow">
      <div className="who">
        <b title={itemName(item)}>{itemName(item)}</b>
        {item.skipped_running && (
          <span className="tag warn">
            {t("runningNow")} · {t("skipped")}
          </span>
        )}
        {item.failed > 0 && (
          <span className="tag warn num" title={item.messages.join("\n")}>
            {t("refFailed")} {count(item.failed)}
          </span>
        )}
        {item.changed > 0 && (
          <span className="tag lock num">
            {t("refChanged")} {count(item.changed)}
          </span>
        )}
        {item.refused > 0 && (
          <span className="tag lock num">
            {t("refProtected")} {count(item.refused)}
          </span>
        )}
        {item.missing > 0 && (
          <span className="tag lock num">
            {t("refMissing")} {count(item.missing)}
          </span>
        )}
      </div>
      <Method method={item.method} warn={item.rule === BIN_RULE} />
      <span className="num r sub">
        {t(item.rule === BIN_RULE ? "items" : "files")} {count(item.removed_files)}
      </span>
      <b className="num r">{size(item.removed_bytes)}</b>
    </div>
  );
}

/**
 * Lists what is about to be removed and asks before anything happens; then
 * shows the removal while it runs and what it did. Nothing is removed unless
 * the button that names the amount is pressed; the button that has the focus
 * is the one that cancels.
 */
export function RemoveDialog({ plan, onClose }: Props) {
  const [stage, setStage] = useState<"confirm" | "running" | "done" | "failed">("confirm");
  const [progress, setProgress] = useState({ files: 0, bytes: 0 });
  const [result, setResult] = useState<RemoveResult | null>(null);
  // True from the moment the removal is requested until its result arrives.
  // Events outside that span belong to nothing this window started.
  const running = useRef(false);
  /** The cautions the user ticked. */
  const [confirmed, setConfirmed] = useState<string[]>([]);
  const cautions = plan.cautions ?? [];
  const cleared = cautions.every((caution) => confirmed.includes(caution.key));
  const listening = useRef<Promise<void> | null>(null);
  const source = plan.source;

  useEffect(() => {
    const stops: (() => void)[] = [];
    let active = true;
    listening.current = backend.then(async (api) => {
      const offProgress = await api.onRemoveProgress((event) => {
        if (running.current && event.source === source) setProgress({ files: event.files, bytes: event.bytes });
      });
      const offDone = await api.onRemoveDone((event) => {
        if (!running.current || event.source !== source) return;
        running.current = false;
        setResult(event);
        setStage("done");
      });
      if (active) stops.push(offProgress, offDone);
      else {
        offProgress();
        offDone();
      }
    });
    return () => {
      active = false;
      stops.forEach((stop) => stop());
    };
  }, [source]);

  const close = () => {
    if (stage === "running") return;
    onClose(result, stage !== "confirm");
  };
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") latest.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const run = async () => {
    if (running.current || !cleared) return;
    running.current = true;
    setStage("running");
    try {
      await listening.current;
      await plan.start(await backend, confirmed);
    } catch {
      running.current = false;
      setStage("failed");
    }
  };

  const permanent = plan.rows.every((row) => row.method === "delete");

  return (
    <div className="veil">
      <div className="card ask removal">
        {stage === "confirm" && (
          <>
            <h2>{t("reviewRemoval")}</h2>
            <Amounts freed={sum(plan.rows, "delete")} binned={sum(plan.rows, "recycle")} rest={plan.figures} />
            <div className="planhead">
              <span>{t("items")}</span>
              <span>{t("method")}</span>
              <span className="r">{t("size")}</span>
            </div>
            <div className="planrows">
              {plan.rows.map((row) => (
                <div key={row.key} className="planrow">
                  <div className="who">
                    <b title={row.name}>{row.name}</b>
                    <Marks synced={row.synced} document={row.document} />
                    {row.note && (
                      <span className="sub" title={row.note}>
                        {row.note}
                      </span>
                    )}
                  </div>
                  <Method method={row.method} warn={row.warn} />
                  <b className="num r">{size(row.size)}</b>
                </div>
              ))}
            </div>
            {source === "cleanup" && permanent && !plan.personal && <div className="assure">{t("notIncluded")}</div>}
            {cautions.map((caution) => {
              const on = confirmed.includes(caution.key);
              const flip = () => setConfirmed((current) => (on ? current.filter((key) => key !== caution.key) : [...current, caution.key]));
              return (
                <div key={caution.key} className="caution" onClick={flip}>
                  <Check state={on} onChange={flip} />
                  <span className={`tag ${CAUTION_TAGS[caution.key][0]} num`}>
                    {t(CAUTION_TAGS[caution.key][1])} {count(caution.count)}
                  </span>
                  <span className="fit" title={caution.note}>
                    {caution.note}
                  </span>
                </div>
              );
            })}
            <div className="askbtns">
              {cautions.length > 0 && (
                <span className="sub num pending">
                  {t("adviceReview")} {count(cautions.filter((caution) => confirmed.includes(caution.key)).length)} / {count(cautions.length)}
                </span>
              )}
              <button className="btn" autoFocus onClick={close}>
                {t("cancel")}
              </button>
              <button className="btn pri" disabled={!cleared} onClick={() => void run()}>
                {size(plan.bytes)} {t("remove")}
              </button>
            </div>
          </>
        )}
        {stage === "running" && (
          <>
            <h2>{t("removing")}</h2>
            <div className="bar big">
              <i style={{ width: `${percent(progress.bytes, plan.bytes)}%` }} />
            </div>
            <div className="sub num runline">
              {size(progress.bytes)} / {size(plan.bytes)} · {t("files")} {count(progress.files)}
            </div>
            <div className="askbtns">
              <button className="btn" onClick={() => void backend.then((api) => api.removeCancel())}>
                {t("cancel")}
              </button>
            </div>
          </>
        )}
        {stage === "done" && result && (
          <>
            <h2>
              {t("removalDone")}
              {result.cancelled && <span className="tag warn">{t("removalCancelled")}</span>}
            </h2>
            <Amounts
              freed={result.items.filter((item) => item.method === "delete").reduce((total, item) => total + item.removed_bytes, 0)}
              binned={result.items.filter((item) => item.method === "recycle").reduce((total, item) => total + item.removed_bytes, 0)}
              rest={
                // Items of the Recycle Bin are counted on their own line, not as files.
                result.items.every((item) => item.rule === BIN_RULE)
                  ? [{ value: count(result.removed_files), label: t("items") }]
                  : [{ value: count(result.items.filter((item) => item.rule !== BIN_RULE).reduce((total, item) => total + item.removed_files, 0)), label: t("files") }]
              }
            />
            {result.recorded === false && (
              <div className="row">
                <span className="tag warn">{t("notRecorded")}</span>
              </div>
            )}
            <div className="planrows">
              {result.items.map((item) => (
                <Outcome key={item.rule} item={item} />
              ))}
            </div>
            <div className="askbtns">
              <button className="btn pri" autoFocus onClick={close}>
                {t("close")}
              </button>
            </div>
          </>
        )}
        {stage === "failed" && (
          <>
            <h2>{t("cannotRemove")}</h2>
            <div className="askbtns">
              <button className="btn pri" autoFocus onClick={close}>
                {t("close")}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
