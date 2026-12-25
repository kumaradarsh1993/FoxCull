// Plays the film: every picture and every sound of an edit, as one thing. It
// reads the same two lists as the export, `pictures()` and `voices()`.
//
// The computer's clock is the clock. Four <video> elements take turns: only the
// picture on top is decoded, and what comes next is loaded early and already
// running, unseen, when its cut comes. They are kept in step by running a little
// faster or slower, never by a jump you'd see; when a picture can't keep up or
// isn't there yet, the clock waits for it.
//
// A sound that lies whole under its own picture comes out of that picture's
// element, so nothing extra is loaded and it can't slip. Every other one (a
// song, a clip whose picture is covered, a sound pulled further than its
// picture) has an <audio> element while it is near. All of them go through one
// mixer and `static/limiter.js`, which does what the export's limiter does.
//
// A photo needs no element: the page shows its picture by itself.
import { afterwards, extent, filmLength, filmStart, pictures, voices, type Clip, type Edit, type Picture, type Voice } from "./model";

/** A stretch of the film, and the one it goes on from in the same file. */
type Part = Picture & { key: string; run: number };
/** One media element, and where it was told to go. */
type Deck = {
  v: HTMLMediaElement;
  src: string;
  /** Seek waiting for the file's header, or for the seek before it. */
  want: number | null;
  gain: GainNode | null;
  loud: number;
};
type Slot = Deck & {
  v: HTMLVideoElement;
  /** The part it holds: which stretch, of which file. */
  key: string | null;
  path: string;
  clip: Clip | null;
  /** It has shown a frame of this file, so there is something to look at. */
  lit: boolean;
  used: number;
};
/** Sounds of one file that lie at the same distance from the film's start: one
 *  element plays them all. */
type Tune = { key: string; path: string; offset: number; voices: Voice[] };

export type PlayerEvents = {
  time: (t: number) => void;
  /** `rate`: 1 as filmed, 2 twice as fast, -1 backwards. */
  playing: (on: boolean, rate: number) => void;
  /** Which element to show and what it holds (-1 = black, PHOTO = the clip is a
   *  photo). */
  show: (slot: number, clip: Clip | null) => void;
  /** The photos on screen now or soon, so their pictures are there in time. */
  photos: (clips: Clip[]) => void;
  /** An element learned its picture's size. */
  size: (slot: number, w: number, h: number) => void;
  /** The file's real length, when it isn't what the header said. */
  length: (path: string, seconds: number) => void;
  /** This file can't be played as it is. */
  unplayable: (path: string) => void;
};

/** Where a photo is shown: not in any of the elements. */
export const PHOTO = 100;
/** Load what comes next this long before its cut, */
const AHEAD_S = 4;
/** and have it running this long before. */
const LEAD_S = 0.12;
/** An element this far off is moved; nearer, it only runs faster or slower. */
const FAR_S = 0.3;
/** How the speeds of J and L go up. */
const SPEEDS = [1, 2, 4, 8];

export class Player {
  private slots: Slot[];
  private tunes = new Map<string, Deck>();
  private parts: Part[] = [];
  /** What comes out of the picture's own element, by run. */
  private own = new Map<number, Voice[]>();
  private others: Tune[] = [];
  private film = 0;
  /** Where its first picture is: playing starts there. */
  private first = 0;
  private end = 0;
  private t = 0;
  private rate = 0;
  /** Where this run of playing ends: with the film, or with the last sound. */
  private until = 0;
  private raf = 0;
  private turn = 0;
  private shown = -2;
  private shownClip: Clip | null = null;
  /** The element that should be on screen but has no picture yet. */
  private due: Slot | null = null;
  /** A frame shown instead of the film's: an edge being trimmed. */
  private peek: { clip: Clip; at: number } | null = null;
  private dead = false;
  /** performance.now() at which the clock was last looked at. */
  private moved = 0;
  /** Since when it has been waiting for a picture. */
  private held = 0;
  private lagging = false;
  /** Just told to play: the clock starts with the picture. */
  private starting: { at: number; from: number } | null = null;
  /** Pictures of the photos coming up, by address. */
  private pics = new Map<string, HTMLImageElement>();
  private near = "";
  private hidden: ReturnType<typeof setInterval> | undefined;
  private quiet: ReturnType<typeof setTimeout> | undefined;
  private ctx: AudioContext | null = null;
  private mix: GainNode | null = null;
  /** For looking at from outside: how playing went. */
  readonly stats = { waits: 0, waited: 0, jumps: 0, worst: 0 };

