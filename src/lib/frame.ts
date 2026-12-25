// Turning, straightening and cropping: the sums for the box drawn on the photo.
// The engine does the same ones for the picture (src-tauri/src/frame.rs, which
// also says what comes in which order). Boxes are x, y, width and height as
// fractions of the turned photo.
import type { Frame } from "./types";

export type Box = [number, number, number, number];
const WHOLE: Box = [0, 0, 1, 1];

export const RATIOS: { id: string; label: string; hint: string }[] = [
  { id: "free", label: "Free", hint: "Any shape" },
  { id: "original", label: "Original", hint: "The shape the photo has" },
  { id: "4:5", label: "4:5", hint: "Portrait, for a feed" },
  { id: "1:1", label: "1:1", hint: "Square" },
  { id: "9:16", label: "9:16", hint: "Upright, for a story or a reel" },
  { id: "16:9", label: "16:9", hint: "Wide" },
];

/** Without everything that does nothing; undefined when nothing is left. */
export function tidyFrame(f: Frame | null | undefined): Frame | undefined {
  if (!f) return undefined;
  const out: Frame = {};
  const turn = (((f.turn ?? 0) % 4) + 4) % 4;
  if (turn) out.turn = turn;
  if (f.angle) out.angle = f.angle;
  if (f.crop && !(f.crop[2] > 0.9995 && f.crop[3] > 0.9995)) out.crop = f.crop;
  if (!Object.keys(out).length) return undefined;
  if (f.ratio && f.ratio !== "free") out.ratio = f.ratio;
  return out;
}

export function sameFrame(a: Frame | null | undefined, b: Frame | null | undefined): boolean {
  const [x, y] = [tidyFrame(a) ?? {}, tidyFrame(b) ?? {}];
  const [p, q] = [x.crop ?? WHOLE, y.crop ?? WHOLE];
  return (x.turn ?? 0) === (y.turn ?? 0) && Math.abs((x.angle ?? 0) - (y.angle ?? 0)) < 1e-4 && p.every((v, i) => Math.abs(v - q[i]) < 1e-5) && (x.ratio ?? null) === (y.ratio ?? null);
}

/** Width over height of the photo after its quarter turns. */
export const turnedRatio = (ratio: number, f: Frame | null | undefined) => ((f?.turn ?? 0) % 2 ? 1 / ratio : ratio);

/** A box on a photo of that shape, tilted by `angle` degrees: does it stay on it? */
function inside([x, y, w, h]: Box, ratio: number, angle: number): boolean {
  const t = (angle * Math.PI) / 180;
  const [sin, cos] = [Math.sin(t), Math.cos(t)];
  // Heights are 1 here, widths `ratio`.
  const [mx, my] = [(x + w / 2 - 0.5) * ratio, y + h / 2 - 0.5];
  const [a, b] = [(w * ratio) / 2, h / 2];
  const u = Math.abs(mx * cos + my * sin) + a * cos + b * Math.abs(sin);
  const v = Math.abs(my * cos - mx * sin) + a * Math.abs(sin) + b * cos;
  return u <= ratio / 2 + 1e-6 && v <= 0.5 + 1e-6 && x >= -1e-6 && y >= -1e-6 && x + w <= 1 + 1e-6 && y + h <= 1 + 1e-6;
}

/** What is really kept: the box, made smaller around its middle until no empty
 *  corner shows. `ratio` is the turned photo's. */
export function kept(f: Frame | null | undefined, ratio: number): Box {
  const [x, y, w, h] = f?.crop ?? WHOLE;
  const t = ((f?.angle ?? 0) * Math.PI) / 180;
  const [sin, cos] = [Math.sin(t), Math.cos(t)];
  const [mx, my] = [(x + w / 2 - 0.5) * ratio, y + h / 2 - 0.5];
  const hold = (v: number, max: number) => Math.min(max, Math.max(-max, v));
  const u = hold(mx * cos + my * sin, 0.49 * ratio);
  const v = hold(my * cos - mx * sin, 0.49);
  const [a, b] = [(w * ratio) / 2, h / 2];
  const s = Math.min(1, (ratio / 2 - Math.abs(u)) / (a * cos + b * Math.abs(sin)), (0.5 - Math.abs(v)) / (a * Math.abs(sin) + b * cos));
  const [cx, cy] = [(u * cos - v * sin) / ratio + 0.5, u * sin + v * cos + 0.5];
  return [cx - (w * s) / 2, cy - (h * s) / 2, w * s, h * s];
}

