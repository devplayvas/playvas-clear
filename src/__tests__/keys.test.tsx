// Keyboard use: each key does what the pointer does on the same element,
// nothing is removed by a key alone, and a window that asks first keeps
// the keys to itself.
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ContextMenu } from "../ContextMenu";
import { keyboard } from "../keys";

let stop = () => {};
const press = (key: string, extra: KeyboardEventInit = {}) => {
  const target = (document.activeElement ?? document.body) as HTMLElement;
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...extra }));
};
const frame = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 30))));

const log: string[] = [];
const on = (selector: string, type: string, name: string) => document.querySelector(selector)!.addEventListener(type, () => log.push(name));

beforeEach(() => {
  log.length = 0;
  document.body.innerHTML = `<div class="win">
    <nav class="side"><a class="on" id="m1">A</a><a id="m2">B</a><a class="off" id="m3">C</a><a id="m4">D</a></nav>
    <div class="screen">
      <div class="seg"><span class="on" id="s1">1</span><span id="s2">2</span><span id="s3">3</span></div>
      <div class="lbody">
        <div class="lrow" id="r1"><input type="checkbox" class="chk"><span class="nm">first.mp4</span></div>
        <div class="lrow" id="r2"><input type="checkbox" class="chk" disabled><span class="nm">second.iso</span></div>
        <div class="lrow" id="r3"><span class="nm">third</span></div>
      </div>
      <div class="ftable"><div class="frow" id="f1"><span class="fname"><i class="twist"></i>Users</span></div></div>
      <button class="btn pri review" id="go">Delete</button>
    </div>
    <div class="screen" hidden><div class="lbody"><div class="lrow" id="h1">hidden</div></div></div>
  </div>`;
  for (const id of ["m1", "m2", "m4", "s1", "s2", "s3", "r1", "r2", "r3", "f1", "go"]) on(`#${id}`, "click", `click ${id}`);
  for (const id of ["r1", "r3"]) {
    on(`#${id}`, "dblclick", `open ${id}`);
    on(`#${id}`, "contextmenu", `menu ${id}`);
  }
  on("#r1 input", "change", "check r1");
  on("#f1 .twist", "click", "twist f1");
  // As on the screens, a box and an arrow keep their clicks from the row.
  for (const inner of document.querySelectorAll(".lrow input, .twist")) inner.addEventListener("click", (event) => event.stopPropagation());
  stop = keyboard(document.querySelector<HTMLElement>(".win")!);
});

afterEach(() => {
  stop();
  cleanup();
});

describe("keyboard", () => {
  it("lets Tab reach one element of each group, and names boxes after their row", () => {
    const index = (id: string) => document.getElementById(id)!.getAttribute("tabindex");
    expect([index("m1"), index("m2"), index("m4")]).toEqual(["0", "-1", "-1"]);
    expect(document.getElementById("m3")!.hasAttribute("tabindex")).toBe(false);
    expect(document.getElementById("m1")!.getAttribute("aria-current")).toBe("page");
    expect([index("s1"), index("s2")]).toEqual(["0", "-1"]);
    expect([index("r1"), index("r2"), index("r3")]).toEqual(["0", "-1", "-1"]);
    expect(document.querySelector("#r1 input")!.getAttribute("aria-label")).toBe("first.mp4");
    // Rows of a screen that is not shown are not reached.
    expect(index("h1")).toBe("-1");
  });

  it("moves through the menu without opening, skips what is off, and opens with Enter", () => {
    document.getElementById("m2")!.focus();
    press("ArrowDown");
    expect(document.activeElement!.id).toBe("m4");
    expect(log).toEqual([]);
    press("ArrowDown");
    expect(document.activeElement!.id).toBe("m1");
    press("Enter");
    expect(log).toEqual(["click m1"]);
  });

  it("chooses switches with Left and Right", () => {
    document.getElementById("s1")!.focus();
    press("ArrowRight");
    press("ArrowLeft");
    press("ArrowLeft");
    expect(log).toEqual(["click s2", "click s1", "click s3"]);
  });

  it("moves through rows, checks with Space, opens with Enter and asks for the menu", () => {
    document.getElementById("r1")!.focus();
    press(" ");
    expect(log).toEqual(["check r1"]);
    press("ArrowDown");
    expect(document.activeElement!.id).toBe("r2");
    // A box that cannot be checked stays as it is; moving does not click.
    press(" ");
    press("ArrowDown");
    press("Enter");
    press("F10", { shiftKey: true });
    press("ContextMenu");
    expect(log).toEqual(["check r1", "open r3", "menu r3", "menu r3"]);
    // A row without a box is chosen with Space.
    press(" ");
    expect(log[log.length - 1]).toBe("click r3");
    press("Home");
    expect(document.activeElement!.id).toBe("r1");
  });

  it("opens a folder of the table in place with Right", () => {
    document.getElementById("f1")!.focus();
    press("ArrowRight");
    expect(log).toEqual(["twist f1"]);
  });

  it("only asks with Delete, and not while the button is off", () => {
    document.getElementById("r1")!.focus();
    press("Delete");
    expect(log).toEqual(["click go"]);
    document.querySelector<HTMLButtonElement>("#go")!.disabled = true;
    press("Delete");
    expect(log).toEqual(["click go"]);
  });

  it("leaves the keys to a window that asks first", async () => {
    document.querySelector(".win")!.insertAdjacentHTML("beforeend", '<div class="veil"><div class="seg"><span class="on" id="v1">x</span><span id="v2">y</span></div></div>');
    await frame();
    on("#v2", "click", "click v2");
    document.getElementById("r1")!.focus();
    press("Delete");
    press(" ");
    expect(log).toEqual([]);
    document.getElementById("v1")!.focus();
    press("ArrowRight");
    expect(log).toEqual(["click v2"]);
  });

  it("follows what the screen changes", async () => {
    document.getElementById("s1")!.classList.remove("on");
    document.getElementById("s3")!.classList.add("on");
    await frame();
    expect(document.getElementById("s3")!.getAttribute("tabindex")).toBe("0");
    expect(document.getElementById("s3")!.getAttribute("aria-selected")).toBe("true");
  });
});

describe("menu", () => {
  it("is chosen with the arrow keys, skips what is off, and gives the focus back", () => {
    const row = document.getElementById("r1")!;
    row.focus();
    const ran: string[] = [];
    const close = vi.fn();
    const { unmount } = render(
      <ContextMenu
        x={10}
        y={10}
        onClose={close}
        items={[
          { icon: "open", label: "a", run: () => ran.push("a") },
          "line",
          { icon: "open", label: "b", disabled: true, run: () => ran.push("b") },
          { icon: "open", label: "c", run: () => ran.push("c") },
        ]}
      />,
    );
    act(() => press("ArrowDown"));
    act(() => press("ArrowDown"));
    act(() => press("Enter"));
    expect(ran).toEqual(["c"]);
    expect(close).toHaveBeenCalled();
    // The row behind it did not react to those keys.
    expect(log).toEqual([]);
    unmount();
    expect(document.activeElement).toBe(row);
  });

  it("closes with Escape", () => {
    const close = vi.fn();
    render(<ContextMenu x={1} y={1} onClose={close} items={[{ icon: "open", label: "a", run: () => {} }]} />);
    press("Escape");
    expect(close).toHaveBeenCalled();
  });
});