  constructor(
    videos: HTMLVideoElement[],
    /** Where a file is loaded from: "" = not known yet, null = it can't be had. */
    private where: (path: string) => string | null,
    private say: PlayerEvents,
  ) {
    this.mixer();
    this.slots = videos.map((v) => ({ v, src: "", want: null, gain: null, loud: 0, key: null, path: "", clip: null, lit: false, used: 0 }));
    this.slots.forEach((s, i) => {
      const v = s.v;
      v.preload = "auto";
      v.playsInline = true;
      this.plug(s);
      v.addEventListener("loadedmetadata", () => {
        this.say.size(i, v.videoWidth, v.videoHeight);
        // Sound but no picture: the browser has no decoder for this one.
        if (s.path && !v.videoWidth) this.say.unplayable(s.path);
        if (s.path && Number.isFinite(v.duration) && v.duration > 0) this.say.length(s.path, v.duration);
        this.apply(s);
        this.sync();
      });
      const arrived = () => {
        if (v.readyState >= 2) s.lit = true;
        this.apply(s);
        if (this.due === s && v.readyState >= 2) this.sync();
      };
      v.addEventListener("loadeddata", arrived);
      v.addEventListener("seeked", arrived);
      v.addEventListener("error", () => {
        if (s.path && v.error && v.error.code !== MediaError.MEDIA_ERR_ABORTED) this.say.unplayable(s.path);
      });
    });
  }

  private url(path: string): string {
    return this.where(path) ?? "";
  }
  get time() {
    return this.t;
  }
  get playing() {
    return this.rate !== 0;
  }
  get speed() {
    return this.rate;
  }

  // ── the mixer ────────────────────────────────────────────────────────────

  private mixer() {
    try {
      const ctx = new AudioContext();
      const mix = ctx.createGain();
      this.ctx = ctx;
      this.mix = mix;
      ctx.audioWorklet
        .addModule("/limiter.js")
        .then(() => {
          if (this.dead) return;
          const limiter = new AudioWorkletNode(ctx, "foxcull-limiter", { outputChannelCount: [2] });
          mix.connect(limiter).connect(ctx.destination);
        })
        .catch(() => {
          // Better a little squashed than crackling.
          const c = ctx.createDynamicsCompressor();
          c.threshold.value = -2;
          c.ratio.value = 20;
          c.attack.value = 0.002;
          mix.connect(c).connect(ctx.destination);
        });
    } catch {
      /* no sound on this computer: the film plays without */
    }
  }
  private plug(d: Deck) {
    // The files come from another address than the page: without this the mixer
    // gets silence. It has to be there before the file is.
    d.v.crossOrigin = "anonymous";
    if (!this.ctx || !this.mix) return;
    const gain = this.ctx.createGain();
    gain.gain.value = 0;
    this.ctx.createMediaElementSource(d.v).connect(gain).connect(this.mix);
    d.gain = gain;
  }
  private level(d: Deck, v: number) {
    if (Math.abs(d.loud - v) < 0.001) return;
    d.loud = v;
    // Over a few milliseconds, or every cut would click.
    if (d.gain) d.gain.gain.setTargetAtTime(v, this.ctx!.currentTime, 0.004);
    else d.v.volume = Math.min(1, v);
  }
  /** How loud these are at `t`. */
  private loudness(list: Voice[] | undefined, t: number): number {
    let sum = 0;
    for (const v of list ?? []) {
      const into = t - v.at;
      const left = v.at + v.outS - v.inS - t;
      if (into < -0.002 || left <= 0.002) continue;
      sum += v.volume * (v.fadeIn > 0.01 ? Math.min(1, Math.max(0, into) / v.fadeIn) : 1) * (v.fadeOut > 0.01 ? Math.min(1, left / v.fadeOut) : 1);
    }
    return sum;
  }

  // ── what it plays ────────────────────────────────────────────────────────

