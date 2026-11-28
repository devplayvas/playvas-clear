import { useEffect, useMemo, useRef, useState } from "react";
import type { Tile } from "../api";
import { size } from "../format";
import { t } from "../i18n";

// Fill colours by file kind; the order matches `Kind` in the core.
export const KIND_COLORS = ["#7c5cff", "#22b8cf", "#e64980", "#12b886", "#f59f00", "#2563eb", "#94a3b8", "#a8b2c1"];
const FONT = '12px "Segoe UI", "Malgun Gothic", sans-serif';

/** Mixes a `#rrggbb` colour with black (`amount` < 0) or white (`amount` > 0). */
function shade(color: string, amount: number): string {
  const value = Number.parseInt(color.slice(1), 16);
  const target = amount < 0 ? 0 : 255;
  const mix = (channel: number) => Math.round(channel + (target - channel) * Math.abs(amount));
  return `rgb(${mix(value >> 16)},${mix((value >> 8) & 255)},${mix(value & 255)})`;
}

const HEADER = KIND_COLORS.map((color) => shade(color, -0.58));
const CLOSED = KIND_COLORS.map((color) => shade(color, -0.2));
const MERGED = KIND_COLORS.map((color) => shade(color, 0.45));

interface Props {
  tiles: Tile[];
  width: number;
  height: number;
  /** Id of the selected entry, if any. */
  selected: number | null;
  /** Id of a top-level entry to emphasise, e.g. the list row under the pointer. */
  highlight: number | null;
  onSelect: (tile: Tile | null) => void;
  onOpen: (tile: Tile) => void;
  /** Reports the top-level tile under the pointer. */
  onHover?: (tile: Tile | null) => void;
  onPaint?: (milliseconds: number) => void;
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
export function paintTiles(context: CanvasRenderingContext2D, tiles: Tile[], width: number, height: number) {
  context.clearRect(0, 0, width, height);
  context.font = FONT;
  context.textBaseline = "top";
  context.lineWidth = 1;
  // Directories whose contents are drawn inside them show only a label bar.
  const opened = new Set<number>();
  for (const tile of tiles) if (tile.depth > 0) opened.add(tile.parent);

  for (const tile of tiles) {
    const { x, y, w, h } = tile;
    const isOpen = tile.dir && opened.has(tile.id);
    const merged = tile.id < 0;
    context.fillStyle = merged ? MERGED[tile.kind] : isOpen ? HEADER[tile.kind] : tile.dir ? CLOSED[tile.kind] : KIND_COLORS[tile.kind];
    context.fillRect(x, y, w, h);
    context.strokeStyle = isOpen ? "rgba(255,255,255,0.22)" : "rgba(255,255,255,0.4)";
    context.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);
    const mark = tile.unreadable ? "⚠ " : "";
    if (isOpen) {
      if (w > 46 && h > 18) {
        context.fillStyle = "#fff";
        label(context, `${mark}${tile.name} · ${size(tile.size)}`, x + 6, y + 4, w - 12);
      }
    } else if (w > 58 && h > 34) {
      context.fillStyle = merged ? "#1f2937" : "#fff";
      label(context, merged ? t("others") : `${mark}${tile.name}`, x + 6, y + 4, w - 12);
      context.globalAlpha = 0.85;
      label(context, size(tile.size), x + 6, y + 19, w - 12);
      context.globalAlpha = 1;
    } else if (tile.dir && w > 46 && h > 18) {
      context.fillStyle = "#fff";
      label(context, `${mark}${tile.name}`, x + 6, y + 4, w - 12);
    }
  }
}

export function Treemap({ tiles, width, height, selected, highlight, onSelect, onOpen, onHover, onPaint }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [hover, setHover] = useState<Tile | null>(null);
  const [pointer, setPointer] = useState({ x: 0, y: 0 });
  const pointed = useRef<Tile | null>(null);
  const byId = useMemo(() => new Map(tiles.filter((tile) => tile.id >= 0).map((tile) => [tile.id, tile])), [tiles]);

  /** The top-level tile a tile belongs to: a direct child of the shown directory. */
  const topLevel = (tile: Tile): Tile => {
    let current = tile;
    while (current.depth > 0) {
      const parent = byId.get(current.parent);
      if (!parent) break;
      current = parent;
    }
    return current;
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
    paintTiles(context, tiles, width, height);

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
  }, [tiles, width, height, selected, highlight, hover, byId]);

  const locate = (event: React.MouseEvent) => {
    const box = event.currentTarget.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  };

  const point = (tile: Tile | null) => {
    if (pointed.current === tile) return;
    pointed.current = tile;
    setHover(tile);
    onHover?.(tile ? topLevel(tile) : null);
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
        onClick={(event) => {
          const position = locate(event);
          onSelect(hit(tiles, position.x, position.y));
        }}
        onDoubleClick={(event) => {
          const position = locate(event);
          const tile = hit(tiles, position.x, position.y);
          // Step in one tile at a time, wherever inside it the pointer is.
          const target = tile && topLevel(tile);
          if (target && target.dir) onOpen(target);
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
