// Skim: run through a clip at 2, 5 or 10 times its speed.
//
// At 2x the player itself can do it, with sound. Beyond that it can't: 4K at 60
// frames a second is 300 frames a second at 5x, and this machine's decoder ends
// at about 165. So here only the frames that will be seen are decoded: a few,
// evenly spread, from each group of pictures (a keyframe and what follows it),
// and none that no other frame needs. DJI's clips mark every other frame as one
// of those, which halves the work.
//
// The clock is the promise: at 5x, ten seconds of film take two. When a disk or
// the decoder falls behind, the clock waits for it; it never runs past something
// that wasn't shown.
//
// Measured numbers: docs/changes/2026-12-25-skim-grab-export.md.

import { api } from "$lib/api";
import { paintFrame, type ScrubIndex, type ScrubSample } from "$lib/scrub-engine";

export const SPEEDS = [2, 5, 10] as const;
export type Speed = (typeof SPEEDS)[number];
/** The next speed when the key is pressed again; round to the first after the
 *  last. `slower`: one down, 0 = stop. */
export function nextSpeed(now: number, first: Speed, slower = false): Speed | 0 {
  const at = SPEEDS.indexOf(now as Speed);
  if (slower) return at > 0 ? SPEEDS[at - 1] : 0;
  return at < 0 ? first : SPEEDS[(at + 1) % SPEEDS.length];
}

// ── which frames ────────────────────────────────────────────────────────────

/** Pictures a second that are worth making: more isn't seen as smoother. */
const PER_SECOND = 30;

/** How many pictures of a group to show. `group` seconds of film with `frames`
 *  that have to be decoded in order, at `speed`, when `fps` frames a second can
 *  be decoded: the last picture is at (n-1)/n of the group, so everything up to
 *  there is decoded. */
export function picturesPer(group: number, frames: number, speed: number, fps: number): number {
  const groups = speed / group; // a second
  for (let n = Math.min(frames, Math.max(1, Math.round((PER_SECOND * group) / speed))); n > 1; n--) {
    if (groups * ((frames * (n - 1)) / n + 1) <= fps) return n;
  }
  return 1;
}

/** Is this a frame no other one needs? From the first picture unit in it. HEVC:
 *  the even types below 16 ("sub-layer non-reference"); H.264: nal_ref_idc 0. */
export function disposable(codec: string, sample: Uint8Array): boolean {
  const hevc = /^(hvc1|hev1|dvh1|dvhe)/.test(codec);
  if (!hevc && !/^avc/.test(codec)) return false;
  for (let i = 0; i + 5 < sample.length; ) {
    const len = ((sample[i] << 24) | (sample[i + 1] << 16) | (sample[i + 2] << 8) | sample[i + 3]) >>> 0;
    const head = sample[i + 4];
    if (hevc) {
      const type = (head >> 1) & 63;
      if (type < 32) return type < 16 && type % 2 === 0;
    } else {
      const type = head & 31;
      if (type >= 1 && type <= 5) return (head & 0x60) === 0;
    }
    i += 4 + len;
  }
  return false;
}

/** `n` of these frames, evenly over the time they cover (`from` to `to`). */
export function spread(times: readonly number[], from: number, to: number, n: number): number[] {
  const out: number[] = [];
  for (let k = 0, at = 0; k < n; k++) {
    const want = from + ((to - from) * k) / n;
    while (at + 1 < times.length && Math.abs(times[at + 1] - want) <= Math.abs(times[at] - want)) at++;
    if (out[out.length - 1] !== at) out.push(at);
  }
  return out;
}

// ── running ─────────────────────────────────────────────────────────────────

interface Group {
  /** Index of its keyframe in `samples`, and of the next one. */
  from: number;
  to: number;
  start: number;
  end: number;
}

/** A picture ready to be shown. */
interface Ready {
  t: number;
  /** Until when it is the right one. */
  till: number;
  canvas: HTMLCanvasElement;
}

export interface SkimStats {
  /** From the key to the first picture. */
  firstMs: number;
  pictures: number;
  /** The longest time one picture stood still. */
  longestMs: number;
  /** How much the clock had to wait, in all. */
  waitedMs: number;
  /** Film seconds and real seconds. */
  film: number;
  real: number;
}

export interface SkimHooks {
  /** The box it is shown in, in layout pixels. */
  box: () => { w: number; h: number };
  show: (picture: HTMLCanvasElement, t: number) => void;
  /** The end of the clip was shown. */
  end: () => void;
  /** It can't go on (the decoder gave up). */
  failed: () => void;
}

