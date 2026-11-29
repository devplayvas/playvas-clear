import { useEffect, useRef, useState } from "react";
import { backend } from "../api";
import type { TuneList } from "../api";
import { count } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Icon } from "../icons";

/** A row is a setting that is changed here, a page of Windows, or another screen. */
type Row = { key: TextKey; effect: TextKey; kind: "setting" | "page" | "tool" | "startup" };

const GROUPS: { title: TextKey; rows: Row[] }[] = [
  {
    title: "tuneScreen",
    rows: [
      { key: "windowAnimation", effect: "effectSpeed", kind: "setting" },
      { key: "controlAnimation", effect: "effectSpeed", kind: "setting" },
      { key: "dragContents", effect: "effectScreen", kind: "setting" },
      { key: "transparency", effect: "effectScreen", kind: "page" },
    ],
  },
  {
    title: "tunePower",
    rows: [
      { key: "powerPlan", effect: "effectPower", kind: "setting" },
      { key: "powerMode", effect: "effectPower", kind: "page" },
    ],
  },
  {
    title: "tuneBackground",
    rows: [
      { key: "startup", effect: "effectBoot", kind: "startup" },
      { key: "backgroundApps", effect: "effectMemory", kind: "page" },
      { key: "notifications", effect: "effectSmall", kind: "page" },
    ],
  },
  {
    title: "tuneStorage",
    rows: [
      { key: "storageSense", effect: "effectSpace", kind: "page" },
      { key: "optimizeDrives", effect: "effectDisk", kind: "tool" },
    ],
  },
];

/**
 * Settings of Windows that make it respond faster. A few are changed here
 * and can be reverted; for the others the page of Windows is opened.
 */
export function Optimize({ onStartup }: { onStartup: () => void }) {
  const [list, setList] = useState<TuneList | null>(null);
  const [unread, setUnread] = useState(false);
  const [only, setOnly] = useState(false);
  const [busy, setBusy] = useState(false);
  /** The row that could not be changed or opened. */
  const [refused, setRefused] = useState<string | null>(null);
  const [left, setLeft] = useState(0);

  const working = useRef(false);
  const round = useRef(0);
  useEffect(() => {
    let active = true;
    const read = async () => {
      if (working.current) return;
      const mine = ++round.current;
      const found = await (await backend).tuneList().catch(() => null);
      // A change made in the meantime knows better.
      if (!active || working.current || mine !== round.current) return;
      setList(found);
      setUnread(found === null);
    };
    const onFocus = () => void read();
    void read();
    // Back from the settings of Windows.
    window.addEventListener("focus", onFocus);
    return () => {
      active = false;
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  const work = async (row: string, what: () => Promise<void>) => {
    if (working.current) return;
    working.current = true;
    round.current += 1;
    setBusy(true);
    setRefused(null);
    setLeft(0);
    try {
      await what();
    } catch {
      setRefused(row);
      const now = await (await backend).tuneList().catch(() => null);
      if (now) setList(now);
    } finally {
      working.current = false;
      setBusy(false);
    }
  };

  const changed = list?.settings.filter((setting) => setting.changed).length ?? 0;
  const total = GROUPS.reduce((sum, group) => sum + group.rows.length, 0);
  const of = (key: string) => list?.settings.find((setting) => setting.key === key);
  const set = (key: string, value: string) => work(key, async () => setList(await (await backend).tuneSet(key, value)));

  const control = (row: Row) => {
    if (row.kind === "startup")
      return (
        <button className="btn unbtn" onClick={onStartup}>
          {t("openTool")}
        </button>
      );
    if (row.kind !== "setting")
      return (
        <button className="btn unbtn" disabled={busy} onClick={() => void work(row.key, async () => (await backend).tuneOpen(row.key))}>
          {t(row.kind === "page" ? "openSettings" : "openTool")}
        </button>
      );
    const setting = of(row.key);
    if (!setting || setting.value === null) return <span className="tag lock">{t("unread")}</span>;
    if (setting.choices.includes("on"))
      return <button className={`sw${setting.value === "on" ? " on" : ""}`} role="switch" aria-checked={setting.value === "on"} title={t(setting.value === "on" ? "switchOn" : "switchOff")} disabled={busy} onClick={() => void set(row.key, setting.value === "on" ? "off" : "on")} />;
    return (
      <div className="seg">
        {setting.choices.map((choice) => (
          <span key={choice} className={setting.value === choice ? "on" : ""} onClick={() => setting.value !== choice && void set(row.key, choice)}>
            {t(choice === "high" ? "planHigh" : "planBalanced")}
          </span>
        ))}
      </div>
    );
  };

  return (
    <>
      <div className="head">
        <div className="seg">
          <span className={only ? "" : "on"} onClick={() => setOnly(false)}>
            {t("all")}
            <b className="num">{count(total)}</b>
          </span>
          <span className={only ? "on" : ""} onClick={() => setOnly(true)}>
            {t("changedMark")}
            <b className="num">{count(changed)}</b>
          </span>
        </div>
        <span className="sp" />
        {left > 0 && (
          <span className="notice num">
            {t("notRestored")} {count(left)}
          </span>
        )}
        <button
          className="btn"
          disabled={!list?.undoable || busy}
          onClick={() =>
            void work("*", async () => {
              const result = await (await backend).tuneUndo();
              setList(result.list);
              setLeft(result.left);
            })
          }
        >
          <Icon name="back" />
          {t("revert")}
        </button>
      </div>
      <div className="cont">
        {unread && <div className="card empty sub">{t("unread")}</div>}
        {list && (
          <div className="card found">
            <div className="lhead tune">
              <span>{t("itemName")}</span>
              <span>{t("effect")}</span>
              <span />
              <span className="r">{t("setting")}</span>
            </div>
            <div className="lbody">
              {GROUPS.map((group) => {
                const rows = group.rows.filter((row) => !only || of(row.key)?.changed);
                return rows.length === 0 ? null : (
                  <div key={group.title}>
                    <div className="tunegroup">{t(group.title)}</div>
                    {rows.map((row) => (
                      <div key={row.key} className="lrow tune">
                        <span className="nm">
                          <span>{t(row.key)}</span>
                        </span>
                        <span className="pt">{t(row.effect)}</span>
                        <span className="marks">
                          {refused === row.key && <span className="tag warn">{t("cannotChange")}</span>}
                          {of(row.key)?.changed && <span className="tag p">{t("changedMark")}</span>}
                        </span>
                        <span className="tuneset">{control(row)}</span>
                      </div>
                    ))}
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </>
  );
}
