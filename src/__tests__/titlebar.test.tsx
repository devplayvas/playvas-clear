// The new version in the title bar: shown while checking is on, and an
// answer that arrives after it was turned off is not shown.
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ about: vi.fn(), updateCheck: vi.fn(), updateOpen: vi.fn() }));
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false }));

import { Titlebar } from "../Titlebar";
import { setChecking } from "../update";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

describe("title bar", () => {
  it("shows no late answer once checking was turned off, and shows it when turned on again", async () => {
    api.about.mockResolvedValue({ version: "0.3.0", errors: false });
    let answer: (value: unknown) => void = () => {};
    api.updateCheck.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const { container } = render(<Titlebar />);
    await settle();
    act(() => setChecking(false));
    await settle();
    await act(async () => answer({ version: "0.3.1", tag: "v0.3.1" }));
    await settle();
    expect(container.querySelector(".newver")).toBeNull();
    act(() => setChecking(true));
    await settle();
    expect(container.querySelector(".newver")?.textContent).toContain("0.3.1");
    expect(api.updateCheck).toHaveBeenCalledTimes(1);
  });
});
