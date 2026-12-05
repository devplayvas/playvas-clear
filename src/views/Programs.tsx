import { useEffect, useMemo, useRef, useState } from "react";
import { backend } from "../api";
import type { CatalogItem, Program, ProgramList, StartupEntry } from "../api";
import { Check } from "../Check";
import { ContextMenu } from "../ContextMenu";
import type { MenuItem } from "../ContextMenu";
import { count, size } from "../format";
import { t } from "../i18n";
import { Icon } from "../icons";
import type { TextKey } from "../i18n";
import { entriesOf } from "../links";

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
export function Programs({ visible, mode, onStartup }: { visible: boolean; mode: "all" | "recommended"; onStartup?: () => void }) {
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
  /** The program shown on the right; the first of the list when none was picked. */
  const [focus, setFocus] = useState<string | null>(null);
  /** Recommended programs checked for removal. */
  const [chosen, setChosen] = useState<string[]>([]);
  /** The startup entries, to show those of a program. */
  const [entries, setEntries] = useState<StartupEntry[]>([]);
  const [catalog, setCatalog] = useState<CatalogItem[]>([]);
  /** Checked programs still to be asked about, one after the other. */
  const queue = useRef<string[]>([]);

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
    void backend.then((api) => api.startupList()).then((found) => setEntries(found.entries), () => setEntries([]));
    if (mode === "recommended") void backend.then((api) => api.programsCatalog()).then(setCatalog, () => setCatalog([]));
    return () => {
      setFinished([]);
      // The checked ones left are not asked about on another screen.
      queue.current = [];
    };
  }, [visible, mode]);

  const asking = useRef(false);
  /** Opens the confirmation; says whether it did, or why not. */
  const ask = async (program: Program, fresh?: ProgramList): Promise<"opened" | "busy" | "gone" | "away"> => {
    if (open.current || asking.current) return "busy";
    asking.current = true;
    try {
      // While the list is being read, what it will show is asked about.
      let now = fresh ?? list;
      while (!fresh && reading.current) now = await reading.current;
      if (!shown.current || shownMode.current !== mode) return "away";
      const found = now?.programs.find((other) => other.id === program.id);
      if (!now || !found || found.lock !== null) return "gone";
      askedIn.current = now.revision;
      open.current = true;
      setConfirmed([]);
      setMark(null);
      setStage("ask");
      setAsked(found);
      return "opened";
    } finally {
      asking.current = false;
    }
  };
  const leave = () => {
    open.current = false;
    setAsked(null);
    setStage("ask");
  };

  /** Asks about the next checked program, if any is left. */
  const latest = useRef({ list, ask });
  const next = () => {
    const id = queue.current.shift();
    if (!id) return;
    // What is installed now: an uninstaller may have taken others with it.
    void read().then((fresh) => {
      if (!fresh) {
        queue.current = [];
        return;
      }
      const program = fresh.programs.find((other) => other.id === id && other.lock === null);
      if (!program) return next();
      void latest.current.ask(program, fresh).then((outcome) => {
        // Removed with another one, or locked now: the next one.
        if (outcome === "gone") next();
        // Another window is open: asked about when it closes.
        else if (outcome === "busy") queue.current.unshift(id);
        else if (outcome === "away") queue.current = [];
      });
    });
  };
  /** Closes the window. An uninstaller that still runs goes on by itself. Cancelling stops the checked ones that are left. */
  const close = () => {
    if (stage === "starting") return;
    if (asked && stage === "running") setWaiting((current) => [...current.filter((id) => id !== asked.id), asked.id]);
    const done = stage === "done";
    const onward = stage === "running" || done;
    leave();
    if (done) void again.current();
    if (onward) next();
    else queue.current = [];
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
          if (inWindow) {
            leave();
            next();
          }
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
      queue.current = [];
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

  latest.current = { list, ask };
  const shownProgram = rows.find((program) => program.id === focus) ?? rows[0] ?? null;
  const total = rows.reduce((sum, program) => sum + (program.size ?? 0), 0);
  const removable = rows.filter((program) => program.lock === null);
  const picked = removable.filter((program) => chosen.includes(program.id));
  const absent = catalog.filter((item) => !advised.some((program) => program.name.trim().toLowerCase().startsWith(item.label.toLowerCase())));
  const pickAll = (on: boolean) => setChosen(on ? removable.map((program) => program.id) : []);
  const removeChosen = () => {
    if (picked.length === 0 || open.current) return;
    queue.current = picked.map((program) => program.id);
    setChosen([]);
    next();
  };

  const detail = (program: Program) => {
    const own = entriesOf(program, entries);
    const share = program.size !== null && total > 0 ? Math.round((program.size / total) * 100) : null;
    return (
      <aside className="card dpanel" aria-label={program.name}>
        <div className="dtop">
          <i className="fi big" style={{ background: badge(program.name) }}>
            {program.name.slice(0, 1).toUpperCase()}
          </i>
          <div>
            <b title={program.name}>{program.name}</b>
            {mode === "recommended" && <span className="sub num">{[program.version, program.publisher].filter(Boolean).join(" · ")}</span>}
          </div>
        </div>
        {mode === "all" && share !== null && (
          <div className="share">
            <div className="srow">
              <span>{t("shareOfAll")}</span>
              <b className="num">{share === 0 && program.size ? "<1" : share}%</b>
            </div>
            <div className="bar">
              <i style={{ width: `${Math.max(share, 1)}%`, background: badge(program.name) }} />
            </div>
          </div>
        )}
        <dl className="dl">
          {mode === "recommended" && program.recommended && (
            <>
              <dt>{t("neededWhen")}</dt>
              <dd>{t(program.recommended === "certificate" ? "againCertificate" : "againBank")}</dd>
              {program.installed && (
                <>
                  <dt>{t("installedOn")}</dt>
                  <dd className="num">{program.installed}</dd>
                </>
              )}
            </>
          )}
          {mode === "all" && program.location && (
            <>
              <dt>{t("installPlace")}</dt>
              <dd className="dpath">{program.location}</dd>
            </>
          )}
          {mode === "all" && program.command && (
            <>
              <dt>{t("removeBy")}</dt>
              <dd>{t(/msiexec/i.test(program.command) ? "byMsi" : "byUninstaller")}</dd>
            </>
          )}
        </dl>
        {(own.length > 0 || (mode === "all" && program.personal)) && (
          <>
            <h4>{t(mode === "recommended" ? "runsAlong" : "alongside")}</h4>
            {own.map((entry) => (
              <div key={entry.id} className="linkrow go" role="button" onClick={() => onStartup?.()}>
                <span className="fit" title={entry.name}>
                  {t("startup")} · {entry.name}
                </span>
                <span className="sp" />
                <span className={`tag ${entry.enabled ? "p" : "lock"}`}>{t(entry.enabled ? "switchOn" : "switchOff")}</span>
                <Icon name="chev" />
              </div>
            ))}
            {mode === "all" && program.personal && (
              <div className="linkrow">
                <span className="tag warn">{t("keepsPersonal")}</span>
              </div>
            )}
          </>
        )}
        {mode === "all" && (
          <div className="acts">
            <button className="btn" disabled={!program.location} onClick={() => program.location && void backend.then((api) => api.reveal(program.location as string))}>
              <Icon name="open" />
              {t("installFolder")}
            </button>
            <button className="btn pri" disabled={program.lock !== null} onClick={() => void ask(program)}>
              {t("uninstall")}
            </button>
          </div>
        )}
      </aside>
    );
  };

  return (
    <>
      <div className="head" inert={asked !== null}>
        {mode === "all" ? (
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
        ) : (
          <span className="headsum">
            {t("installedNum")} <b className="num">{count(advised.length)}</b>
            {catalog.length > 0 && (
              <>
                <i />
                {t("lookedFor")} <b className="num">{count(catalog.length)}</b>
              </>
            )}
          </span>
        )}
        <span className="sp" />
        {finished.length > 0 && (
          <span className="donetag" title={finished.join(" · ")}>
            <Icon name="check" />
            {t("uninstalled")} <b>{finished.join(" · ")}</b>
          </span>
        )}
        {mode === "all" && total > 0 && (
          <span className="headsum">
            {t("sum")} <b className="num">{size(total)}</b>
          </span>
        )}
        {mode === "recommended" && (
          <button className="btn pri" disabled={picked.length === 0} onClick={removeChosen}>
            {t("uninstall")}
            {picked.length > 0 && <b className="num">{count(picked.length)}</b>}
          </button>
        )}
      </div>
      <div className="cont" inert={asked !== null}>
        {unread && <div className="card empty sub">{t("unread")}</div>}
        {list && (
          <div className="dsplit">
          <div className="card found">
            {mode === "recommended" ? (
              <div className="lhead prog rec">
                <Check state={picked.length === 0 ? false : picked.length === removable.length ? true : "some"} disabled={removable.length === 0} onChange={pickAll} />
                <span />
                <span className={heading("name")} onClick={() => sortBy("name")}>
                  {t("name")}
                </span>
                <span>{t("purpose")}</span>
                <span className={`r ${heading("size")}`} onClick={() => sortBy("size")}>
                  {t("size")}
                </span>
                <span />
              </div>
            ) : (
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
            </div>
            )}
            <div className="lbody">
              {rows.length === 0 && <div className="sub none">{t(mode === "recommended" ? "nothingRecommended" : "noPrograms")}</div>}
              {rows.map((program) => {
                const marks = (
                  <span className="marks">
                    {mode === "recommended" && program.running && <span className="tag warn">{t("runningNow")}</span>}
                    {program.lock && <span className="tag lock">{t(LOCKS[program.lock])}</span>}
                    {program.synced && <span className="tag p">{t("synced")}</span>}
                    {waiting.includes(program.id) && mark?.id !== program.id && <span className="tag warn">{t("notUninstalled")}</span>}
                    {mark?.id === program.id && <span className="tag warn">{t(mark.text)}</span>}
                  </span>
                );
                const letter = (
                  <i className="fi" style={{ background: badge(program.name) }}>
                    {program.name.slice(0, 1).toUpperCase()}
                  </i>
                );
                const name = (
                  <span className="nm">
                    <span title={program.name}>{program.name}</span>
                    {program.version && !program.name.includes(program.version) && <span className="ver num">{program.version}</span>}
                  </span>
                );
                const on = chosen.includes(program.id);
                const classes = `lrow prog${mode === "recommended" ? " rec" : ""}${program.lock ? " locked" : ""}${shownProgram?.id === program.id ? " sel" : ""}`;
                return mode === "recommended" ? (
                  <div key={program.id} className={classes} onClick={() => setFocus(program.id)} onContextMenu={(event) => openMenu(event, program)}>
                    <Check state={on} disabled={program.lock !== null} onChange={(checked) => setChosen((current) => (checked ? [...current, program.id] : current.filter((id) => id !== program.id)))} />
                    {letter}
                    {name}
                    <span className="pt">{program.recommended ? t(PURPOSES[program.recommended]) : ""}</span>
                    <b className="num r">{program.size === null ? "" : size(program.size)}</b>
                    {marks}
                  </div>
                ) : (
                  <div key={program.id} className={classes} onClick={() => setFocus(program.id)} onContextMenu={(event) => openMenu(event, program)}>
                    {letter}
                    {name}
                  <span className="pt" title={program.publisher}>
                    {program.publisher}
                  </span>
                  <span className="pt num">{program.installed ?? ""}</span>
                  <b className="num r">{program.size === null ? "" : size(program.size)}</b>
                    {marks}
                </div>
                );
              })}
              {mode === "recommended" && absent.length > 0 && (
                <>
                  <div className="lgroup">
                    {t("notInstalled")}
                    <span className="num">{count(absent.length)}</span>
                  </div>
                  {absent.map((item) => (
                    <div key={item.label} className="lrow prog rec absent">
                      <span />
                      <i className="fi">{item.label.slice(0, 1).toUpperCase()}</i>
                      <span className="nm">
                        <span>{item.label}</span>
                      </span>
                      <span className="pt">{t(PURPOSES[item.purpose])}</span>
                      <span />
                      <span />
                    </div>
                  ))}
                </>
              )}
            </div>
          </div>
          {shownProgram && detail(shownProgram)}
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
