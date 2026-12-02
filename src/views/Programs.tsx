import { useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { Program, ProgramList } from "../api";
import { Check } from "../Check";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { count, size } from "../format";
import { t } from "../i18n";
import { Icon } from "../icons";
import type { TextKey } from "../i18n";

type SortKey = "name" | "publisher" | "installed" | "size";

const LOCKS: Record<NonNullable<Program["lock"]>, TextKey> = { system: "lockComponent", security: "lockSecurity", none: "lockNoUninstaller", unclear: "lockUnclear", protected: "lockProtected" };
const PURPOSES: Record<NonNullable<Program["recommended"]>, TextKey> = { certificate: "purposeCertificate", keyboard: "purposeKeyboard", device: "purposeDevice", installer: "purposeInstaller" };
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
export function Programs({ visible, mode }: { visible: boolean; mode: "all" | "recommended" }) {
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
  const [stage, setStage] = useState<"ask" | "starting" | "running" | "done">("ask");
  /** What has to be confirmed separately, and what was. */
  const cautions = ([["personal", "keepsPersonal", "keepsPersonalNote"], ["synced", "synced", "syncedNote"]] as const).filter(([kind]) => asked?.[kind]);
  const [confirmed, setConfirmed] = useState<string[]>([]);
  const cleared = cautions.every(([kind]) => confirmed.includes(kind));
  /** The last program that was not removed. */
  const [mark, setMark] = useState<{ id: string; text: TextKey } | null>(null);
  /** Removed after its window was closed; told above the list. */
  const [finished, setFinished] = useState<string[]>([]);
  /** The programs whose uninstallers were started; they may be off the list by the time that matters. */
  const started = useRef(new Map<string, { name: string; publisher: string; at: number }>());
  const state = useRef({ asked });
  state.current = { asked };
  /** Programs whose window was closed before they were gone. */
  const [waiting, setWaiting] = useState<string[]>([]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const all = useMemo(() => list?.programs ?? [], [list]);
  const plain = useMemo(() => all.filter((program) => program.lock !== "system"), [all]);

  const advised = useMemo(() => all.filter((program) => program.recommended !== null), [all]);

  const rows = useMemo(() => {
    const turn = sort.down ? -1 : 1;
    const text = query.trim().toLowerCase();
    const order = (a: Program, b: Program): number => {
      if (sort.key === "size") return ((a.size ?? -1) - (b.size ?? -1)) * turn;
      const value = (program: Program) => (sort.key === "name" ? program.name : sort.key === "publisher" ? program.publisher : (program.installed ?? ""));
      return value(a).localeCompare(value(b)) * turn;
    };
    return (mode === "recommended" ? advised : everything ? all : plain)
      .filter((program) => mode === "recommended" || text === "" || program.name.toLowerCase().includes(text) || program.publisher.toLowerCase().includes(text))
      .sort((a, b) => order(a, b) || a.name.localeCompare(b.name));
  }, [all, plain, advised, mode, everything, query, sort]);
  // Sizes and dates start with the largest and the latest.
  const sortBy = (key: SortKey) => setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: key === "size" || key === "installed" }));
  const heading = (key: SortKey) => `sort${sort.key === key ? (sort.down ? " on" : " on up") : ""}`;

  /** Reads the list. Of several answers on their way only the latest counts. */
  const round = useRef(0);
  const reading = useRef<Promise<ProgramList | null> | null>(null);
  const read = (): Promise<ProgramList | null> => {
    const mine = ++round.current;
    const answer = backend.then((api) => api.programsList()).catch(() => null);
    const told = answer.then((now) => {
      if (mine === round.current) {
        reading.current = null;
        setUnread(now === null);
        setList(now);
        // Installed again in the meantime.
        if (now) setFinished((done) => done.filter((name) => !now.programs.some((program) => program.name === name)));
      }
      return now;
    });
    reading.current = told;
    return told;
  };
  /** Reads the list again, unless a confirmation is open: what it shows must stay what would be run. */
  const open = useRef(false);
  open.current = asked !== null;
  const reload = async () => {
    if (!open.current) await read();
  };
  const shown = useRef(visible);
  shown.current = visible;
  const shownMode = useRef(mode);
  shownMode.current = mode;
  const again = useRef(reload);
  again.current = reload;
  // Back from the window of an uninstaller, or from anywhere else.
  useEffect(() => {
    const onFocus = () => void (shown.current && again.current());
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  // Read when shown, also again after a visit to another screen. What was
  // told above the list has been seen when the screen is left.
  useEffect(() => {
    if (!visible) return;
    void again.current();
    return () => setFinished([]);
  }, [visible, mode]);

  const asking = useRef(false);
  const ask = async (program: Program) => {
    if (open.current || asking.current) return;
    asking.current = true;
    try {
      // While the list is being read, what it will show is asked about.
      let now = list;
      while (reading.current) now = await reading.current;
      const found = now?.programs.find((other) => other.id === program.id);
      if (!now || !found || found.lock !== null || !shown.current || shownMode.current !== mode) return;
      askedIn.current = now.revision;
      open.current = true;
      setConfirmed([]);
      setMark(null);
      setStage("ask");
      setAsked(found);
    } finally {
      asking.current = false;
    }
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
    const done = stage === "done";
    leave();
    if (done) void again.current();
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
        const gone = () => api.programsGone(id).catch(() => false);
        // Given up after a while: the uninstaller was probably cancelled.
        if (id !== current && Date.now() - (started.current.get(id)?.at ?? 0) > 10 * 60_000) {
          setWaiting((ids) => ids.filter((other) => other !== id));
          continue;
        }
        if (!(await gone())) continue;
        // An update takes a registration away for a moment, too.
        await new Promise((done) => setTimeout(done, 1500));
        if (!active) return;
        if (!(await gone())) continue;
        // The list must not change under a confirmation of another program.
        if (state.current.asked && state.current.asked.id !== id) continue;
        const now = await read();
        if (!active) return;
        const known = started.current.get(id);
        if (!now || !known) continue;
        // The window may have been closed by now.
        const inWindow = state.current.asked?.id === id;
        setWaiting((ids) => ids.filter((other) => other !== id));
        if (now.programs.some((program) => program.name === known.name && program.publisher === known.publisher)) {
          // Still installed, registered under another key.
          if (inWindow) leave();
        } else if (inWindow) setStage("done");
        else setFinished((done) => [...done, known.name]);
      }
      if (active) timer = window.setTimeout(() => void look(), 1000);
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
      started.current.set(asked.id, { name: asked.name, publisher: asked.publisher, at: Date.now() });
      setStage("running");
    } catch (reason) {
      const texts: Record<string, TextKey> = { busy: "startBusy", changed: "startChanged" };
      // Declining the request of Windows is a choice, not a failure.
      if (reason !== "declined") setMark({ id: asked.id, text: texts[String(reason)] ?? "notStarted" });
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
      <div className="head" hidden={mode === "recommended" && finished.length === 0} inert={asked !== null}>
        {mode === "all" && (
          <>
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
          </>
        )}
        <span className="sp" />
        {finished.length > 0 && (
          <span className="donetag" title={finished.join(" · ")}>
            <Icon name="check" />
            {t("uninstalled")} <b>{finished.join(" · ")}</b>
          </span>
        )}
      </div>
      <div className="cont" inert={asked !== null}>
        {unread && <div className="card empty sub">{t("unread")}</div>}
        {list && (
          <div className="card found">
            <div className={`lhead prog${mode === "recommended" ? " rec" : ""}`}>
              <span />
              <span className={heading("name")} onClick={() => sortBy("name")}>
                {t("name")}
              </span>
              {mode === "recommended" ? (
                <>
                  <span>{t("purpose")}</span>
                  <span>{t("neededWhen")}</span>
                </>
              ) : (
                <>
              <span className={heading("publisher")} onClick={() => sortBy("publisher")}>
                {t("publisher")}
              </span>
              <span className={heading("installed")} onClick={() => sortBy("installed")}>
                {t("installedOn")}
              </span>
                </>
              )}
              <span className={`r ${heading("size")}`} onClick={() => sortBy("size")}>
                {t("size")}
              </span>
              <span />
              <span />
            </div>
            <div className="lbody">
              {rows.length === 0 && <div className="sub none">{t(mode === "recommended" ? "nothingRecommended" : "noPrograms")}</div>}
              {rows.map((program) => (
                <div key={program.id} className={`lrow prog${mode === "recommended" ? " rec" : ""}${program.lock ? " locked" : ""}`} onContextMenu={(event) => openMenu(event, program)}>
                  <i className="fi" style={{ background: badge(program.name) }}>
                    {program.name.slice(0, 1).toUpperCase()}
                  </i>
                  <span className="nm">
                    <span title={program.name}>{program.name}</span>
                    {program.version && !program.name.includes(program.version) && <span className="ver num">{program.version}</span>}
                  </span>
                  {mode === "recommended" && program.recommended ? (
                    <>
                      <span className="pt">{t(PURPOSES[program.recommended])}</span>
                      <span className="pt">{t(program.recommended === "certificate" ? "againCertificate" : "againBank")}</span>
                    </>
                  ) : (
                    <>
                  <span className="pt" title={program.publisher}>
                    {program.publisher}
                  </span>
                  <span className="pt num">{program.installed ?? ""}</span>
                    </>
                  )}
                  <b className="num r">{program.size === null ? "" : size(program.size)}</b>
                  <span className="marks">
                    {mode === "recommended" && program.running && <span className="tag warn">{t("runningNow")}</span>}
                    {program.lock && <span className="tag lock">{t(LOCKS[program.lock])}</span>}
                    {program.synced && <span className="tag p">{t("synced")}</span>}
                    {waiting.includes(program.id) && mark?.id !== program.id && <span className="tag warn">{t("notUninstalled")}</span>}
                    {mark?.id === program.id && <span className="tag warn">{t(mark.text)}</span>}
                  </span>
                  <button className="btn unbtn" disabled={program.lock !== null} onClick={() => void ask(program)}>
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
              {(stage === "starting" || stage === "running") && <span className="sub pending">{t("uninstalling")}</span>}
              {stage === "done" && (
                <span className="donetag pending">
                  <Icon name="check" />
                  {t("uninstalled")}
                </span>
              )}
              <button className="btn" autoFocus disabled={stage === "starting"} onClick={close}>
                {t(stage === "running" || stage === "done" ? "closeWindow" : "cancel")}
              </button>
              {(stage === "ask" || stage === "starting") && (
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
