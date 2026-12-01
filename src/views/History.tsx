import { useEffect, useState } from "react";
import { backend } from "../api";
import type { RemoveResult } from "../api";
import { count, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Outcome } from "./RemoveDialog";

type SortKey = "date" | "files" | "freed";

const SOURCES: Record<RemoveResult["source"], TextKey> = { cleanup: "diskClean", large: "bigFiles", dupes: "duplicates" };

function when(milliseconds: number): string {
  return new Date(milliseconds).toLocaleString(undefined, { year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
}

/** Past removals, newest first; a row opens to what was removed. */
export function History() {
  const [entries, setEntries] = useState<RemoveResult[] | null>(null);
  const [damaged, setDamaged] = useState(0);
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [sort, setSort] = useState<{ key: SortKey; down: boolean }>({ key: "date", down: true });

  useEffect(() => {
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

  const freed = (entries ?? []).reduce((sum, entry) => sum + entry.removed_bytes, 0);
  const value: Record<SortKey, (entry: RemoveResult) => number> = { date: (entry) => entry.finished_at, files: (entry) => entry.removed_files, freed: (entry) => entry.removed_bytes };
  // Each entry keeps its place in the history as its key, whatever the order shown.
  const rows = (entries ?? []).map((entry, index) => ({ entry, index })).sort((a, b) => (value[sort.key](a.entry) - value[sort.key](b.entry)) * (sort.down ? -1 : 1) || a.index - b.index);
  const sortBy = (key: SortKey) => {
    setOpen(null);
    setSort((current) => (current.key === key ? { key, down: !current.down } : { key, down: true }));
  };
  const heading = (key: SortKey) => `sort${sort.key === key ? (sort.down ? " on" : " on up") : ""}`;

  return (
    <>
      <div className="head">
        {entries && entries.length > 0 && (
          <div className="usage">
            <b className="num">{size(freed)}</b>
            <span className="sub num">
              {t("total")} · {count(entries.length)}
              {t("times")}
            </span>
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
              <span className={`r ${heading("files")}`} onClick={() => sortBy("files")}>
                {t("files")}
              </span>
              <span className={`r ${heading("freed")}`} onClick={() => sortBy("freed")}>
                {t("freed")}
              </span>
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
              {entries.length === 0 && damaged === 0 && <div className="sub none">{t("noHistory")}</div>}
              {rows.map(({ entry, index }) => {
                const paths = entry.items.flatMap((item) => item.paths ?? []);
                return (
                  <div key={`${entry.finished_at}-${index}`} className="group">
                    <div className={`lrow hist${open === index ? " on" : ""}`} onClick={() => setOpen(open === index ? null : index)}>
                      <span className="num who">
                        <i className={`twist${open === index ? " open" : ""}`} />
                        {when(entry.finished_at)}
                        {entry.interrupted && <span className="tag warn">{t("interrupted")}</span>}
                        {entry.cancelled && <span className="tag warn">{t("removalCancelled")}</span>}
                      </span>
                      <span>{t(SOURCES[entry.source] ?? "diskClean")}</span>
                      <span className="num r sub">{count(entry.removed_files)}</span>
                      <b className="num r">{size(entry.removed_bytes)}</b>
                    </div>
                    {open === index && (
                      <div className="hopen">
                        {entry.items.map((item) => (
                          <Outcome key={item.rule} item={item} />
                        ))}
                        {paths.map((path) => (
                          <div key={path} className="path one" title={path}>
                            {path}
                          </div>
                        ))}
                      </div>
                    )}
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