  set(e: Edit) {
    const nth = new Map<string, number>();
    let run = -1;
    let last: Part | null = null;
    this.parts = pictures(e).map((p) => {
      const id = p.clip?.id ?? "";
      const n = nth.get(id) ?? 0;
      nth.set(id, n + 1);
      if (!last?.clip || !p.clip || last.clip.path !== p.clip.path || Math.abs(last.outS - p.inS) > 1e-3) run++;
      return (last = { ...p, key: `${id}#${n}`, run });
    });
    this.film = filmLength(e);
    this.first = filmStart(e);
    this.end = extent(e);
    // Which sounds come out of the picture's own element.
    this.own.clear();
    const runs = new Map<number, { path: string; offset: number; a: number; b: number }>();
    for (const p of this.parts) {
      if (!p.clip || p.clip.still) continue;
      const r = runs.get(p.run);
      if (r) r.b = p.end;
      else runs.set(p.run, { path: p.clip.path, offset: p.start - p.inS, a: p.start, b: p.end });
    }
    const tunes = new Map<string, Tune>();
    for (const v of [...voices(e), ...afterwards(e)]) {
      const offset = v.at - v.inS;
      const end = v.at + v.outS - v.inS;
      const mine = [...runs].find(([, r]) => r.path === v.path && Math.abs(r.offset - offset) < 0.001 && v.at > r.a - 0.001 && end < r.b + 0.001);
      if (mine) {
        const had = this.own.get(mine[0]);
        if (had) had.push(v);
        else this.own.set(mine[0], [v]);
        continue;
      }
      const key = `${offset.toFixed(3)} ${v.path}`;
      const had = tunes.get(key);
      if (had) had.voices.push(v);
      else tunes.set(key, { key, path: v.path, offset, voices: [v] });
    }
    this.others = [...tunes.values()];
    for (const [key, d] of this.tunes) if (!tunes.has(key)) this.drop(key, d);
    if (this.t > Math.max(this.film, this.end)) this.setTime(this.film);
    if (this.rate) this.until = this.t < this.film - 1e-3 ? this.film : this.end;
    if (this.rate > 0 && this.t >= this.until - 1e-3) this.pause();
    this.sync();
  }
  private drop(key: string, d: Deck) {
    d.v.pause();
    d.v.removeAttribute("src");
    d.v.load();
    d.gain?.disconnect();
    this.tunes.delete(key);
  }

  private partAt(t: number): Part | null {
    const p = this.parts.find((x) => t < x.end - 1e-4);
    // At the very end its last picture stays; in the sound after it, black.
    return p ?? (Math.abs(t - this.film) < 1e-3 ? (this.parts.at(-1) ?? null) : null);
  }

  play(rate = 1) {
    if (!this.end) return;
    if (this.rate === rate) return;
    this.peek = null;
    if (rate > 0) {
      if (this.t >= this.end - 0.02 || Math.abs(this.t - this.film) < 0.02 || this.t < this.first) this.setTime(this.first);
      this.until = this.t < this.film - 1e-3 ? this.film : this.end;
    } else if (this.t <= 0.001) return;
    const was = this.rate;
    this.rate = rate;
    this.moved = performance.now();
    this.held = 0;
    this.lagging = false;
    const s = this.slotOf(this.partAt(this.t));
    this.starting = was || this.stepping ? null : { at: this.moved, from: s?.v.currentTime ?? 0 };
    void this.ctx?.resume().catch(() => {});
    this.say.playing(true, rate);
    this.sync();
    if (was) return;
    this.loop();
    // Animation frames stop while the window is hidden; the film goes on.
    clearInterval(this.hidden);
    this.hidden = setInterval(() => document.hidden && this.rate && this.tick(), 100);
  }
  /** J and L: each press goes faster; the other way starts again at once. */
  shuttle(way: 1 | -1) {
    const now = this.rate * way;
    const next = now > 0 ? (SPEEDS[SPEEDS.indexOf(now) + 1] ?? SPEEDS[SPEEDS.length - 1]) : 1;
    this.play(next * way);
  }

  pause() {
    if (!this.rate) return;
    this.rate = 0;
    cancelAnimationFrame(this.raf);
    clearInterval(this.hidden);
    this.raf = 0;
    this.starting = null;
    this.say.playing(false, 0);
    this.sync();
    // An open sound line keeps the computer from going to sleep.
    clearTimeout(this.quiet);
    this.quiet = setTimeout(() => !this.rate && void this.ctx?.suspend().catch(() => {}), 1500);
  }

