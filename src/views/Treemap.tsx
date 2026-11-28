import { useEffect, useMemo, useRef, useState } from "react";
import type { Tile } from "../api";
import { size } from "../format";
import { t } from "../i18n";

// Fill colours by file kind; the order matches `Kind` in the core.
export const KIND_COLORS = ["#7c5cff", "#22b8cf", "#e64980", "#12b886", "#f59f00", "#2563eb", "#94a3b8", "#a8b2c1"];
const FOLDER_SHADES = ["#334155", "#3f4d63", "#4b5a72", "#586880"];
const MERGED = "#c3cad5";
const FONT = '12px "Segoe UI", "Malgun Gothic", sans-serif';

interface Props {
  tiles: Tile[];
  width: number;
  height: number;
  selected: number | null;
  onSelect: (tile: Tile | null) => void;
  onOpen: (tile: Tile) => void;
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

  for (const tile of tiles) {
    const { x, y, w, h } = tile;
    context.fillStyle = tile.id < 0 ? MERGED : tile.dir ? FOLDER_SHADES[tile.depth % FOLDER_SHADES.length] : KIND_COLORS[tile.kind];
    context.fillRect(x, y, w, h);
    context.strokeStyle = "rgba(255,255,255,0.35)";
    context.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);
    if (tile.dir && w > 46 && h > 18) {
      context.fillStyle = "#fff";
      label(context, `${tile.incomplete ? "⚠ " : ""}${tile.name} · ${size(tile.size)}`, x + 6, y + 4, w - 12);
    } else if (!tile.dir && w > 58 && h > 34) {
      context.fillStyle = tile.id < 0 ? "#3b4658" : "#fff";
      label(context, tile.id < 0 ? t("others") : tile.name, x + 6, y + 4, w - 12);
      context.globalAlpha = 0.85;
      label(context, size(tile.size), x + 6, y + 19, w - 12);
      context.globalAlpha = 1;
    }
  }
}

export function Treemap({ tiles, width, height, selected, onSelect, onOpen, onPaint }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [hover, setHover] = useState<Tile | null>(null);
  const [pointer, setPointer] = useState({ x: 0, y: 0 });
  const byId = useMemo(() => new Map(tiles.filter((tile) => tile.id >= 0).map((tile) => [tile.id, tile])), [tiles]);

  /** The top-level tile a tile belongs to: the direct child of the shown directory. */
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

    const outline = (tile: Tile, inner: string) => {
      context.lineWidth = 3;
      context.strokeStyle = "#fff";
      context.strokeRect(tile.x + 1.5, tile.y + 1.5, tile.w - 3, tile.h - 3);
      context.lineWidth = 1;
      context.strokeStyle = inner;
      context.strokeRect(tile.x + 3.5, tile.y + 3.5, tile.w - 7, tile.h - 7);
    };
    if (hover && hover.id !== selected) {
      context.fillStyle = "rgba(255,255,255,0.14)";
      context.fillRect(hover.x, hover.y, hover.w, hover.h);
    }
    const chosen = selected === null ? undefined : tiles.find((tile) => tile.id === selected);
    if (chosen) outline(chosen, "#16202e");
    onPaint?.(performance.now() - started);
    // `onPaint` is a measurement callback and deliberately not a dependency.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tiles, width, height, selected, hover]);

  const locate = (event: React.MouseEvent) => {
    const box = event.currentTarget.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  };

  return (
    <div className="treemap" style={{ width, height }}>
      <canvas
        ref={canvas}
        style={{ width, height }}
        onMouseMove={(event) => {
          const point = locate(event);
          setPointer(point);
          const tile = hit(tiles, point.x, point.y);
          setHover((current) => (current === tile ? current : tile));
        }}
        onMouseLeave={() => setHover(null)}
        onClick={(event) => {
          const point = locate(event);
          onSelect(hit(tiles, point.x, point.y));
        }}
        onDoubleClick={(event) => {
          const point = locate(event);
          const tile = hit(tiles, point.x, point.y);
          // Step in one level at a time, wherever inside the folder the pointer is.
          const target = tile && topLevel(tile);
          if (target && target.dir) onOpen(target);
        }}
      />
      {hover && (
        <div
          className="tip"
          style={{
            left: Math.min(pointer.x + 14, Math.max(0, width - 260)),
            top: pointer.y + 18 > height - 44 ? pointer.y - 44 : pointer.y + 18,
          }}
        >
          <b>{hover.id < 0 ? t("others") : hover.name}</b>
          <span>{size(hover.size)}</span>
        </div>
      )}
    </div>
  );
}
