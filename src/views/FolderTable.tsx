import { useEffect, useState } from "react";
import { backend } from "../api";
import type { Children, Entry } from "../api";
import { count, day, percent, size } from "../format";
import { t } from "../i18n";
import { KIND_COLORS } from "./Treemap";

const PAGE = 200;

interface Props {
  drive: string;
  /** The directory whose contents are listed. */
  root: number;
  rootSize: number;
  /** Changes when the drive has been scanned again. */
  /** Changes whenever the stored result does, to read it again. */
  scanId: number | string;
  selected: number | null;
  onSelect: (id: number) => void;
  onOpen: (id: number) => void;
  /** Asks for the menu of entry `id`, at the pointer. */
  onMenu?: (id: number, x: number, y: number) => void;
}

interface Row {
  entry: Entry;
  depth: number;
  parentSize: number;
}

/** Expandable folder table: name, size, share of the parent and file count. */
export function FolderTable({ drive, root, rootSize, scanId, selected, onSelect, onOpen, onMenu }: Props) {
  const [loaded, setLoaded] = useState<Record<number, Children>>({});
  const [expanded, setExpanded] = useState<number[]>([]);

  useEffect(() => {
    let active = true;
    setLoaded({});
    setExpanded([]);
    void backend.then(async (api) => {
      const children = await api.children(drive, root, PAGE);
      if (active) setLoaded({ [root]: children });
    });
    return () => {
      active = false;
    };
  }, [drive, root, scanId]);

  const toggle = (id: number) => {
    if (expanded.includes(id)) {
      setExpanded(expanded.filter((other) => other !== id));
      return;
    }
    setExpanded([...expanded, id]);
    if (!loaded[id]) {
      void backend.then(async (api) => {
        const children = await api.children(drive, id, PAGE);
        setLoaded((current) => ({ ...current, [id]: children }));
      });
    }
  };

  const rows: Row[] = [];
  const add = (parent: number, parentSize: number, depth: number) => {
    for (const entry of loaded[parent]?.entries ?? []) {
      rows.push({ entry, depth, parentSize });
      if (entry.dir && expanded.includes(entry.id)) add(entry.id, entry.size, depth + 1);
    }
  };
  add(root, rootSize, 0);

  return (
    <div className="ftable">
      <div className="fhead">
        <span>{t("folders")}</span>
        <span className="r">{t("size")}</span>
        <span>{t("share")}</span>
        <span className="r">{t("files")}</span>
        <span className="r">{t("modified")}</span>
      </div>
      <div className="fbody">
        {rows.map(({ entry, depth, parentSize }) => {
          const share = percent(entry.size, parentSize);
          return (
            <div
              key={entry.id}
              className={`frow${entry.id === selected ? " on" : ""}`}
              onClick={() => onSelect(entry.id)}
              onDoubleClick={() => entry.dir && onOpen(entry.id)}
              onContextMenu={(event) => onMenu?.(entry.id, event.clientX, event.clientY)}
            >
              <span className="fname" style={{ paddingLeft: depth * 18 }}>
                <i
                  className={`twist${entry.dir && entry.files > 0 ? "" : " none"}${expanded.includes(entry.id) ? " open" : ""}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    if (entry.dir) toggle(entry.id);
                  }}
                />
                <i className={entry.dir ? "dot dir" : "dot"} style={{ background: KIND_COLORS[entry.kind] }} />
                <span className="nm">{entry.name}</span>
                {entry.unreadable && <span className="tag lock">{t("unread")}</span>}
                {entry.cloud_only && <span className="tag p">{t("cloudOnly")}</span>}
              </span>
              <b className="num r">{size(entry.size)}</b>
              <span className="fshare">
                <span className="bar">
                  <i style={{ width: `${share}%`, background: KIND_COLORS[entry.kind] }} />
                </span>
                <span className="num">{share >= 10 ? share.toFixed(0) : share.toFixed(1)}%</span>
              </span>
              <span className="num r sub">{entry.dir ? count(entry.files) : ""}</span>
              <span className="num r sub">{day(entry.modified)}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
