// Thumbnails of pictures and videos for the folder screen, asked from the
// application a few at a time and kept while it runs.
import { backend } from "./api";

/** Pixels asked for; drawn smaller, sharp on screens with more pixels. */
const SIZE = 72;
/** Asked at the same time, so that a folder of photos does not hold up everything else. */
const AT_ONCE = 3;
/** Kept, the latest ones. */
const KEPT = 2000;

const kept = new Map<string, string | null>();
const asked = new Map<string, Promise<string | null>>();
const queue: (() => Promise<void>)[] = [];
let running = 0;

function next() {
  while (running < AT_ONCE && queue.length > 0) {
    const job = queue.shift()!;
    running += 1;
    void job().finally(() => {
      running -= 1;
      next();
    });
  }
}

/** A picture to show from what the application sent: width and height, then the pixels. */
export function pictureOf(buffer: ArrayBuffer): string | null {
  if (buffer.byteLength < 8) return null;
  const view = new DataView(buffer);
  const [width, height] = [view.getUint32(0, true), view.getUint32(4, true)];
  if (width === 0 || height === 0 || buffer.byteLength !== 8 + width * height * 4) return null;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context) return null;
  context.putImageData(new ImageData(new Uint8ClampedArray(buffer, 8), width, height), 0, 0);
  return canvas.toDataURL("image/png");
}

/** The thumbnail of a file as a picture to show, or null if Windows has none; asked again only when the file changed. */
export function thumbnail(path: string, modified: number): Promise<string | null> {
  const key = `${path}|${modified}`;
  if (kept.has(key)) return Promise.resolve(kept.get(key)!);
  const waiting = asked.get(key);
  if (waiting) return waiting;
  const promise = new Promise<string | null>((resolve) => {
    queue.push(async () => {
      try {
        resolve(pictureOf(await (await backend).orgThumb(path, SIZE)));
      } catch {
        resolve(null);
      }
    });
    next();
  }).then((picture) => {
    asked.delete(key);
    kept.set(key, picture);
    if (kept.size > KEPT) kept.delete(kept.keys().next().value!);
    return picture;
  });
  asked.set(key, promise);
  return promise;
}
