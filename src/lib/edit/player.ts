// Plays the film: every clip, cover and song of an edit, as one thing.
//
// Four <video> elements take turns. The clip on the main line holds one, a
// cover over it another, and whatever comes next is loaded early and parked on
// its first frame, so a cut is a change of which element is visible and nothing
// has to load at that moment. The clip on the main line is the clock (its sound
// must not be touched while it runs); covers and songs are nudged to follow it.
//
// A photo needs no element: its picture is a file the page shows by itself, and
// while one is the clip on the main line, the computer's clock is the clock.
import { clipAt, filmLength, placeClips, placeCovers, placeSongs, type Clip, type Edit, type Placed, type Song } from "./model";

type Slot = {
  v: HTMLVideoElement;
  /** The clip or cover this element holds, and the file it has loaded. */
  id: string | null;
  src: string;
  /** Seek waiting for the file's header, or for the seek before it. */
  want: number | null;
  /** It has shown a frame of this file, so there is something to look at. */
  lit: boolean;
  used: number;
};

export type PlayerEvents = {
  time: (t: number) => void;
  playing: (on: boolean) => void;
  /** Which element to show and what it holds (-1 = nothing to show, PHOTO = the
   *  clip is a photo). */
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
/** Load the next clip this long before its cut. */
const AHEAD_S = 4;
/** Covers and songs may be this far off before they are moved. */
const DRIFT_S = 0.09;

export class Player {
  private slots: Slot[];
  private songs = new Map<string, HTMLAudioElement>();
  private clips: Placed<Clip>[] = [];
  private covers: Placed<Clip>[] = [];
  private tunes: Placed<Song>[] = [];
  private film = 0;
  private clipSound = 1;
  private t = 0;
  private on = false;
  private raf = 0;
  private turn = 0;
  private shown = -2;
  private shownClip: Clip | null = null;
  /** The element that should be on screen but has no picture yet. */
  private due: Slot | null = null;
  /** A frame shown instead of the film's: an edge being trimmed. */
  private peek: { clip: Clip; at: number } | null = null;
  private dead = false;
  /** performance.now() at which the clock last moved. */
  private moved = 0;
  /** Pictures of the photos coming up, by address. */
  private pics = new Map<string, HTMLImageElement>();
  private near = "";
  private hidden: ReturnType<typeof setInterval> | undefined;

  constructor(
    videos: HTMLVideoElement[],
    private url: (path: string) => string,
    private say: PlayerEvents,
  ) {
    this.slots = videos.map((v) => ({ v, id: null, src: "", want: null, lit: false, used: 0 }));
    this.slots.forEach((s, i) => {
      const v = s.v;
      v.preload = "auto";
      v.playsInline = true;
      v.addEventListener("loadedmetadata", () => {
        this.say.size(i, v.videoWidth, v.videoHeight);
        const path = this.pathOf(s);
        // Sound but no picture: the browser has no decoder for this one.
        if (path && !v.videoWidth) this.say.unplayable(path);
        if (path && Number.isFinite(v.duration) && v.duration > 0) this.say.length(path, v.duration);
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
        const path = this.pathOf(s);
        if (path && v.error && v.error.code !== MediaError.MEDIA_ERR_ABORTED) this.say.unplayable(path);
      });
      // Animation frames stop while the window is hidden; the film goes on.
      v.addEventListener("timeupdate", () => this.on && document.hidden && this.tick());
      v.addEventListener("ended", () => this.on && this.tick());
    });
  }

  get time() {
    return this.t;
  }
  get playing() {
    return this.on;
  }

  set(e: Edit) {
    this.clips = placeClips(e);
    this.covers = placeCovers(e);
    this.tunes = placeSongs(e);
    this.film = filmLength(e);
    this.clipSound = e.clipSound;
    for (const [id, a] of this.songs) {
      if (!this.tunes.some((s) => s.item.id === id)) {
        a.pause();
        a.removeAttribute("src");
        this.songs.delete(id);
      }
    }
    for (const s of this.tunes) {
      const src = this.url(s.item.path);
      let a = this.songs.get(s.item.id);
      if (!a) {
        a = new Audio();
        a.preload = "auto";
        this.songs.set(s.item.id, a);
      }
      if (a.dataset.src !== src) {
        a.dataset.src = src;
        a.src = src;
      }
    }
    if (this.t > this.film) this.setTime(this.film);
    if (this.on && this.t >= this.film - 1e-3) this.pause();
    this.sync();
  }

  play() {
    if (this.on || !this.clips.length) return;
    this.peek = null;
    if (this.t >= this.film - 0.02) this.setTime(0);
    this.on = true;
    this.moved = performance.now();
    this.say.playing(true);
    this.sync();
    this.loop();
    // A photo has no "timeupdate" to carry it while the window is hidden.
    clearInterval(this.hidden);
    this.hidden = setInterval(() => document.hidden && this.on && this.tick(), 250);
  }

  pause() {
    if (!this.on) return;
    this.on = false;
    cancelAnimationFrame(this.raf);
    clearInterval(this.hidden);
    this.raf = 0;
    this.say.playing(false);
    this.sync();
  }

  seek(t: number) {
    this.peek = null;
    this.setTime(Math.max(0, Math.min(t, this.film)));
    this.moved = performance.now();
    this.sync(true);
  }

  /** Show one frame of a clip, wherever the film stands (null = the film). */
  look(at: { clip: Clip; at: number } | null) {
    this.peek = at;
    if (at && this.on) this.pause();
    this.sync(true);
  }

  destroy() {
    this.dead = true;
    cancelAnimationFrame(this.raf);
    clearInterval(this.hidden);
    this.pics.clear();
    for (const s of this.slots) {
      s.v.pause();
      s.v.removeAttribute("src");
      s.v.load();
    }
    for (const a of this.songs.values()) {
      a.pause();
      a.removeAttribute("src");
    }
    this.songs.clear();
  }

  // ── the clock ────────────────────────────────────────────────────────────

  private setTime(t: number) {
    if (t === this.t) return;
    this.t = t;
    this.say.time(t);
  }

  private loop() {
    this.raf = requestAnimationFrame(() => {
      if (!this.on || this.dead) return;
      this.tick();
      if (this.on) this.loop();
    });
  }

  private tick() {
    const main = clipAt(this.clips, this.t);
    if (!main) return this.pause();
    if (main.item.still) return this.tickPhoto(main);
    const s = this.slots.find((x) => x.id === main.item.id);
    if (!s || s.want != null || s.v.seeking || s.v.readyState < 2) {
      this.sync();
      return;
    }
    const at = main.start + (s.v.currentTime - main.item.inS);
    // The file can end before the clip does (a header a few ms too long): its
    // last frame is the end of the clip.
    if (s.v.ended || at >= main.end - 0.003) {
      this.setTime(main.end);
      this.moved = performance.now();
      if (main.end >= this.film - 1e-3) return this.pause();
      this.sync();
      return;
    }
    if (at > this.t) {
      this.setTime(at);
      this.moved = performance.now();
    }
    this.sync();
  }

  private tickPhoto(main: Placed<Clip>) {
    const now = performance.now();
    const at = this.t + (now - this.moved) / 1000;
    this.moved = now;
    if (!this.ready(main.item)) return this.sync(); // the clock waits for it
    this.setTime(Math.min(at, main.end));
    if (at >= main.end - 0.003) {
      this.setTime(main.end);
      if (main.end >= this.film - 1e-3) return this.pause();
    }
    this.sync();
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

  private pathOf(s: Slot): string | null {
    const c = [...this.clips, ...this.covers].find((p) => p.item.id === s.id)?.item ?? (this.peek?.clip.id === s.id ? this.peek.clip : null);
    return c?.path ?? null;
  }

  private sync(jumped = false) {
    if (this.dead) return;
    if (this.peek) {
      const { clip, at } = this.peek;
      this.songs.forEach((a) => a.pause());
      if (clip.still) {
        this.slots.forEach((x) => x.v.pause());
        this.fetch([clip]);
        return this.reveal(null, clip);
      }
      const s = this.hold(clip, new Set([clip.id]));
      this.slots.forEach((x) => x.v.pause());
      this.move(s, at);
      this.reveal(s, clip);
      return;
    }
    const main = clipAt(this.clips, this.t);
    if (!main) {
      this.slots.forEach((x) => x.v.pause());
      this.songs.forEach((a) => a.pause());
      this.reveal(null, null);
      return;
    }
    const cover = this.covers.find((c) => this.t >= c.start - 1e-4 && this.t < Math.min(c.end, this.film) - 1e-4) ?? null;
    const i = this.clips.indexOf(main);
    const next = this.clips[i + 1] ?? null;
    const nextCover = this.covers.find((c) => c.start > this.t + 1e-4 && c !== cover) ?? null;
    const soon = [next && next.start - this.t < AHEAD_S ? next : null, nextCover && nextCover.start - this.t < AHEAD_S ? nextCover : null].filter(
      (p): p is Placed<Clip> => !!p,
    );
    const both = [main, ...(cover ? [cover] : [])];
    this.fetch([...both, ...soon].map((p) => p.item).filter((c) => c.still));
    const wanted = new Set([...both, ...soon].flatMap((p) => (p.item.still ? [] : [p.item.id])));

    const front = both.filter((p) => !p.item.still);
    for (const p of front) {
      const s = this.hold(p.item, wanted);
      const at = Math.min(p.item.inS + (this.t - p.start), Math.max(p.item.inS, p.item.outS - 0.001));
      const off = Math.abs((s.want ?? s.v.currentTime) - at);
      // While it runs, the main clip IS the time: never move it for a few ms.
      const far = !this.on ? off > 0.004 : p === main ? off > 0.3 : off > DRIFT_S;
      if (jumped || far) this.move(s, at);
      const vol = p.item.volume * this.clipSound;
      s.v.muted = vol < 0.001;
      if (Math.abs(s.v.volume - vol) > 0.004) s.v.volume = Math.max(0, Math.min(1, vol));
      if (this.on) {
        if (s.v.paused && !s.v.ended && s.want == null) void s.v.play().catch(() => {});
      } else if (!s.v.paused) s.v.pause();
    }
    for (const p of soon) {
      // A split nobody moved apart just plays on: the element goes over to the
      // second half at the cut (see hold) and nothing needs loading.
      if (p.item.still || (p === next && this.continues(main, next))) continue;
      const s = this.hold(p.item, wanted);
      if (!s.v.paused) s.v.pause();
      if (Math.abs((s.want ?? s.v.currentTime) - p.item.inS) > 0.004) this.move(s, p.item.inS);
    }
    for (const s of this.slots) if ((!s.id || !wanted.has(s.id)) && !s.v.paused) s.v.pause();

    const top = cover ?? main;
    this.reveal(this.slots.find((s) => s.id === top.item.id) ?? null, top.item);
    this.sing(main);
  }

  private continues(a: Placed<Clip>, b: Placed<Clip>) {
    return a.item.path === b.item.path && Math.abs(a.item.outS - b.item.inS) < 0.02;
  }

  /** The element holding this clip, finding it one if it has none. */
  private hold(clip: Clip, wanted: Set<string>): Slot {
    const src = this.url(clip.path);
    let s = this.slots.find((x) => x.id === clip.id);
    if (!s) {
      const i = this.clips.findIndex((p) => p.item.id === clip.id);
      const prev = i > 0 ? this.clips[i - 1] : null;
      if (prev && this.continues(prev, this.clips[i]) && Math.abs(this.t - this.clips[i].start) < 0.05) s = this.slots.find((x) => x.id === prev.item.id);
    }
    if (!s) {
      const free = this.slots.filter((x) => !x.id || !wanted.has(x.id));
      // Not the one on screen if another will do: it stays up until this one
      // has something to show.
      const rank = (x: Slot) => (x.src === src ? 0 : 2) + (this.slots.indexOf(x) === this.shown ? 1 : 0);
      s = [...free].sort((a, b) => rank(a) - rank(b) || a.used - b.used)[0] ?? this.slots[0];
    }
    s.id = clip.id;
    s.used = ++this.turn;
    if (s.src !== src) {
      s.src = src;
      s.lit = false;
      s.want = clip.inS;
      s.v.src = src;
      s.v.load();
    }
    return s;
  }

  /** Go to `at` as soon as the file allows it. Only the newest wish counts, so
   *  a fast scrub never queues up. */
  private move(s: Slot, at: number) {
    s.want = at;
    this.apply(s);
  }
  private apply(s: Slot) {
    if (s.want == null || s.v.readyState < 1 || s.v.seeking) return;
    const at = s.want;
    s.want = null;
    if (Math.abs(s.v.currentTime - at) > 0.002) s.v.currentTime = at;
    if (this.on && !this.peek) this.sync();
  }

  private reveal(s: Slot | null, clip: Clip | null) {
    const photo = !!clip?.still;
    const i = photo ? PHOTO : s ? this.slots.indexOf(s) : -1;
    // Keep the old picture up until the new one has any: no black flash. One
    // that is still seeking shows at once and catches up (a drone clip can need
    // a third of a second to reach a frame; the right clip shouldn't wait).
    const blank = photo ? !this.ready(clip) : !!s && !s.lit;
    this.due = blank ? s : null;
    if (blank && this.shown >= 0 && (photo ? clip.id !== this.shownClip?.id : i !== this.shown)) return;
    if (i === this.shown && clip === this.shownClip) return;
    this.shown = i;
    this.shownClip = clip;
    this.say.show(i, clip);
  }

  private sing(main: Placed<Clip>) {
    // Hold the song while the picture is loading, or it runs ahead.
    const s = this.slots.find((x) => x.id === main.item.id);
    const waiting = main.item.still ? !this.ready(main.item) : !s || s.v.readyState < 3 || s.want != null;
    for (const p of this.tunes) {
      const a = this.songs.get(p.item.id)!;
      const end = Math.min(p.end, this.film);
      const here = this.t >= p.start - 1e-3 && this.t < end - 1e-3;
      if (!this.on || !here || (waiting && performance.now() - this.moved > 250)) {
        if (!a.paused) a.pause();
        continue;
      }
      const at = p.item.inS + (this.t - p.start);
      const left = end - this.t;
      const fade = p.item.fadeOut > 0.01 ? Math.min(1, left / p.item.fadeOut) : 1;
      a.volume = Math.max(0, Math.min(1, p.item.volume * fade));
      if (Math.abs(a.currentTime - at) > DRIFT_S + 0.03) a.currentTime = at;
      if (a.paused) void a.play().catch(() => {});
    }
  }
}