/** Width over height of what is kept of a photo of this shape. */
export function framedRatio(ratio: number, f: Frame | null | undefined): number {
  if (!f) return ratio;
  const r = turnedRatio(ratio, f);
  const [, , w, h] = kept(f, r);
  return (w * r) / h;
}
/** The long side of what is kept, as a part of the photo's own long side. */
export function framedLong(ratio: number, f: Frame | null | undefined): number {
  if (!f) return 1;
  const r = turnedRatio(ratio, f);
  const [, , w, h] = kept(f, r);
  return Math.max(w * r, h) / Math.max(r, 1);
}

/** Width over height a shape asks for; null for any. */
export function shapeOf(id: string | null | undefined, ratio: number): number | null {
  if (!id || id === "free") return null;
  if (id === "original") return ratio;
  const [w, h] = id.split(":").map(Number);
  return w > 0 && h > 0 ? w / h : null;
}

/** The largest box of a shape, in the middle of the photo. */
export function largest(id: string, ratio: number, angle: number): Box | null {
  const want = shapeOf(id, ratio);
  if (!want) return null;
  const [w, h] = want > ratio ? [1, ratio / want] : [want / ratio, 1];
  const box: Box = [(1 - w) / 2, (1 - h) / 2, w, h];
  return kept({ crop: box, angle }, ratio);
}

/** The frame after a quarter turn: the box goes along with the photo. */
export function turnFrame(f: Frame | null | undefined, right: boolean): Frame {
  const [x, y, w, h] = f?.crop ?? WHOLE;
  const crop: Box | null = f?.crop ? (right ? [1 - y - h, x, h, w] : [y, 1 - x - w, h, w]) : null;
  const other: Record<string, string> = { "9:16": "16:9", "16:9": "9:16", "1:1": "1:1", original: "original" };
  return { ...f, turn: ((f?.turn ?? 0) + (right ? 1 : 3)) % 4, crop, ratio: f?.ratio ? (other[f.ratio] ?? null) : null };
}

/** Which sides a drag moves: -1 left or top, 1 right or bottom, 0 neither; both 0
 *  moves the whole box. */
export type Grip = { x: -1 | 0 | 1; y: -1 | 0 | 1 };
const LEAST = 0.05;

/** The box after its grip was dragged by `dx`, `dy` (fractions), as far as the
 *  photo goes. `from` is the box when the drag began. */
export function dragged(from: Box, grip: Grip, dx: number, dy: number, o: { ratio: number; angle: number; shape: number | null }): Box {
  const ok = (b: Box) => b[2] >= LEAST - 1e-9 && b[3] >= LEAST - 1e-9 && inside(b, o.ratio, o.angle);
  /** From `a`, which is on the photo, as far towards `b` as it stays on it. */
  const towards = (a: Box, b: Box): Box => {
    if (ok(b)) return b;
    const at = (t: number) => a.map((v, i) => v + (b[i] - v) * t) as Box;
    let [lo, hi] = [0, 1];
    for (let i = 0; i < 24; i++) {
      const t = (lo + hi) / 2;
      if (ok(at(t))) lo = t;
      else hi = t;
    }
    return at(lo);
  };
  const [x, y, w, h] = from;
  if (!grip.x && !grip.y) {
    const side = towards(from, [x + dx, y, w, h]);
    return towards(side, [side[0], y + dy, w, h]);
  }
  const wide = grip.x ? w + dx * grip.x : w;
  const high = grip.y ? h + dy * grip.y : h;
  // The side or corner across from the grip stays; without one, the middle does.
  const box = (nw: number, nh: number): Box => [grip.x < 0 ? x + w - nw : grip.x > 0 ? x : x + (w - nw) / 2, grip.y < 0 ? y + h - nh : grip.y > 0 ? y : y + (h - nh) / 2, nw, nh];
  if (o.shape) {
    const k = o.shape / o.ratio; // width over height, in fractions
    // The larger of the two moves decides.
    const nw = Math.max(LEAST * Math.max(1, k), !grip.y ? wide : !grip.x ? high * k : Math.max(wide, high * k));
    return towards(from, box(nw, nw / k));
  }
  const [nw, nh] = [Math.max(LEAST, wide), Math.max(LEAST, high)];
  const side = towards(from, box(nw, h));
  return towards(side, [side[0], box(nw, nh)[1], side[2], nh]);
}
