import { useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { FileFacts, Program, StartupEntry, StartupList } from "../api";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { count, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";
import { programOf } from "../links";

type SortKey = "name" | "publisher" | "place" | "state";
type Shown = "all" | "on" | "off";

const LOCKS: Record<NonNullable<StartupEntry["lock"]>, TextKey> = { system: "lockSystem", security: "lockSecurity", unknown: "lockUnknown" };
const BADGES = ["#f59e0b", "#2563eb", "#22a06b", "#8b5cf6", "#0ea5e9", "#64748b", "#e5484d"];

/** A steady colour for the letter badge of a program. */
function badge(name: string): string {
  let sum = 0;
  for (const letter of name) sum = (sum * 31 + letter.charCodeAt(0)) % 997;
  return BADGES[sum % BADGES.length];
}

function place(entry: StartupEntry): string {
  return `${t(entry.source === "folder" ? "placeFolder" : entry.source === "service" ? "placeService" : "placeRegistry")} · ${t(entry.scope === "user" ? "scopeUser" : "scopeMachine")}`;
}

const RUN = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/** Where Windows keeps the registration of an entry. */
function registration(entry: StartupEntry): string {
  if (entry.source === "run") return `${entry.scope === "user" ? "HKCU" : "HKLM"}\\${RUN}`;
  if (entry.source === "run32") return "HKLM\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
  if (entry.source === "service") return `HKLM\\SYSTEM\\CurrentControlSet\\Services\\${entry.id.split("/").slice(2).join("/")}`;
  return place(entry);
}

const SIGNATURES: Record<NonNullable<FileFacts["signature"]>, [TextKey, string]> = { valid: ["sigValid", "safe"], unsigned: ["sigUnsigned", "lock"], invalid: ["sigInvalid", "warn"] };

/**
 * The programs that start with Windows, each with a switch. Switching
 * changes what Task Manager changes; nothing is removed, and what was
 * changed since the application started can be reverted at once.
 */
export function Startup({ onPrograms }: { onPrograms?: () => void }) {
  const [list, setList] = useState<StartupList | null>(null);
  /** The list could not be read; that is not the same as an empty list. */
  const [unread, setUnread] = useState(false);
  const [shown, setShown] = useState<Shown>("all");
  /** The entries a filter showed when it was chosen: a row stays where it is when its switch is pressed. */
  const [filtered, setFiltered] = useState<Set<string> | null>(null);
  /** Changes a revert could not take back. */
  const [left, setLeft] = useState(0);
  const [sort, setSort] = useState<{ key: SortKey; down: boolean }>({ key: "state", down: false });
  /** The entry whose switch is being written, and the last one that could not be. */
  const [busy, setBusy] = useState<string | null>(null);
  const [refused, setRefused] = useState<{ id: string; text: TextKey } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  /** The entry shown on the right; the first of the list when none was picked. */
  const [focus, setFocus] = useState<string | null>(null);
  const [programs, setPrograms] = useState<Program[]>([]);
  /** Size and signature of the files looked at, by path. */
  const [facts, setFacts] = useState<Record<string, FileFacts>>({});

  const working = useRef(false);
  const round = useRef(0);
  working.current = busy !== null;
  useEffect(() => {
    let active = true;
    const read = async () => {
      if (working.current) return;
      const mine = ++round.current;
      const found = await (await backend).startupList().catch(() => null);
      // A change made in the meantime knows better.
      if (!active || working.current || mine !== round.current) return;
      setList(found);
      setUnread(found === null);
    };
    const onFocus = () => void read();
    void read();
    void backend.then((api) => api.programsList()).then((found) => active && setPrograms(found.programs), () => {});
    window.addEventListener("focus", onFocus);
    return () => {
      active = false;
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  const entries = useMemo(() => list?.entries ?? [], [list]);
  const on = entries.filter((entry) => entry.enabled).length;

  const rows = useMemo(() => {
    const turn = sort.down ? -1 : 1;
    const value: Record<SortKey, (entry: StartupEntry) => string> = {
      name: (entry) => entry.name,
      publisher: (entry) => entry.publisher,
      place: (entry) => place(entry),
      // What can be switched first. Whether an entry is on does not move
      // it: a row must stay where it is when its switch is pressed.
      state: (entry) => `${entry.lock ? 2 : entry.admin ? 1 : 0}${entry.lock ?? ""}`,
    };
    return entries
      .filter((entry) => filtered === null || filtered.has(entry.id))
      .sort((a, b) => value[sort.key](a).localeCompare(value[sort.key](b)) * turn || a.name.localeCompare(b.name));
  }, [entries, filtered, sort]);
  const chosen = rows.find((entry) => entry.id === focus) ?? rows[0] ?? null;
  const file = chosen?.path ?? null;
  useEffect(() => {
    if (!file || facts[file]) return;
    let active = true;
    void backend
      .then((api) => api.fileFacts(file))
      .then((found) => active && setFacts((known) => ({ ...known, [file]: found })), () => {});
    return () => {
      active = false;
    };
  }, [file, facts]);
  const choose = (option: Shown) => {
    setShown(option);
    setFiltered(option === "all" ? null : new Set(entries.filter((entry) => entry.enabled === (option === "on")).map((entry) => entry.id)));
  };
  const sortBy = (key: SortKey) => setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: false }));
  const heading = (key: SortKey) => `sort${sort.key === key ? (sort.down ? " on" : " on up") : ""}`;

  const flip = async (entry: StartupEntry) => {
    if (entry.lock || busy) return;
    round.current += 1;
    setBusy(entry.id);
    setRefused(null);
    setLeft(0);
    try {
      setList(await (await backend).startupSet(entry.id, !entry.enabled));
    } catch (reason) {
      // Declining the request of Windows is a choice, not a failure.
      if (reason !== "declined") setRefused({ id: entry.id, text: reason === "busy" ? "startBusy" : "cannotChange" });
      // What is registered may have changed; show it as it is now.
      const now = await (await backend).startupList().catch(() => null);
      if (now) setList(now);
    } finally {
      setBusy(null);
    }
  };

  const revert = async () => {
    if (busy) return;
    round.current += 1;
    setBusy("*");
    setRefused(null);
    try {
      const result = await (await backend).startupUndo();
      setList(result.list);
      setLeft(result.kept + result.failed);
    } catch {
      setLeft(list?.changes ?? 1);
    } finally {
      setBusy(null);
    }
  };

  const openMenu = (event: React.MouseEvent, entry: StartupEntry) => {
    event.preventDefault();
    const path = entry.path;
    setMenu({
      x: event.clientX,
      y: event.clientY,
      items: [
        { icon: "open", label: t("reveal"), disabled: !path, run: () => path && void backend.then((api) => api.reveal(path)) },
        // The path of the program if it is known, the registered command otherwise.
        { icon: "dup", label: t("copyPath"), run: () => void navigator.clipboard?.writeText(path ?? entry.command).catch(() => {}) },
      ],
    });
  };

  const detail = (entry: StartupEntry) => {
    const known = entry.path ? facts[entry.path] : undefined;
    const owner = programOf(entry, programs);
    return (
      <aside className="card dpanel" aria-label={entry.name}>
        <div className="dtop">
          <i className="fi big" style={{ background: badge(entry.name) }}>
            {entry.name.slice(0, 1).toUpperCase()}
          </i>
          <div>
            <b title={entry.name}>{entry.name}</b>
          </div>
        </div>
        <dl className="dl">
          <dt>{t("command")}</dt>
          <dd className="dpath">{entry.command}</dd>
          <dt>{t("registeredAt")}</dt>
          <dd className="dpath">{registration(entry)}</dd>
          {known?.signature && (
            <>
              <dt>{t("signature")}</dt>
              <dd>
                <span className={`tag ${SIGNATURES[known.signature][1]}`}>{t(SIGNATURES[known.signature][0])}</span>
              </dd>
            </>
          )}
          {known?.size != null && (
            <>
              <dt>{t("fileSize")}</dt>
              <dd className="num">{size(known.size)}</dd>
            </>
          )}
        </dl>
        {owner && (
          <>
            <h4>{t("linkedProgram")}</h4>
            <div className="linkrow go" role="button" onClick={() => onPrograms?.()}>
              <span className="fit" title={owner.name}>
                {owner.name}
              </span>
              <span className="sp" />
              {owner.size !== null && <span className="sub num">{size(owner.size)}</span>}
              <Icon name="chev" />
            </div>
          </>
        )}
        <div className="acts">
          <button className="btn" disabled={!entry.path} onClick={() => entry.path && void backend.then((api) => api.reveal(entry.path as string))}>
            <Icon name="open" />
            {t("fileLocation")}
          </button>
        </div>
      </aside>
    );
  };

  return (
    <>
      <div className="head">
        <div className="seg">
          {(["all", "on", "off"] as const).map((option) => (
            <span key={option} className={shown === option ? "on" : ""} onClick={() => choose(option)}>
              {t(option === "all" ? "all" : option === "on" ? "switchOn" : "switchOff")}
              <b className="num">{count(option === "all" ? entries.length : option === "on" ? on : entries.length - on)}</b>
            </span>
          ))}
        </div>
        <span className="sp" />
        {left > 0 && (
          <span className="notice num">
            {t("notRestored")} {count(left)}
          </span>
        )}
        {list && list.changes > 0 && (
          <span className="sub num">
            {t("changedMark")} {count(list.changes)}
          </span>
        )}
        <button className="btn" disabled={!list || !list.undoable || busy !== null} onClick={() => void revert()}>
          <Icon name="back" />
          {t("revert")}
        </button>
      </div>
      <div className="cont">
        {unread && <div className="card empty sub">{t("unread")}</div>}
        {list && (
          <div className="dsplit">
          <div className="card found">
            <div className="lhead start">
              <span />
              <span className={heading("name")} onClick={() => sortBy("name")}>
                {t("name")}
              </span>
              <span className={heading("publisher")} onClick={() => sortBy("publisher")}>
                {t("publisher")}
              </span>
              <span className={heading("place")} onClick={() => sortBy("place")}>
                {t("registeredAt")}
              </span>
              <span className={heading("state")} onClick={() => sortBy("state")}>
                {t("state")}
              </span>
              <span />
            </div>
            <div className="lbody">
              {rows.length === 0 && <div className="sub none">{t("noStartup")}</div>}
              {rows.map((entry) => (
                <div key={entry.id} className={`lrow start${entry.lock ? " locked" : ""}${chosen?.id === entry.id ? " sel" : ""}`} onClick={() => setFocus(entry.id)} onContextMenu={(event) => openMenu(event, entry)}>
                  <i className="fi" style={{ background: badge(entry.name) }}>
                    {entry.name.slice(0, 1).toUpperCase()}
                  </i>
                  <span className="nm">
                    <span title={entry.command}>{entry.name}</span>
                  </span>
                  <span className="pt" title={entry.publisher}>
                    {entry.publisher}
                  </span>
                  <span className="pt">{place(entry)}</span>
                  <span className="marks">
                    {entry.lock && <span className="tag lock">{t(LOCKS[entry.lock])}</span>}
                    {entry.admin && !entry.lock && refused?.id !== entry.id && <span className="tag p rights">{t("needsRights")}</span>}
                    {refused?.id === entry.id && <span className="tag warn">{t(refused.text)}</span>}
                    {entry.changed && <span className="tag p">{t("changedMark")}</span>}
                  </span>
                  <button
                    className={`sw${entry.enabled ? " on" : ""}`}
                    role="switch"
                    aria-checked={entry.enabled}
                    title={t(entry.enabled ? "switchOn" : "switchOff")}
                    disabled={entry.lock !== null || busy !== null}
                    onClick={(event) => {
                      event.stopPropagation();
                      void flip(entry);
                    }}
                  />
                </div>
              ))}
            </div>
          </div>
          {chosen && detail(chosen)}
          </div>
        )}
      </div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}
