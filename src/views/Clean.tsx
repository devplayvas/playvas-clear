import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { CleanItem, CleanLocation, CleanScan } from "../api";
import { Check } from "../Check";
import { count, size } from "../format";
import { localized, t } from "../i18n";
import { Icon } from "../icons";
import { PickBar } from "./PickBar";
import { Method, RemoveDialog } from "./RemoveDialog";
import type { RemovePlan } from "./RemoveDialog";

interface Props {
  visible: boolean;
  /** Reports what the status bar of the window should show. */
  onStatus: (parts: string[]) => void;
  /** A cleanup rule another screen asks to show; the counter makes repeated requests distinct. */
  focus: { rule: string; request: number } | null;
}

const LEVELS = ["safe", "review"] as const;
const BADGES = ["#f59e0b", "#2563eb", "#22a06b", "#8b5cf6", "#0ea5e9", "#64748b", "#e5484d"];
const PAGE = 200;

/** A steady colour for the letter badge of a rule. */
function badge(id: string): string {
  let sum = 0;
  for (const letter of id) sum = (sum * 31 + letter.charCodeAt(0)) % 997;
  return BADGES[sum % BADGES.length];
}

/** The part of a location that tells it from the others; the profile in front of it is the same for all. */
function brief(path: string): string {
  const inside = /\\AppData\\(?:Local|Roaming|LocalLow)\\/i.exec(path);
  if (inside) return path.slice(inside.index + inside[0].length);
  return path.split("\\").slice(-2).join("\\");
}

