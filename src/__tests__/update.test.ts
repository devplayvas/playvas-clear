// New versions: asked at most once a day, not at all while the setting is
// off, never kept from a test build, and a failure keeps the last answer.
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ updateCheck: vi.fn() }));
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false }));

import { checking, newerVersion, setChecking } from "../update";

const DAY = 24 * 60 * 60 * 1000;
const NOW = Date.UTC(2026, 11, 5);
const NEWER = { version: "0.3.1", tag: "v0.3.1" };

beforeEach(() => {
  localStorage.clear();
  api.updateCheck.mockReset();
});

describe("new version check", () => {
  it("is on unless turned off, and asks nothing while off", async () => {
    expect(checking()).toBe(true);
    setChecking(false);
    expect(checking()).toBe(false);
    expect(await newerVersion("0.3.0", NOW)).toBeNull();
    expect(api.updateCheck).not.toHaveBeenCalled();
    setChecking(true);
    api.updateCheck.mockResolvedValue(NEWER);
    expect(await newerVersion("0.3.0", NOW)).toEqual(NEWER);
  });

  it("asks once a day and shows the kept answer in between", async () => {
    api.updateCheck.mockResolvedValue(NEWER);
    expect(await newerVersion("0.3.0", NOW)).toEqual(NEWER);
    expect(await newerVersion("0.3.0", NOW + DAY - 1)).toEqual(NEWER);
    expect(api.updateCheck).toHaveBeenCalledTimes(1);
    api.updateCheck.mockResolvedValue(null);
    expect(await newerVersion("0.3.0", NOW + DAY)).toBeNull();
    expect(api.updateCheck).toHaveBeenCalledTimes(2);
  });

  it("asks again after this program was updated or when the clock went back", async () => {
    api.updateCheck.mockResolvedValue(NEWER);
    await newerVersion("0.3.0", NOW);
    api.updateCheck.mockResolvedValue(null);
    expect(await newerVersion("0.3.1", NOW + 1)).toBeNull();
    expect(await newerVersion("0.3.1", NOW - 1)).toBeNull();
    expect(api.updateCheck).toHaveBeenCalledTimes(3);
  });

  it("keeps the last answer through a failure and waits a day to try again", async () => {
    api.updateCheck.mockResolvedValue(NEWER);
    await newerVersion("0.3.0", NOW);
    api.updateCheck.mockRejectedValue("failed");
    expect(await newerVersion("0.3.0", NOW + DAY)).toEqual(NEWER);
    expect(await newerVersion("0.3.0", NOW + DAY + 1)).toEqual(NEWER);
    expect(api.updateCheck).toHaveBeenCalledTimes(2);
  });

  it("keeps nothing from a test build, which does not ask", async () => {
    api.updateCheck.mockRejectedValue("lab");
    expect(await newerVersion("0.3.0", NOW)).toBeNull();
    expect(localStorage.getItem("playvas-clear.update")).toBeNull();
  });

  it("asks once for callers at the same time and ignores a kept answer it cannot read", async () => {
    localStorage.setItem("playvas-clear.update", "{broken");
    api.updateCheck.mockResolvedValue(NEWER);
    const both = await Promise.all([newerVersion("0.3.0", NOW), newerVersion("0.3.0", NOW)]);
    expect(both).toEqual([NEWER, NEWER]);
    expect(api.updateCheck).toHaveBeenCalledTimes(1);
  });
});