  seek(t: number) {
    this.peek = null;
    this.setTime(Math.max(0, Math.min(t, Math.max(this.film, this.end))));
    this.moved = performance.now();
    if (this.rate > 0) this.until = this.t < this.film - 1e-3 ? this.film : this.end;
    this.sync(true);
  }

  /** Show one frame of a clip, wherever the film stands (null = the film). */
  look(at: { clip: Clip; at: number } | null) {
    this.peek = at;
    if (at && this.rate) this.pause();
    this.sync(true);
  }

  destroy() {
    this.dead = true;
    cancelAnimationFrame(this.raf);
    clearInterval(this.hidden);
    clearTimeout(this.quiet);
    this.pics.clear();
    for (const s of this.slots) {
      s.v.pause();
      s.v.removeAttribute("src");
      s.v.load();
    }
    for (const [key, d] of this.tunes) this.drop(key, d);
    void this.ctx?.close().catch(() => {});
  }

  // ── the clock ────────────────────────────────────────────────────────────

  private setTime(t: number) {
    if (t === this.t) return;
    this.t = t;
    this.say.time(t);
  }
  /** Too fast for the decoder, or backwards: one frame after another is looked
   *  up instead of played. */
  private get stepping() {
    return this.rate < 0 || this.rate > 2;
  }

  private loop() {
    this.raf = requestAnimationFrame(() => {
      if (!this.rate || this.dead) return;
      this.tick();
      if (this.rate) this.loop();
    });
  }

  private tick() {
    const now = performance.now();
    const dt = ((now - this.moved) / 1000) * this.rate;
    this.moved = now;
    if (this.waits(now)) {
      if (!this.held) {
        this.held = now;
        this.stats.waits++;
      }
      this.sync();
      return;
    }
    if (this.held) {
      this.stats.waited += now - this.held;
      this.held = 0;
      this.sync();
      return; // it goes on from here, not from when it began to wait
    }
    const t = this.t + dt;
    if (this.rate > 0 && t >= this.until - 1e-3) {
      this.setTime(this.until);
      return this.pause();
    }
    if (t <= 0) {
      this.setTime(0);
      return this.pause();
    }
    this.setTime(t);
    this.sync();
  }

  /** Is the picture that should be up now not there yet? */
  private waits(now: number): boolean {
    const p = this.partAt(this.t);
    if (!p?.clip || this.stepping) return false;
    // Its drive is unplugged: the film runs on without this picture.
    if (this.where(p.clip.path) === null) return false;
    if (p.clip.still) return !this.ready(p.clip);
    const s = this.slotOf(p);
    if (!s || s.want != null || s.v.seeking || s.v.readyState < 2) return true;
    if (s.v.ended) return false;
    if (this.starting) {
      // The clock starts when the picture does (some need a tenth of a second).
      if (s.v.currentTime === this.starting.from && now - this.starting.at < 600) return true;
      this.starting = null;
    }
    const behind = p.inS + (this.t - p.start) - s.v.currentTime;
    this.stats.worst = Math.max(this.stats.worst, Math.abs(behind));
    this.lagging = behind > (this.lagging ? 0.04 : 0.2 * this.rate);
    return this.lagging;
  }

  /** The photo's picture has arrived (or never will: the film goes on). */
  private ready(c: Clip): boolean {
    const src = this.url(c.path);
    return !!src && !!this.pics.get(src)?.complete;
  }
  private fetch(clips: Clip[]) {
    const want = new Map(clips.map((c) => [this.url(c.path), c]));
    want.delete("");
    for (const src of this.pics.keys()) if (!want.has(src)) this.pics.delete(src);
    for (const src of want.keys()) {
      if (this.pics.has(src)) continue;
      const pic = new Image();
      this.pics.set(src, pic);
      const there = () => !this.dead && this.pics.get(src) === pic && this.sync();
      pic.onload = pic.onerror = there;
      pic.src = src;
      if (pic.complete) queueMicrotask(there);
    }
    const key = clips.map((c) => c.id + this.url(c.path)).join();
    if (key !== this.near) {
      this.near = key;
      this.say.photos(clips);
    }
  }

  // ── putting the elements where they belong ───────────────────────────────

  private slotOf(p: Part | null): Slot | null {
    return (p?.clip && this.slots.find((s) => s.key === p.key)) || null;
  }