function when(milliseconds: number): string {
  return new Date(milliseconds).toLocaleString(undefined, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
}

/** The files a rule found in one location, a page at a time. */
function FileList({ item, location, onClose }: { item: CleanItem; location: CleanLocation; onClose: () => void }) {
  const [files, setFiles] = useState<{ path: string; size: number }[]>([]);
  const [total, setTotal] = useState(location.files);
  const more = useCallback(
    async (offset: number) => {
      const page = await (await backend).cleanupFiles(item.id, location.index, offset, PAGE).catch(() => null);
      if (!page) return;
      setTotal(page.total);
      setFiles((current) => (offset === current.length ? [...current, ...page.files] : current));
    },
    [item.id, location.index],
  );
  useEffect(() => {
    void more(0);
  }, [more]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const prefix = location.path.replace(/\\$/, "").length + 1;
  return (
    <div className="veil" onClick={onClose}>
      <div className="card ask removal" onClick={(event) => event.stopPropagation()}>
        <h2>
          {localized(item.name)}
          <span className="sub num">
            {t("files")} {count(total)} · {size(location.bytes)}
          </span>
        </h2>
        <div className="path one" title={location.path}>
          {location.path}
        </div>
        <div className="planrows files">
          {files.map((file) => (
            <div key={file.path} className="filerow">
              <span title={file.path}>{file.path.slice(prefix)}</span>
              <span className="num r sub">{size(file.size)}</span>
            </div>
          ))}
          {files.length < total && (
            <div className="filerow more" onClick={() => void more(files.length)}>
              {t("showMore")}
            </div>
          )}
        </div>
        <div className="askbtns">
          <button className="btn" autoFocus onClick={onClose}>
            {t("close")}
          </button>
        </div>
      </div>
    </div>
  );
}

export function Clean({ visible, onStatus, focus }: Props) {
  const [scan, setScan] = useState<CleanScan | null>(null);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const [scannedAt, setScannedAt] = useState(0);
  /** Selected location indices by rule id. */
  const [checked, setChecked] = useState<Record<string, number[]>>({});
  /** The rule whose details are shown, and the location the buttons below act on. */
  const [picked, setPicked] = useState<string | null>(null);
  const [spot, setSpot] = useState(0);
  const [plan, setPlan] = useState<RemovePlan | null>(null);
  const [listing, setListing] = useState<{ item: CleanItem; location: CleanLocation } | null>(null);
  // The latest scan request; answers to earlier ones are dropped.
  const round = useRef(0);
  // A rule to show once the scan that is under way has finished.
  const wanted = useRef<string | null>(null);
  const started = useRef(false);
  const busy = useRef(false);
  const shown = useRef<CleanScan | null>(null);
  shown.current = scan;
  const decided = useRef(checked);
  decided.current = checked;

  const rescan = useCallback(async () => {
    round.current += 1;
    const mine = round.current;
    started.current = true;
    busy.current = true;
    setLoading(true);
    setFailed(false);
    try {
      const found = await (await backend).cleanupScan();
      if (mine !== round.current) return;
      found.items.sort((a, b) => b.bytes - a.bytes || a.id.localeCompare(b.id));
      setScan(found);
      setScannedAt(Date.now());
      // Only what is regenerated automatically starts out selected, and
      // nothing a running program still uses. What the user decided about
      // a location in the scan shown before stays as it was.
      const before = shown.current;
      const marks = decided.current;
      const preset: Record<string, number[]> = {};
      for (const item of found.items) {
        if (item.running.length > 0) continue;
        const known = before?.items.find((other) => other.id === item.id);
        const indices = item.locations
          .filter((location) => {
            const old = known?.locations.find((other) => other.path === location.path);
            return old ? (marks[item.id]?.includes(old.index) ?? false) : item.level === "safe";
          })
          .map((location) => location.index);
        if (indices.length > 0) preset[item.id] = indices;
      }
      setChecked(preset);
      const asked = wanted.current;
      wanted.current = null;
      setPicked((current) => [asked, current].find((id) => id && found.items.some((item) => item.id === id)) ?? found.items[0]?.id ?? null);
      setSpot(0);
    } catch {
      if (mine !== round.current) return;
      setScan(null);
      setFailed(true);
    } finally {
      if (mine === round.current) {
        busy.current = false;
        setLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    if (visible && !started.current) void rescan();
  }, [visible, rescan]);

  const request = focus?.request;
  useEffect(() => {
    if (!focus) return;
    if (shown.current?.items.some((item) => item.id === focus.rule)) {
      setPicked(focus.rule);
      setSpot(0);
    } else {
      // What was found here is older than what the other screen saw.
      wanted.current = focus.rule;
      if (started.current && !busy.current) void rescan();
    }
    // Only a new request counts, not a new object with the same content.
  }, [request]);

  const items = useMemo(() => scan?.items ?? [], [scan]);
  const chosen = useMemo(() => {
    let bytes = 0;
    let files = 0;
    let rules = 0;
    for (const item of items) {
      const indices = checked[item.id] ?? [];
      if (indices.length === 0) continue;
      rules += 1;
      for (const location of item.locations) {
        if (!indices.includes(location.index)) continue;
        bytes += location.bytes;
        files += location.files;
      }
    }
    return { bytes, files, rules };
  }, [items, checked]);

  useEffect(() => {
    if (!visible) return;
    onStatus(scan && scannedAt ? [`${t("scanned")} ${when(scannedAt)}`, `${t("items")} ${count(items.length)}`] : []);
  }, [visible, scan, scannedAt, items, onStatus]);

  const stateOf = (item: CleanItem): boolean | "some" => {
    const selected = checked[item.id]?.length ?? 0;
    return selected === 0 ? false : selected === item.locations.length ? true : "some";
  };
  const setItem = (item: CleanItem, on: boolean) =>
    setChecked((current) => {
      const next = { ...current };
      if (on) next[item.id] = item.locations.map((location) => location.index);
      else delete next[item.id];
      return next;
    });
  const setLocation = (item: CleanItem, index: number, on: boolean) =>
    setChecked((current) => {
      const next = { ...current };
      const rest = (current[item.id] ?? []).filter((other) => other !== index);
      if (on) rest.push(index);
      if (rest.length > 0) next[item.id] = rest;
      else delete next[item.id];
      return next;
    });

  const review = () => {
    if (!scan || chosen.rules === 0) return;
    const selection = items.filter((item) => (checked[item.id]?.length ?? 0) > 0).map((item) => ({ item, locations: checked[item.id] }));
    setPlan({
      source: "cleanup",
      bytes: chosen.bytes,
      figures: [
        { value: count(chosen.rules), label: t("items") },
        { value: count(chosen.files), label: t("files") },
      ],
      rows: selection.map(({ item, locations }) => ({
        key: item.id,
        name: localized(item.name),
        note: locations.length < item.locations.length ? `${t("location")} ${locations.length}/${item.locations.length}` : undefined,
        method: item.method,
        size: item.locations.filter((location) => locations.includes(location.index)).reduce((sum, location) => sum + location.bytes, 0),
      })),
      start: (api) =>
        api.cleanupRun(
          scan.scan,
          selection.map(({ item, locations }) => ({ rule: item.id, locations })),
        ),
    });
  };

  const detail = items.find((item) => item.id === picked) ?? null;
  const place = detail ? (detail.locations[spot] ?? detail.locations[0]) : null;

  return (
    <>
      <div className="head">
        <h1>{t("diskClean")}</h1>
        <span className="sp" />
        {loading && (
          <span className="sub row">
            <i className="spin" />
            {t("scanning")}
          </span>
        )}
        <button className="btn" disabled={loading} onClick={() => void rescan()}>
          <Icon name="scan" />
          {t("rescan")}
        </button>
      </div>
      <div className="cont">
        {failed && <div className="card empty sub">{t("failed")}</div>}
        {scan && items.length === 0 && <div className="card empty sub">{t("nothingToClean")}</div>}
        {scan && items.length > 0 && (
          <>
            <div className="split clean">
              <div className="card found">
                <div className="lbody">
                  {LEVELS.map((level) => {
                    const group = items.filter((item) => item.level === level);
                    if (group.length === 0) return null;
                    const total = group.reduce((sum, item) => sum + item.bytes, 0);
                    const selected = group.reduce(
                      (sum, item) => sum + item.locations.filter((location) => checked[item.id]?.includes(location.index)).reduce((part, location) => part + location.bytes, 0),
                      0,
                    );
                    return (
                      <div key={level} className="group">
                        <div className="ghead">
                          <span className={`tag ${level === "safe" ? "safe" : "warn"}`}>{t(level === "safe" ? "safe" : "adviceReview")}</span>
                          <span className="sub fit">{t(level === "safe" ? "levelSafeNote" : "levelReviewNote")}</span>
                          <span className="sp" />
                          <span className="sub num">
                            {t("selected")} {size(selected)} / {size(total)}
                          </span>
                        </div>
                        {group.map((item) => {
                          const busy = item.running.length > 0;
                          return (
                            <div
                              key={item.id}
                              className={`crow${item.id === picked ? " on" : ""}`}
                              onClick={() => {
                                setPicked(item.id);
                                setSpot(0);
                              }}
                            >
                              <Check state={stateOf(item)} disabled={busy || loading} onChange={(on) => setItem(item, on)} />
                              <i className="badge" style={{ background: badge(item.id) }}>
                                {localized(item.name).slice(0, 1)}
                              </i>
                              <div className="grow">
                                <div className="nm">
                                  <span title={localized(item.name)}>{localized(item.name)}</span>
                                </div>
                                <div className="path one num">
                                  {item.locations.length > 1 && `${t("location")} ${count(item.locations.length)} · `}
                                  {t("files")} {count(item.files)}
                                </div>
                              </div>
                              <span className="marks">{busy && <span className="tag p">{t("runningNow")}</span>}</span>
                              <b className="num r">{size(item.bytes)}</b>
                            </div>
                          );
                        })}
                      </div>
                    );
                  })}
                </div>
              </div>
              {detail && place && (
                <div className="card detail">
                  <div className="dhead">
                    <i className="badge" style={{ background: badge(detail.id) }}>
                      {localized(detail.name).slice(0, 1)}
                    </i>
                    <b title={localized(detail.name)}>{localized(detail.name)}</b>
                    <span className="sp" />
                    <span className={`tag ${detail.level === "safe" ? "safe" : "warn"}`}>{t(detail.level === "safe" ? "safe" : "adviceReview")}</span>
                  </div>
                  <div className="k">
                    <span>{t("contents")}</span>
                    <span>{localized(detail.contents)}</span>
                    <span>{t("afterRemoval")}</span>
                    <span>{localized(detail.after)}</span>
                    <span>{t("keeps")}</span>
                    <span>{localized(detail.keeps)}</span>
                    <span>{t("method")}</span>
                    <span>
                      <Method method={detail.method} />
                    </span>
                    {detail.running.length > 0 && (
                      <>
                        <span>{t("state")}</span>
                        <span className="row">
                          <span className="tag p">{t("runningNow")}</span>
                          <span className="fit">
                            {detail.running.join(" · ")} {t("closeFirst")}
                          </span>
                        </span>
                      </>
                    )}
                  </div>
                  <div className="lochead">
                    <Check state={stateOf(detail)} disabled={detail.running.length > 0 || loading} onChange={(on) => setItem(detail, on)} />
                    <span>
                      {t("location")} {count(detail.locations.length)}
                    </span>
                    <span className="r">{t("size")}</span>
                  </div>
                  <div className="locs">
                    {detail.locations.map((location, index) => (
                      <div key={location.index} className={`loc${place === location ? " on" : ""}`} onClick={() => setSpot(index)}>
                        <Check
                          state={checked[detail.id]?.includes(location.index) ?? false}
                          disabled={detail.running.length > 0 || loading}
                          onChange={(on) => setLocation(detail, location.index, on)}
                        />
                        <span className="path one" title={location.path}>
                          {brief(location.path)}
                        </span>
                        <b className="num r">{size(location.bytes)}</b>
                      </div>
                    ))}
                  </div>
                  <div className="dbtns">
                    <button className="btn" onClick={() => void backend.then((api) => api.reveal(place.path))}>
                      <Icon name="open" />
                      {t("reveal")}
                    </button>
                    <button className="btn num" onClick={() => setListing({ item: detail, location: place })}>
                      {t("fileList")} {count(place.files)}
                    </button>
                  </div>
                </div>
              )}
            </div>
            <PickBar
              bytes={chosen.bytes}
              note={`${t("items")} ${count(chosen.rules)} · ${t("files")} ${count(chosen.files)}`}
              empty={chosen.rules === 0 || loading}
              onClear={() => setChecked({})}
              onReview={review}
            />
          </>
        )}
      </div>
      {listing && <FileList item={listing.item} location={listing.location} onClose={() => setListing(null)} />}
      {plan && (
        <RemoveDialog
          plan={plan}
          onClose={(_result, stale) => {
            setPlan(null);
            // A removal uses up the scan it was selected from.
            if (stale) void rescan();
          }}
        />
      )}
    </>
  );
}
