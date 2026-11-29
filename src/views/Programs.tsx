import { useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { Program, ProgramList } from "../api";
import { Check } from "../Check";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { count, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";

type SortKey = "name" | "publisher" | "installed" | "size";

const LOCKS: Record<NonNullable<Program["lock"]>, TextKey> = { system: "lockComponent", security: "lockSecurity", none: "lockNoUninstaller", unclear: "lockUnclear" };
const BADGES = ["#f59e0b", "#2563eb", "#22a06b", "#8b5cf6", "#0ea5e9", "#64748b", "#e5484d"];

/** A steady colour for the letter badge of a program. */
function badge(name: string): string {
  let sum = 0;
  for (const letter of name) sum = (sum * 31 + letter.charCodeAt(0)) % 997;
  return BADGES[sum % BADGES.length];
}

/**
 * The installed programs. Removing one runs the uninstaller the program
 * registered, after a confirmation that shows what will run; nothing is
 * removed by this application itself.
 */
export function Programs() {
  const [list, setList] = useState<ProgramList | null>(null);
  /** The list could not be read; that is not the same as an empty list. */
  const [unread, setUnread] = useState(false);
  const [everything, setEverything] = useState(false);
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<{ key: SortKey; down: boolean }>({ key: "name", down: false });
  /** The program asked about, and how far its removal is. */
  const [asked, setAsked] = useState<Program | null>(null);
  /** The list the program asked about was shown in. A list that arrives later does not change what was confirmed. */
  const askedIn = useRef(0);
  const [stage, setStage] = useState<"ask" | "starting" | "running">("ask");
  /** What has to be confirmed separately, and what was. */
  const cautions = ([["personal", "keepsPersonal", "keepsPersonalNote"], ["synced", "synced", "syncedNote"]] as const).filter(([kind]) => asked?.[kind]);
  const [confirmed, setConfirmed] = useState<string[]>([]);
  const cleared = cautions.every(([kind]) => confirmed.includes(kind));
  /** The last program that was not removed. */
  const [mark, setMark] = useState<{ id: string; text: TextKey } | null>(null);
  /** Programs whose window was closed before they were gone. */
  const [waiting, setWaiting] = useState<string[]>([]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  useEffect(() => {
    let active = true;
    void backend.then(async (api) => {
      const found = await api.programsList().catch(() => null);
      if (!active) return;
      setList(found);
      setUnread(found === null);
    });
    return () => {
      active = false;
    };
  }, []);

  const all = useMemo(() => list?.programs ?? [], [list]);
  const plain = useMemo(() => all.filter((program) => program.lock !== "system"), [all]);

  const rows = useMemo(() => {
    const turn = sort.down ? -1 : 1;
    const text = query.trim().toLowerCase();
    const order = (a: Program, b: Program): number => {
      if (sort.key === "size") return ((a.size ?? -1) - (b.size ?? -1)) * turn;
      const value = (program: Program) => (sort.key === "name" ? program.name : sort.key === "publisher" ? program.publisher : (program.installed ?? ""));
      return value(a).localeCompare(value(b)) * turn;
    };
    return (everything ? all : plain)
      .filter((program) => text === "" || program.name.toLowerCase().includes(text) || program.publisher.toLowerCase().includes(text))
      .sort((a, b) => order(a, b) || a.name.localeCompare(b.name));
  }, [all, plain, everything, query, sort]);
  // Sizes and dates start with the largest and the latest.
  const sortBy = (key: SortKey) => setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: key === "size" || key === "installed" }));
  const heading = (key: SortKey) => `sort${sort.key === key ? (sort.down ? " on" : " on up") : ""}`;

  /** Reads the list again, unless a confirmation is open: what it shows must stay what would be run. */
  const open = useRef(false);
  open.current = asked !== null;
  const reload = async () => {
    if (open.current) return;
    const now = await (await backend).programsList().catch(() => null);
    setUnread(now === null);
    setList(now);
  };
  const again = useRef(reload);
  again.current = reload;
  // Back from the window of an uninstaller, or from anywhere else.
  useEffect(() => {
    const onFocus = () => void again.current();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  const ask = (program: Program) => {
    if (asked || !list) return;
    askedIn.current = list.revision;
    setConfirmed([]);
    setMark(null);
    setStage("ask");
    setAsked(program);
  };
  const leave = () => {
    open.current = false;
    setAsked(null);
    setStage("ask");
  };

  /** Closes the window. An uninstaller that still runs goes on by itself. */
  const close = () => {
    if (stage === "starting") return;
    if (asked && stage === "running") setWaiting((current) => [...current.filter((id) => id !== asked.id), asked.id]);
    leave();
  };
  // Registered once and reading the latest state; see `ContextMenu`.
  const shut = useRef(close);
  shut.current = close;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") shut.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // The end of the process says nothing, since many uninstallers hand the
  // work to another one: the program is removed when it is not registered
  // any more. What cannot be read is looked at again.
  const current = stage === "running" ? asked?.id : undefined;
  const watched = [...new Set([...(current ? [current] : []), ...waiting])].join("\n");
  useEffect(() => {
    if (!watched) return;
    let active = true;
    let timer = 0;
    const look = async () => {
      const api = await backend;
      for (const id of watched.split("\n")) {
        const gone = await api.programsGone(id).catch(() => false);
        if (!active) return;
        if (!gone) continue;
        setWaiting((ids) => ids.filter((other) => other !== id));
        setList((shown) => shown && { ...shown, programs: shown.programs.filter((program) => program.id !== id) });
        if (id === current) leave();
      }
      timer = window.setTimeout(() => void look(), 1000);
    };
    void look();
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [watched, current]);

  const run = async () => {
    if (!asked || stage !== "ask" || !cleared) return;
    setStage("starting");
    try {
      await (await backend).programsUninstall(askedIn.current, asked.id, confirmed);
      setStage("running");
    } catch (reason) {
      const texts: Record<string, TextKey> = { declined: "startDeclined", busy: "startBusy", changed: "startChanged" };
      setMark({ id: asked.id, text: texts[String(reason)] ?? "notStarted" });
      leave();
      // What is installed may have changed; show it as it is now.
      await again.current();
    }
  };

  const openMenu = (event: React.MouseEvent, program: Program) => {
    event.preventDefault();
    const location = program.location;
    setMenu({
      x: event.clientX,
      y: event.clientY,
      items: [
        { icon: "open", label: t("openLocation"), disabled: !location, run: () => location && void backend.then((api) => api.reveal(location)) },
        { icon: "dup", label: t("copyName"), run: () => void navigator.clipboard?.writeText(program.name).catch(() => {}) },
      ],
    });
  };

  return (
    <>
      <div className="head" inert={asked !== null}>
        <div className="seg">
          <span className={everything ? "" : "on"} onClick={() => setEverything(false)}>
            {t("noSystem")}
            <b className="num">{count(plain.length)}</b>
          </span>
          <span className={everything ? "on" : ""} onClick={() => setEverything(true)}>
            {t("all")}
            <b className="num">{count(all.length)}</b>
          </span>
        </div>
        <input className="findbox" value={query} placeholder={t("findName")} spellCheck={false} onChange={(event) => setQuery(event.target.value)} />
        <span className="sp" />
      </div>
      <div className="cont" inert={asked !== null}>
        {unread && <div className="card empty sub">{t("unread")}</div>}
        {list && (
          <div className="card found">
            <div className="lhead prog">
              <span />
              <span className={heading("name")} onClick={() => sortBy("name")}>
                {t("name")}
              </span>
              <span className={heading("publisher")} onClick={() => sortBy("publisher")}>
                {t("publisher")}
              </span>
              <span className={heading("installed")} onClick={() => sortBy("installed")}>
                {t("installedOn")}
              </span>
              <span className={`r ${heading("size")}`} onClick={() => sortBy("size")}>
                {t("size")}
              </span>
              <span />
              <span />
            </div>
            <div className="lbody">
              {rows.length === 0 && <div className="sub none">{t("noPrograms")}</div>}
              {rows.map((program) => (
                <div key={program.id} className={`lrow prog${program.lock ? " locked" : ""}`} onContextMenu={(event) => openMenu(event, program)}>
                  <i className="fi" style={{ background: badge(program.name) }}>
                    {program.name.slice(0, 1).toUpperCase()}
                  </i>
                  <span className="nm">
                    <span title={program.name}>{program.name}</span>
                    {program.version && !program.name.includes(program.version) && <span className="ver num">{program.version}</span>}
                  </span>
                  <span className="pt" title={program.publisher}>
                    {program.publisher}
                  </span>
                  <span className="pt num">{program.installed ?? ""}</span>
                  <b className="num r">{program.size === null ? "" : size(program.size)}</b>
                  <span className="marks">
                    {program.lock && <span className="tag lock">{t(LOCKS[program.lock])}</span>}
                    {program.synced && <span className="tag p">{t("synced")}</span>}
                    {waiting.includes(program.id) && mark?.id !== program.id && <span className="tag warn">{t("notUninstalled")}</span>}
                    {mark?.id === program.id && <span className="tag warn">{t(mark.text)}</span>}
                  </span>
                  <button className="btn unbtn" disabled={program.lock !== null} onClick={() => ask(program)}>
                    {t("uninstall")}
                  </button>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
      {asked && (
        <div className="veil">
          <div className="card ask unask">
            <h2>{t("uninstallProgram")}</h2>
            <div className="unwho">
              <i className="fi" style={{ background: badge(asked.name) }}>
                {asked.name.slice(0, 1).toUpperCase()}
              </i>
              <b title={asked.name}>{asked.name}</b>
            </div>
            <dl className="unfacts">
              <dt>{t("publisher")}</dt>
              <dd>{asked.publisher}</dd>
              <dt>{t("version")}</dt>
              <dd className="num">{asked.version}</dd>
              <dt>{t("size")}</dt>
              <dd className="num">{asked.size === null ? "" : size(asked.size)}</dd>
              <dt>{t("command")}</dt>
              <dd className="cmd">{asked.command}</dd>
            </dl>
            {stage === "ask" &&
              cautions.map(([kind, label, note]) => {
                const on = confirmed.includes(kind);
                const flip = () => setConfirmed((current) => (on ? current.filter((other) => other !== kind) : [...current, kind]));
                return (
                  <div key={kind} className="caution" onClick={flip}>
                    <Check state={on} onChange={flip} />
                    <span className={`tag ${kind === "synced" ? "p" : "warn"}`}>{t(label)}</span>
                    <span className="fit" title={t(note)}>
                      {t(note)}
                    </span>
                  </div>
                );
              })}
            <div className="askbtns">
              {stage !== "ask" && <span className="sub pending">{t("uninstalling")}</span>}
              <button className="btn" autoFocus disabled={stage === "starting"} onClick={close}>
                {t(stage === "running" ? "closeWindow" : "cancel")}
              </button>
              {stage !== "running" && (
                <button className="btn pri" disabled={stage !== "ask" || !cleared} onClick={() => void run()}>
                  {t("runUninstaller")}
                </button>
              )}
            </div>
          </div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}