  private sync(jumped = false) {
    if (this.dead) return;
    if (this.peek) {
      const { clip, at } = this.peek;
      this.hush();
      if (clip.still) {
        this.slots.forEach((x) => this.rest(x));
        this.fetch([clip]);
        return this.reveal(null, clip);
      }
      const s = this.hold({ clip, key: `peek ${clip.path}`, inS: at }, new Set());
      this.slots.forEach((x) => this.rest(x));
      this.go(s, at);
      this.reveal(s, clip);
      return;
    }
    const now = this.partAt(this.t);
    const i = now ? this.parts.indexOf(now) : -1;
    const soon: Part[] = [];
    if (this.rate >= 0)
      for (let k = i + 1; k < this.parts.length && soon.length < 2; k++) {
        const p = this.parts[k];
        if (now && p.start - this.t > AHEAD_S) break;
        if (p.clip) soon.push(p);
      }
    this.fetch([...(now ? [now] : []), ...soon].flatMap((p) => (p.clip?.still ? [p.clip] : [])));
    const video = soon.filter((p) => !p.clip!.still);
    const wanted = new Set([...(now?.clip && !now.clip.still ? [now.key] : []), ...video.map((p) => p.key)]);

    let top: Slot | null = null;
    if (now?.clip && !now.clip.still) {
      top = this.hold({ clip: now.clip, key: now.key, inS: now.inS }, wanted, now);
      const at = Math.max(now.inS, Math.min(now.inS + (this.t - now.start), now.outS - 0.001));
      if (!this.rate || this.stepping) {
        this.rest(top);
        // Each frame is looked up when the one before it has arrived.
        if (jumped || Math.abs((top.want ?? top.v.currentTime) - at) > 0.004) this.go(top, at);
      } else {
        if (jumped) this.go(top, at);
        this.level(top, this.rate > 2 ? 0 : this.loudness(this.own.get(now.run), this.t));
        this.steer(top, at, true);
      }
    }
    for (const p of video) {
      // A cut nobody moved apart just plays on in the same element.
      if (now && p.run === now.run) continue;
      const s = this.hold({ clip: p.clip!, key: p.key, inS: p.inS }, wanted);
      const lead = Math.min(LEAD_S, p.inS);
      this.level(s, 0);
      if (this.rate > 0 && !this.stepping && this.t >= p.start - lead - 0.02 && !this.held) this.steer(s, p.inS + (this.t - p.start), false);
      else {
        this.rest(s);
        const at = p.inS - (this.rate > 0 ? lead : 0);
        if (Math.abs((s.want ?? s.v.currentTime) - at) > 0.004) this.go(s, at);
      }
    }
    for (const s of this.slots) if (!s.key || !wanted.has(s.key)) this.rest(s);
    this.reveal(top, now?.clip ?? null);
    this.sing(jumped);
  }

  private rest(d: Deck) {
    this.level(d, 0);
    if (!d.v.paused) d.v.pause();
    if (d.v.playbackRate !== 1) d.v.playbackRate = 1;
  }

  /** Keep a running element at `at`. `seen`: the clock waits for that one, so it
   *  is never moved for being late. */
  private steer(d: Deck, at: number, seen: boolean) {
    const v = d.v;
    if (v.readyState < 1) {
      d.want = Math.max(0, at);
      return;
    }
    const off = at - v.currentTime;
    if (d.want == null && !v.seeking && !v.ended && (seen ? off < -FAR_S : Math.abs(off) > FAR_S)) {
      this.stats.jumps++;
      this.go(d, Math.max(0, at));
    }
    if (v.paused && !v.ended && d.want == null) void v.play().catch(() => {});
    const most = d.loud > 0.001 ? 0.015 : 0.08;
    const rate = Math.abs(off) < 0.008 ? this.rate : this.rate * (1 + Math.max(-most, Math.min(most, off * 0.8)));
    // A hundredth faster is heard as nothing; stretching it would be.
    if (v.preservesPitch !== (this.rate !== 1)) v.preservesPitch = this.rate !== 1;
    if (Math.abs(v.playbackRate - rate) > 0.0015) v.playbackRate = rate;
  }

