import { useEffect, useMemo, useRef, useState } from "react";
import type { Tile } from "../api";
import { size } from "../format";
import { t } from "../i18n";

// Fill colours by file kind; the order matches `Kind` in the core.
export const KIND_COLORS = ["#7c5cff", "#22b8cf", "#e64980", "#12b886", "#f59f00", "#2563eb", "#94a3b8", "#a8b2c1"];
// Fill colours by age, from recently modified to long untouched, and the
// age in days up to which each of the first five applies.
/** One letter per file kind, for the small badge in front of a file name. */
export const KIND_LETTERS = ["▶", "P", "♪", "D", "Z", "E", "S", "·"];

export const AGE_COLORS = ["#8fb4e8", "#5cc0b0", "#b8cc52", "#f2b134", "#ee7f3b", "#d9534f"];
const AGE_DAYS = [30, 182, 365, 730, 1460];
const AGE_UNKNOWN = "#8792a4";
// Folders whose contents are drawn inside them, by depth. They carry no
// kind or age colour, so that colour always refers to what the legend says.
const CONTAINERS = ["#2b3750", "#35425c", "#3f4d68", "#49587a"];
const BORDER = "rgba(9,13,24,0.55)";
const FONT = '12px "Segoe UI", "Malgun Gothic", sans-serif';
const FONT_BOLD = `600 ${FONT}`;

export type ColorBy = "kind" | "age";

/** Mixes a `#rrggbb` colour with black (`amount` < 0) or white (`amount` > 0). */
function shade(color: string, amount: number): string {
  const value = Number.parseInt(color.slice(1), 16);
  const target = amount < 0 ? 0 : 255;
  const mix = (channel: number) => Math.round(channel + (target - channel) * Math.abs(amount));
  return `rgb(${mix(value >> 16)},${mix((value >> 8) & 255)},${mix(value & 255)})`;
}

/** Colour for a modification time given in seconds since the Unix epoch. */
export function ageColor(modified: number, now: number): string {
  if (!modified) return AGE_UNKNOWN;
  const days = (now - modified) / 86_400;
  const step = AGE_DAYS.findIndex((limit) => days < limit);
  return AGE_COLORS[step < 0 ? AGE_COLORS.length - 1 : step];
}

interface Props {
  tiles: Tile[];
  width: number;
  height: number;
  /** Id of the selected entry, if any. */
  selected: number | null;
  /** Id of an entry to emphasise, e.g. the list row under the pointer. */
  highlight: number | null;
  colorBy: ColorBy;
  onSelect: (tile: Tile | null) => void;
  /** Asks to show `folder`, with `pick` selected in it if given. */
  onOpen: (folder: number, pick: number | null) => void;
  /** Reports the ids of the tile under the pointer and of the tiles around it, innermost first. */
  onHover?: (chain: number[]) => void;
  onPaint?: (milliseconds: number) => void;
  /** Asks for the menu of the entry of `tile`, at the pointer. */
  onMenu?: (tile: Tile, x: number, y: number) => void;
}

/** The deepest tile under a point; tiles are ordered parent before children. */
function hit(tiles: Tile[], x: number, y: number): Tile | null {
  for (let i = tiles.length - 1; i >= 0; i -= 1) {
    const tile = tiles[i];
    if (x >= tile.x && y >= tile.y && x < tile.x + tile.w && y < tile.y + tile.h) return tile;
  }
  return null;
}

function label(context: CanvasRenderingContext2D, text: string, x: number, y: number, width: number) {
  if (context.measureText(text).width <= width) {
    context.fillText(text, x, y);
    return;
  }
  let end = text.length;
  while (end > 1 && context.measureText(`${text.slice(0, end)}…`).width > width) end -= 1;
  if (end > 1) context.fillText(`${text.slice(0, end)}…`, x, y);
}

/** Draws all tiles. Shared with the automated self-test, which times it. */
export function paintTiles(context: CanvasRenderingContext2D, tiles: Tile[], width: number, height: number, colorBy: ColorBy = "kind", now = Date.now() / 1000) {
  context.clearRect(0, 0, width, height);
  context.textBaseline = "top";
  // Directories whose contents are drawn inside them show only a label bar.
  const opened = new Set<number>();
  for (const tile of tiles) if (tile.depth > 0) opened.add(tile.parent);

  for (const tile of tiles) {
    const { x, y, w, h } = tile;
    const isOpen = tile.dir && opened.has(tile.id);
    const merged = tile.id < 0;
    const base = colorBy === "age" ? (merged ? AGE_UNKNOWN : ageColor(tile.modified, now)) : KIND_COLORS[tile.kind];
    context.fillStyle = isOpen ? CONTAINERS[Math.min(tile.depth, CONTAINERS.length - 1)] : merged ? shade(base, 0.45) : tile.dir ? shade(base, -0.2) : base;
    // Top-level blocks are set apart by a gap; everything else by a line.
    const gap = tile.depth === 0 && w > 8 && h > 8 ? 2 : 0;
    context.fillRect(x + gap, y + gap, w - 2 * gap, h - 2 * gap);
    if (gap === 0 && w > 2 && h > 2) {
      context.strokeStyle = BORDER;
      context.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);
    }
    const mark = tile.unreadable ? "⚠ " : "";
    if (isOpen) {
      if (w > 46 && h > 18) {
        context.font = FONT_BOLD;
        context.fillStyle = "rgba(255,255,255,0.92)";
        label(context, `${mark}${tile.name} · ${size(tile.size)}`, x + 6, y + 4, w - 12);
      }
    } else if (w > 58 && h > 34) {
      const dark = merged || colorBy === "age";
      context.font = FONT_BOLD;
      context.fillStyle = dark ? "#16202e" : "#fff";
      label(context, merged ? t("others") : `${mark}${tile.name}`, x + 6, y + 4, w - 12);
      context.font = FONT;
      context.globalAlpha = 0.85;
      label(context, size(tile.size), x + 6, y + 19, w - 12);
      context.globalAlpha = 1;
    } else if (tile.dir && w > 46 && h > 18) {
      context.font = FONT;
      context.fillStyle = colorBy === "age" ? "#16202e" : "#fff";
      label(context, `${mark}${tile.name}`, x + 6, y + 4, w - 12);
    }
  }
}