/** Millions of pixels a second the decoder is asked for. Learned while skimming:
 *  less after it fell behind, a little more while it keeps up. */
let budget = 650;
const BUDGET_MAX = 1100;
/** Pictures made ahead: a third of a second at 30 a second. */
const AHEAD = 10;
/** Nobody sees more detail than this at 5x. */
const WIDEST = 1920;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export class Skimmer {
  readonly stats: SkimStats = { firstMs: 0, pictures: 0, longestMs: 0, waitedMs: 0, film: 0, real: 0 };
  private decoder: VideoDecoder | null = null;
  private groups: Group[] = [];
  private ready: Ready[] = [];
  private spare: HTMLCanvasElement[] = [];
  /** Timestamps (µs) to show, with how long each is right. */
  private wanted = new Map<number, { t: number; till: number }>();
  private over = false;
  private allIn = false;
  private raf = 0;
  private t0 = 0;
  private base = 0;
  private lastShow = 0;
  private lastT = 0;
  private began = performance.now();
  private slow = 0;
  private wake: (() => void) | null = null;

  constructor(
    private path: string,
    private index: ScrubIndex,
    private speed: number,
    from: number,
    private hooks: SkimHooks,
  ) {
    const { samples, syncIdx, durationS } = index;
    const first = this.groupAt(from);
    for (let i = first; i < syncIdx.length; i++) {
      const to = syncIdx[i + 1] ?? samples.length;
      const start = samples[syncIdx[i]].cts;
      const end = i + 1 < syncIdx.length ? samples[to].cts : Math.max(durationS, start + 0.04);
      this.groups.push({ from: syncIdx[i], to, start, end });
    }
    this.base = this.lastT = from;
    this.open();
    void this.feed().catch(() => this.fail());
    this.raf = requestAnimationFrame(this.tick);
  }

  private groupAt(t: number): number {
    const { samples, syncIdx } = this.index;
    let at = 0;
    while (at + 1 < syncIdx.length && samples[syncIdx[at + 1]].cts <= t + 0.02) at++;
    return at;
  }

  private open() {
    const { codec, codedWidth, codedHeight, description, hardware } = this.index;
    this.decoder = new VideoDecoder({ output: (f) => this.got(f), error: () => this.fail() });
    // As the clip was opened: asked for hardware it can't have, it gives up.
    this.decoder.configure({ codec, codedWidth, codedHeight, description, hardwareAcceleration: hardware ? "prefer-hardware" : "no-preference", optimizeForLatency: true });
    this.decoder.ondequeue = () => this.stir();
  }
  private stir() {
    const w = this.wake;
    this.wake = null;
    w?.();
  }
  /** Until something was decoded or shown. */
  private pause = () => Promise.race([new Promise<void>((r) => (this.wake = r)), sleep(50)]);

  /** A decoded frame: kept as a small picture and given back at once. Holding on
   *  to frames leaves the decoder nothing to decode into. */
  private got(f: VideoFrame) {
    // Frames come in the order they are shown. One from before this that never
    // came (cut off at the start of a group) won't, and isn't waited for.
    for (const t of this.wanted.keys()) if (t < f.timestamp) this.wanted.delete(t);
    const w = this.wanted.get(f.timestamp);
    if (!w || this.over) return f.close();
    this.wanted.delete(f.timestamp);
    const canvas = this.spare.pop() ?? document.createElement("canvas");
    const box = this.hooks.box();
    const k = Math.min(1, WIDEST / (box.w * Math.min(window.devicePixelRatio || 1, 2)));
    paintFrame(canvas, f, box.w, box.h, this.index.rotation, k);
    f.close();
    const at = this.ready.findIndex((r) => r.t > w.t);
    const r = { ...w, canvas };
    if (at < 0) this.ready.push(r);
    else this.ready.splice(at, 0, r);
  }

  private async feed() {
    const { samples, codec, codedWidth, codedHeight } = this.index;
    const pixels = (codedWidth * codedHeight) / 1e6;
    let share = 1; // of a group's frames that others need
    const read = (g: Group) => {
      const all = g.to - g.from;
      const n = picturesPer(g.end - g.start, Math.max(1, Math.round(all * share)), this.speed, budget / pixels);
      let last = g.from;
      const until = g.start + ((g.end - g.start) * (n - 1)) / n;
      for (let i = g.from; i < g.to; i++) if (samples[i].cts <= until + 0.01) last = i;
      const off = samples[g.from].offset;
      let end = off;
      for (let i = g.from; i <= last; i++) end = Math.max(end, samples[i].offset + samples[i].size);
      return { g, n, last, off, bytes: api.readFileRange(this.path, off, end - off).then((b) => new Uint8Array(b)) };
    };
    // The next group is read while this one is decoded.
    let coming = this.groups.length ? read(this.groups[0]) : null;
    for (let k = 0; coming && !this.over; k++) {
      const { g, n, last, off, bytes } = coming;
      const buf = await bytes;
      if (this.over) return;
      const next = this.groups[k + 1];
      coming = next ? read(next) : null;
      const chunk = (s: ScrubSample) => (s.offset - off + s.size <= buf.length ? buf.subarray(s.offset - off, s.offset - off + s.size) : null);
      const keep: { s: ScrubSample; data: Uint8Array }[] = [];
      let seen = 0;
      for (let i = g.from; i <= last; i++) {
        const data = chunk(samples[i]);
        if (!data) continue;
        seen++;
        if (i === g.from || !disposable(codec, data)) keep.push({ s: samples[i], data });
      }
      if (seen > 4) share = keep.length / seen;
      const shown = [...keep].sort((a, b) => a.s.cts - b.s.cts);
      const picks = spread(shown.map((x) => x.s.cts), g.start, g.end, n);
      picks.forEach((at, j) => {
        const t = shown[at].s.cts;
        const till = j + 1 < picks.length ? shown[picks[j + 1]].s.cts : g.end;
        this.wanted.set(Math.round(t * 1e6), { t, till });
      });
      for (const [i, { s, data }] of keep.entries()) {
        while (!this.over && (this.decoder!.decodeQueueSize > 6 || this.ready.length + this.wanted.size - picks.length >= AHEAD)) await this.pause();
        if (this.over) return;
        this.decoder!.decode(new EncodedVideoChunk({ type: i ? "delta" : "key", timestamp: Math.round(s.cts * 1e6), data }));
      }
    }
    if (this.over) return;
    await this.decoder!.flush();
    this.allIn = true;
  }

  private tick = (now: number) => {
    if (this.over) return;
    this.raf = requestAnimationFrame(this.tick);
    if (!this.stats.pictures && !this.ready.length) {
      if (this.allIn) this.finish();
      return;
    }
    if (!this.stats.pictures) {
      this.t0 = now;
      this.base = this.ready[0].t;
      this.stats.firstMs = Math.round(performance.now() - this.began);
    }
    let clock = this.base + ((now - this.t0) / 1000) * this.speed;
    let due: Ready | null = null;
    while (this.ready.length && this.ready[0].t <= clock + 0.001) {
      if (due) this.spare.push(due.canvas);
      due = this.ready.shift()!;
    }
    if (due) {
      const { t, till, canvas } = due;
      this.hooks.show(canvas, t);
      this.spare.push(canvas);
      if (this.lastShow) this.stats.longestMs = Math.max(this.stats.longestMs, Math.round(now - this.lastShow));
      this.lastShow = now;
      this.lastT = till;
      this.stats.pictures++;
      this.stats.film = till - this.base;
      this.stats.real = (now - this.t0) / 1000;
      this.stir();
    }
    // Past what there is to see: wait for it, or it's over.
    if (!this.ready.length && clock >= this.lastT) {
      if (this.allIn) return this.finish();
      const late = (clock - this.lastT) / this.speed;
      this.t0 += late * 1000;
      this.stats.waitedMs += late * 1000;
      this.slow += late * 1000;
      if (this.slow > 150) {
        budget = Math.max(120, budget * 0.75);
        this.slow = 0;
      }
    } else if (this.ready.length >= AHEAD - 3) budget = Math.min(BUDGET_MAX, budget * 1.002);
  };

  private finish() {
    this.close();
    this.hooks.end();
  }
  private fail() {
    if (this.over) return;
    this.close();
    this.hooks.failed();
  }
  close() {
    if (this.over) return;
    this.over = true;
    cancelAnimationFrame(this.raf);
    this.stir();
    this.ready = [];
    this.spare = [];
    try {
      this.decoder?.close();
    } catch {
      /* it closed itself */
    }
    this.decoder = null;
  }
}
