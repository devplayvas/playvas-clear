// Thumbnails: a few asked at a time, each file once while it is unchanged,
// and nothing shown from data that does not fit.
import { describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("../api", () => ({ backend: Promise.resolve(api), insideApp: false }));

import { pictureOf, thumbnail } from "../thumbs";

describe("thumbnails", () => {
  it("refuses data whose size does not match its width and height", () => {
    expect(pictureOf(new ArrayBuffer(0))).toBeNull();
    const short = new ArrayBuffer(8 + 10);
    new DataView(short).setUint32(0, 2, true);
    new DataView(short).setUint32(4, 2, true);
    expect(pictureOf(short)).toBeNull();
    expect(pictureOf(new ArrayBuffer(8))).toBeNull();
  });

  it("asks three at a time, a file once, and again only once it changed", async () => {
    let now = 0;
    let most = 0;
    const calls: string[] = [];
    const release: (() => void)[] = [];
    api.orgThumb = (path: string) => {
      calls.push(path);
      now += 1;
      most = Math.max(most, now);
      return new Promise<ArrayBuffer>((resolve) =>
        release.push(() => {
          now -= 1;
          resolve(new ArrayBuffer(0));
        }),
      );
    };
    const paths = ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"];
    const all = Promise.all([...paths.map((path) => thumbnail(path, 1)), thumbnail("a.jpg", 1)]);
    for (let round = 0; round < 10 && release.length < 5; round += 1) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      release.splice(0).forEach((done) => done());
    }
    expect(await all).toEqual([null, null, null, null, null, null]);
    expect(most).toBe(3);
    expect(calls.sort()).toEqual(paths);
    await thumbnail("a.jpg", 1);
    expect(calls.length).toBe(5);
    const changed = thumbnail("a.jpg", 2);
    await new Promise((resolve) => setTimeout(resolve, 0));
    release.splice(0).forEach((done) => done());
    await changed;
    expect(calls.length).toBe(6);
  });
});
