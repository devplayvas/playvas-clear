// Keyboard use of the whole window, in one place. Each key calls what a
// pointer would do on the same element (click, double click, right click),
// so that every screen keeps a single behaviour for both.
//
// - Menu on the left: Tab reaches it, Up and Down move, Enter and Space open.
// - Switches (`.seg`, `.bigtabs`, `.tabs`): Left and Right choose.
// - Rows of lists and tables: Up and Down move, Home and End jump, Space
//   checks (or selects a row without a box), Enter opens, the menu key or
//   Shift+F10 opens the menu of the row, Delete asks to remove what is
//   checked (it opens the confirmation; nothing is removed by a key alone).
// - In the folder table, Right opens a folder in place and Left closes it.

/** Groups of buttons of which one is chosen. */
const SWITCHES = ".seg > span, .bigtabs > span, .tabs > span";
/** Rows that can be moved through with Up and Down. */
const ROWS = ".lrow:not(.damaged), .frow, .crow, .it, .oit";
const MENU = ".side a:not(.off)";
const FOCUSABLE = `${MENU}, ${SWITCHES}, ${ROWS}`;

// Screens that are not shown, and parts of them, carry `hidden`.
const visible = (element: Element) => !element.closest("[hidden]");

/** The elements that move together with `element` under the arrow keys. */
function siblings(element: HTMLElement): HTMLElement[] {
  if (element.matches(MENU)) return [...document.querySelectorAll<HTMLElement>(MENU)].filter(visible);
  if (element.matches(SWITCHES)) return [...element.parentElement!.children].filter((child): child is HTMLElement => child.tagName === "SPAN" && visible(child));
  const list = element.parentElement?.closest(".lbody, .ftable, .list, .oitems, .found, .card") ?? element.parentElement!;
  return [...list.querySelectorAll<HTMLElement>(ROWS)].filter(visible);
}

/** One element of each group can be reached with Tab: the chosen one, or the first. */
function rove() {
  const done = new Set<HTMLElement>();
  for (const element of document.querySelectorAll<HTMLElement>(FOCUSABLE)) {
    if (done.has(element)) continue;
    const group = siblings(element);
    const current = group.find((other) => other === document.activeElement) ?? group.find((other) => other.classList.contains("on")) ?? group[0];
    for (const other of group) {
      done.add(other);
      const index = other === current ? "0" : "-1";
      if (other.getAttribute("tabindex") !== index) other.setAttribute("tabindex", index);
      if (other.matches(MENU)) {
        if (other.getAttribute("role") !== "button") other.setAttribute("role", "button");
        if (other.classList.contains("on")) other.setAttribute("aria-current", "page");
        else other.removeAttribute("aria-current");
      } else if (other.matches(SWITCHES)) {
        if (other.getAttribute("role") !== "tab") other.setAttribute("role", "tab");
        other.setAttribute("aria-selected", String(other.classList.contains("on")));
      } else {
        other.setAttribute("aria-selected", String(other.classList.contains("on")));
      }
    }
    if (!done.has(element)) element.setAttribute("tabindex", "-1");
  }
  // A box without a name is read out with the name of its row.
  for (const box of document.querySelectorAll<HTMLInputElement>(`:is(${ROWS}) input[type="checkbox"]:not([aria-label])`)) {
    const row = box.closest(ROWS);
    const name = row?.querySelector(".nm, .fit, .fname, b, span")?.textContent?.trim();
    if (name) box.setAttribute("aria-label", name);
  }
}

/** Where a row would be pointed at, for the events that need a position. */
function centre(element: HTMLElement) {
  const box = element.getBoundingClientRect();
  return { clientX: box.left + Math.min(box.width / 2, 160), clientY: box.top + box.height / 2 };
}

function go(element: HTMLElement | undefined, choose: boolean) {
  if (!element) return;
  element.focus();
  element.scrollIntoView?.({ block: "nearest" });
  if (choose) element.click();
}

/** The row below or above in a grid of icons: the nearest one in the next line. */
function vertical(group: HTMLElement[], from: HTMLElement, down: boolean) {
  const start = from.getBoundingClientRect();
  let best: HTMLElement | undefined;
  let score = Infinity;
  for (const other of group) {
    const box = other.getBoundingClientRect();
    const gap = down ? box.top - start.top : start.top - box.top;
    if (gap < start.height / 2) continue;
    const value = gap * 4 + Math.abs(box.left - start.left);
    if (value < score) [best, score] = [other, value];
  }
  return best;
}

function onKey(event: KeyboardEvent) {
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
  const element = event.target as HTMLElement | null;
  if (!element || !element.matches?.(FOCUSABLE)) return;
  // Only the window that is answered first reacts while one is open.
  const veil = document.querySelector(".veil");
  if (veil && !veil.contains(element)) return;
  const group = siblings(element);
  const at = group.indexOf(element);
  const key = event.key;
  const menu = element.matches(MENU);
  const switches = element.matches(SWITCHES);
  const icons = element.matches(".oit");

  if (menu || switches) {
    const back = menu ? "ArrowUp" : "ArrowLeft";
    const next = menu ? "ArrowDown" : "ArrowRight";
    if (key === back || key === next) go(group[(at + (key === next ? 1 : group.length - 1)) % group.length], switches);
    else if (key === "Home" || key === "End") go(key === "Home" ? group[0] : group[group.length - 1], switches);
    else if (key === "Enter" || key === " ") element.click();
    else return;
    event.preventDefault();
    return;
  }

  // Rows.
  if (key === "ArrowDown" || key === "ArrowUp") {
    if (event.shiftKey) return;
    go(icons ? vertical(group, element, key === "ArrowDown") : group[at + (key === "ArrowDown" ? 1 : -1)], icons);
  } else if (icons && (key === "ArrowLeft" || key === "ArrowRight")) {
    go(group[at + (key === "ArrowRight" ? 1 : -1)], true);
  } else if (key === "Home" || key === "End") {
    go(key === "Home" ? group[0] : group[group.length - 1], icons);
  } else if (element.matches(".frow") && (key === "ArrowRight" || key === "ArrowLeft")) {
    const twist = element.querySelector<HTMLElement>(key === "ArrowRight" ? ".twist:not(.open):not(.none)" : ".twist.open");
    if (!twist) return;
    twist.click();
  } else if (key === " ") {
    const box = element.querySelector<HTMLInputElement>('input[type="checkbox"]');
    if (box) {
      if (!box.disabled) box.click();
    } else element.click();
  } else if (key === "Enter") {
    // The folder screen opens the chosen item with Enter by itself.
    if (icons) return;
    element.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, ...centre(element) }));
  } else if (key === "ContextMenu" || (key === "F10" && event.shiftKey)) {
    element.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, ...centre(element) }));
  } else if (key === "Delete") {
    // The button that opens the confirmation of the screen that is shown.
    const ask = document.querySelector<HTMLButtonElement>(".screen:not([hidden]) .btn.review:not(:disabled)");
    if (!ask) return;
    ask.click();
  } else return;
  event.preventDefault();
}

/** Starts keyboard use; returns what stops it. */
export function keyboard(root: HTMLElement) {
  let pending = 0;
  const later = () => {
    if (pending) return;
    pending = requestAnimationFrame(() => {
      pending = 0;
      rove();
    });
  };
  const watch = new MutationObserver(later);
  watch.observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "hidden"] });
  root.addEventListener("focusin", later);
  window.addEventListener("keydown", onKey);
  rove();
  return () => {
    watch.disconnect();
    cancelAnimationFrame(pending);
    root.removeEventListener("focusin", later);
    window.removeEventListener("keydown", onKey);
  };
}
