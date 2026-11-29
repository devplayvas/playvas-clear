import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./icons";
import type { IconName } from "./icons";

export type MenuItem = "line" | { icon: IconName; label: string; disabled?: boolean; run: () => void };

interface Props {
  /** Where the pointer was when the menu was asked for. */
  x: number;
  y: number;
  items: MenuItem[];
  onClose: () => void;
}

/** A menu at the pointer. It closes on a choice, a press elsewhere, Escape, scrolling or resizing. */
export function ContextMenu({ x, y, items, onClose }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: x, top: y });

  // Kept inside the window.
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const { width, height } = element.getBoundingClientRect();
    setPlace({ left: Math.max(4, Math.min(x, window.innerWidth - width - 4)), top: Math.max(4, Math.min(y, window.innerHeight - height - 4)) });
  }, [x, y]);

  // Registered once and reading the latest `onClose`: another listener of
  // the same key press may redraw the screen, and a listener that is taken
  // off and put back during the dispatch would miss that very event.
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const shut = () => close.current();
    const onDown = (event: MouseEvent) => {
      if (!box.current?.contains(event.target as Node)) shut();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") shut();
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("wheel", shut, true);
    window.addEventListener("resize", shut);
    window.addEventListener("blur", shut);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("wheel", shut, true);
      window.removeEventListener("resize", shut);
      window.removeEventListener("blur", shut);
    };
  }, []);

  return (
    <div className="cmenu" ref={box} style={place} onClick={(event) => event.stopPropagation()}>
      {items.map((item, index) =>
        item === "line" ? (
          <hr key={index} />
        ) : (
          <div
            key={index}
            className={item.disabled ? "off" : ""}
            onClick={() => {
              if (item.disabled) return;
              onClose();
              item.run();
            }}
          >
            <Icon name={item.icon} />
            {item.label}
          </div>
        ),
      )}
    </div>
  );
}