  /** The element holding this stretch, finding it one if it has none. */
  private hold(p: { clip: Clip; key: string; inS: number }, wanted: Set<string>, now?: Part): Slot {
    const src = this.url(p.clip.path);
    let s = this.slots.find((x) => x.key === p.key);
    if (!s && now) {
      // The stretch before it, going on.
      const before = this.parts[this.parts.indexOf(now) - 1];
      if (before?.run === now.run) s = this.slots.find((x) => x.key === before.key);
    }
    if (!s) {
      const free = this.slots.filter((x) => !x.key || !wanted.has(x.key));
      // Not the one on screen if another will do: it stays up until this one
      // has something to show.
      const rank = (x: Slot) => (x.src === src ? 0 : 2) + (this.slots.indexOf(x) === this.shown ? 1 : 0);
      s = [...free].sort((a, b) => rank(a) - rank(b) || a.used - b.used)[0] ?? this.slots[0];
    }
    s.key = p.key;
    s.clip = p.clip;
    s.path = p.clip.path;
    s.used = ++this.turn;
    if (s.src !== src) {
      s.src = src;
      s.lit = false;
      s.want = p.inS;
      if (src) s.v.src = src;
      else s.v.removeAttribute("src");
      s.v.load();
    }
    return s;
  }

  /** Go to `at` as soon as the file allows it. Only the newest wish counts, so
   *  a fast scrub never queues up. */
  private go(d: Deck, at: number) {
    d.want = at;
    this.apply(d);
  }
  private apply(d: Deck) {
    if (d.want == null || d.v.readyState < 1 || d.v.seeking) return;
    const at = d.want;
    d.want = null;
    if (Math.abs(d.v.currentTime - at) > 0.002) d.v.currentTime = at;
  }

  private reveal(s: Slot | null, clip: Clip | null) {
    const photo = !!clip?.still;
    const i = photo ? PHOTO : s ? this.slots.indexOf(s) : -1;
    // Keep the old picture up until the new one has any: no black flash. One
    // that is still seeking shows at once and catches up (a drone clip can need
    // a third of a second to reach a frame; the right clip shouldn't wait).
    // A clip whose drive is unplugged is black at once: there's nothing to wait
    // for, and the picture before it would look like it.
    const lost = !!clip && this.where(clip.path) === null;
    const blank = !lost && (photo ? !this.ready(clip) : !!s && !s.lit);
    this.due = blank ? s : null;
    if (blank && this.shown >= 0 && (photo ? clip.id !== this.shownClip?.id : i !== this.shown)) return;
    if (i === this.shown && clip === this.shownClip) return;
    this.shown = i;
    this.shownClip = clip;
    this.say.show(i, clip);
  }

  // ── the sounds with an element of their own ──────────────────────────────

  private hush() {
    for (const d of this.tunes.values()) this.rest(d);
  }
  private sing(jumped: boolean) {
    // Hold them while the picture is loading, or they run ahead.
    const still = !this.rate || this.stepping || !!this.starting || (!!this.held && performance.now() - this.held > 120);
    for (const q of this.others) {
      const near = q.voices.some((v) => this.t > v.at - 6 && this.t < v.at + v.outS - v.inS + 0.5);
      let d = this.tunes.get(q.key);
      if (!near) {
        // A long film can have hundreds: only those around the playhead load.
        if (d) this.drop(q.key, d);
        continue;
      }
      const src = this.url(q.path);
      if (!src) continue;
      if (!d) {
        d = { v: new Audio(), src: "", want: null, gain: null, loud: 0 };
        d.v.preload = "auto";
        this.plug(d);
        const mine = d;
        for (const what of ["loadedmetadata", "seeked"]) d.v.addEventListener(what, () => this.apply(mine));
        this.tunes.set(q.key, d);
      }
      if (d.src !== src) {
        d.src = src;
        d.v.src = src;
      }
      const at = this.t - q.offset;
      const on = q.voices.find((v) => this.t >= v.at - LEAD_S && this.t < v.at + v.outS - v.inS);
      if (still || !on) {
        this.rest(d);
        const to = Math.max(0, on ? at : (q.voices.find((v) => v.at > this.t)?.inS ?? 0) - LEAD_S);
        if ((jumped || !this.rate || !on) && Math.abs((d.want ?? d.v.currentTime) - to) > 0.02) this.go(d, to);
        continue;
      }
      if (at < 0) continue;
      if (jumped) this.go(d, at);
      this.level(d, this.rate > 2 ? 0 : this.loudness(q.voices, this.t));
      this.steer(d, at, false);
    }
  }
}