export function Treemap({ tiles, width, height, selected, highlight, colorBy, onSelect, onOpen, onHover, onPaint, onMenu }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [hover, setHover] = useState<Tile | null>(null);
  const [pointer, setPointer] = useState({ x: 0, y: 0 });
  const pointed = useRef<Tile | null>(null);
  const byId = useMemo(() => new Map(tiles.filter((tile) => tile.id >= 0).map((tile) => [tile.id, tile])), [tiles]);

  /** The tile and the tiles it lies in, innermost first. */
  const chain = (tile: Tile): Tile[] => {
    const found = [tile];
    let current = tile;
    while (current.depth > 0) {
      const owner = byId.get(current.parent);
      if (!owner) break;
      found.push(owner);
      current = owner;
    }
    return found;
  };

  useEffect(() => {
    pointed.current = null;
    setHover(null);
  }, [tiles]);

  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!element || !context) return;
    const started = performance.now();
    const ratio = window.devicePixelRatio || 1;
    element.width = Math.round(width * ratio);
    element.height = Math.round(height * ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    paintTiles(context, tiles, width, height, colorBy);

    const frame = (tile: Tile, color: string, thickness: number) => {
      context.lineWidth = thickness;
      context.strokeStyle = color;
      const inset = thickness / 2;
      context.strokeRect(tile.x + inset, tile.y + inset, Math.max(0, tile.w - thickness), Math.max(0, tile.h - thickness));
      context.lineWidth = 1;
    };

    const chosen = selected === null ? undefined : byId.get(selected);
    if (chosen) {
      // Dim everything around the selection so that it stands out.
      context.fillStyle = "rgba(10,16,28,0.45)";
      context.fillRect(0, 0, width, chosen.y);
      context.fillRect(0, chosen.y + chosen.h, width, height - chosen.y - chosen.h);
      context.fillRect(0, chosen.y, chosen.x, chosen.h);
      context.fillRect(chosen.x + chosen.w, chosen.y, width - chosen.x - chosen.w, chosen.h);
      frame(chosen, "#fff", 3);
    }
    const emphasised = highlight === null ? undefined : byId.get(highlight);
    if (emphasised && emphasised !== chosen) {
      context.fillStyle = "rgba(255,255,255,0.16)";
      context.fillRect(emphasised.x, emphasised.y, emphasised.w, emphasised.h);
      frame(emphasised, "#fff", 2);
    }
    if (hover && hover !== chosen) {
      context.fillStyle = "rgba(255,255,255,0.18)";
      context.fillRect(hover.x, hover.y, hover.w, hover.h);
      frame(hover, "#fff", 2);
    }
    onPaint?.(performance.now() - started);
    // `onPaint` is a measurement callback and deliberately not a dependency.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tiles, width, height, selected, highlight, hover, byId, colorBy]);

  const locate = (event: React.MouseEvent) => {
    const box = event.currentTarget.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  };

  const point = (tile: Tile | null) => {
    if (pointed.current === tile) return;
    pointed.current = tile;
    setHover(tile);
    onHover?.(tile ? chain(tile).map((item) => item.id) : []);
  };

  return (
    <div className="treemap" style={{ width, height }}>
      <canvas
        ref={canvas}
        style={{ width, height }}
        onMouseMove={(event) => {
          const position = locate(event);
          setPointer(position);
          point(hit(tiles, position.x, position.y));
        }}
        onMouseLeave={() => point(null)}
        onContextMenu={(event) => {
          const position = locate(event);
          const tile = hit(tiles, position.x, position.y);
          if (tile && tile.id >= 0) onMenu?.(tile, event.clientX, event.clientY);
        }}
        onClick={(event) => {
          const position = locate(event);
          onSelect(hit(tiles, position.x, position.y));
        }}
        onDoubleClick={(event) => {
          const position = locate(event);
          const tile = hit(tiles, position.x, position.y);
          if (!tile) return;
          // A folder is shown itself; a file is shown in its folder.
          if (tile.dir) {
            onOpen(tile.enter, null);
            return;
          }
          const owner = tile.depth > 0 ? byId.get(tile.parent) : undefined;
          if (owner) onOpen(owner.enter, tile.id >= 0 ? tile.id : null);
        }}
      />
      {hover && (
        <div
          className="tip"
          style={{
            left: Math.min(pointer.x + 14, Math.max(0, width - 270)),
            top: pointer.y + 18 > height - 48 ? pointer.y - 48 : pointer.y + 18,
          }}
        >
          <b>{hover.id < 0 ? t("others") : hover.name}</b>
          <span>
            {size(hover.size)}
            {hover.unreadable ? ` · ${t("unread")}` : ""}
          </span>
        </div>
      )}
    </div>
  );
}
