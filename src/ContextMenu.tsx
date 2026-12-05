import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./icons";
import type { IconName } from "./icons";

export type MenuItem =
  | "line"
  | {
      /** None leaves the place of an icon empty, as for the choices of a submenu that is not marked. */
      icon?: IconName;
      label: string;
      /** The keys that do the same, shown at the right. */
      keys?: string;
      disabled?: boolean;
      /** Drawn in the colour of what cannot be taken back easily, such as removing. */
      danger?: boolean;
      /** Choosing it shows these items in place of the menu. */
      sub?: MenuItem[];
      run?: () => void;
    };

interface Props {
  /** Where the pointer was when the menu was asked for. */
  x: number;
  y: number;
  items: MenuItem[];
  onClose: () => void;
}

/** A menu at the pointer. It closes on a choice, a press elsewhere, Escape, scrolling or resizing. */
export function ContextMenu({ x, y, items: given, onClose }: Props) {
  const box = useRef<HTMLDivElement>(null);
  // The items shown: those given, or a submenu chosen among them.
  const [items, setItems] = useState(given);
  const [place, setPlace] = useState({ left: x, top: y });
  // The item chosen with the arrow keys; none until one is pressed.
  const [active, setActive] = useState(-1);

  // Kept inside the window.
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const { width, height } = element.getBoundingClientRect();
    setPlace({ left: Math.max(4, Math.min(x, window.innerWidth - width - 4)), top: Math.max(4, Math.min(y, window.innerHeight - height - 4)) });
  }, [x, y, items]);

  // Registered once and reading the latest `onClose`: another listener of
  // the same key press may redraw the screen, and a listener that is taken
  // off and put back during the dispatch would miss that very event.
  const close = useRef(onClose);
  close.current = onClose;
  /** Runs an item, or opens its submenu. */
  const choose = (item: Exclude<MenuItem, "line">) => {
    if (item.disabled) return;
    if (item.sub) {
      setItems(item.sub);
      setActive(-1);
      return;
    }
    close.current();
    item.run?.();
  };
  const keys = useRef({ items, active, choose });
  keys.current = { items, active, choose };
  useEffect(() => {
    // Focus goes back to where it was, such as the row the menu was opened for.
    const before = document.activeElement as HTMLElement | null;
    const shut = () => close.current();
    const onDown = (event: MouseEvent) => {
      if (!box.current?.contains(event.target as Node)) shut();
    };
    const onKey = (event: KeyboardEvent) => {
      const { items: list, active: at, choose: pick } = keys.current;
      const usable = list.map((item, index) => (item !== "line" && !item.disabled ? index : -1)).filter((index) => index >= 0);
      if (event.key === "Escape") shut();
      else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        if (usable.length === 0) return;
        const now = usable.indexOf(at);
        const next = event.key === "ArrowDown" ? (now + 1) % usable.length : now <= 0 ? usable.length - 1 : now - 1;
        setActive(usable[next]);
      } else if (event.key === "Enter" || event.key === " " || event.key === "ArrowRight") {
        const item = list[at];
        if (item && item !== "line" && (event.key !== "ArrowRight" || item.sub)) pick(item);
      } else if (event.key !== "Tab") return;
      else shut();
      // Nothing behind the menu reacts to the keys it uses.
      event.preventDefault();
      event.stopPropagation();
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
      if (before?.isConnected) before.focus({ preventScroll: true });
    };
  }, []);

  return (
    <div className="cmenu" role="menu" ref={box} style={place} onClick={(event) => event.stopPropagation()}>
      {items.map((item, index) =>
        item === "line" ? (
          <hr key={index} />
        ) : (
          <div
            key={index}
            role="menuitem"
            aria-disabled={item.disabled || undefined}
            className={`${item.disabled ? "off" : ""}${item.danger ? " danger" : ""}${index === active ? " key" : ""}`}
            onClick={() => choose(item)}
          >
            {item.icon ? <Icon name={item.icon} /> : <i className="ic" />}
            {item.label}
            {item.sub ? <i className="more" /> : item.keys && <kbd>{item.keys}</kbd>}
          </div>
        ),
      )}
    </div>
  );
}
