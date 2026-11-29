import { useEffect, useState } from "react";
import { backend } from "../api";
import type { RemoveResult } from "../api";
import { count, size } from "../format";
import { t } from "../i18n";
import type { TextKey } from "../i18n";
import { Outcome } from "./RemoveDialog";

const SOURCES: Record<RemoveResult["source"], TextKey> = { cleanup: "diskClean", large: "bigFiles", dupes: "duplicates" };

function when(milliseconds: number): string {
  return new Date(milliseconds).toLocaleString(undefined, { year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
}

/** Past removals, newest first; a row opens to what was removed. */
export function History() {
  const [entries, setEntries] = useState<RemoveResult[] | null>(null);
  const [open, setOpen] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    void backend.then(async (api) => {
      const found = await api.history().catch(() => []);
      if (active) setEntries(found);
    });
    return () => {
      active = false;
    };
  }, []);

  const freed = (entries ?? []).reduce((sum, entry) => sum + entry.removed_bytes, 0);

  return (
    <>
      <div className="head">
        <h1>{t("history")}</h1>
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
        {entries && (
          <div className="card found">
            <div className="lhead hist">
              <span>{t("date")}</span>
              <span>{t("source")}</span>
              <span className="r">{t("files")}</span>
              <span className="r">{t("freed")}</span>
            </div>
            <div className="lbody">
              {entries.length === 0 && <div className="sub none">{t("noHistory")}</div>}
              {entries.map((entry, index) => {
                const paths = entry.items.flatMap((item) => item.paths ?? []);
                return (
                  <div key={`${entry.finished_at}-${index}`} className="group">
                    <div className={`lrow hist${open === index ? " on" : ""}`} onClick={() => setOpen(open === index ? null : index)}>
                      <span className="num who">
                        <i className={`twist${open === index ? " open" : ""}`} />
                        {when(entry.finished_at)}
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
