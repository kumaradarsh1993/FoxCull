// What the Develop panel is working on: one photo's settings, saving them, and the
// things that move settings between photos (copy, paste, same as previous, Auto
// for many). The picture itself is drawn by DevelopStage.svelte; the engine and its
// commands are described in docs/design/develop.md.
import { SvelteMap } from "svelte/reactivity";
import { api } from "./api";
import { saves } from "./saves.svelte";
import { largest, sameFrame, tidyFrame, turnedRatio, turnFrame, type Box } from "./frame";
import type { Develop, DevelopOpened, DevelopPicture, Frame, LookInfo, MediaItem } from "./types";

// ── the sliders ─────────────────────────────────────────────────────────────

export type SliderKey =
  | "exposure" | "contrast" | "highlights" | "shadows" | "whites" | "blacks"
  | "temp" | "tint" | "vibrance" | "saturation"
  | "clarity" | "dehaze" | "sharpen" | "noise" | "grain" | "vignette";

export interface SliderDef {
  key: SliderKey;
  label: string;
  min: number;
  max: number;
  /** One notch of the wheel or an arrow key; ten of them with Shift. */
  step: number;
  hint: string;
  /** Colours of the two ends, for the sliders that are about colour. */
  ends?: [string, string];
}

const s = (key: SliderKey, label: string, hint: string, o: Partial<SliderDef> = {}): SliderDef => ({ key, label, hint, min: -100, max: 100, step: 1, ...o });

export const LIGHT: SliderDef[] = [
  s("exposure", "Exposure", "The whole photo brighter or darker, in stops", { min: -5, max: 5, step: 0.05 }),
  s("contrast", "Contrast", "The difference between light and dark"),
  s("highlights", "Highlights", "Left brings back bright skies and white shirts"),
  s("shadows", "Shadows", "Right opens up the dark parts"),
  s("whites", "Whites", "Where pure white begins"),
  s("blacks", "Blacks", "Where pure black begins"),
];
export const COLOUR: SliderDef[] = [
  s("temp", "Temperature", "Left is cooler, right is warmer", { ends: ["#4f8fe0", "#e0a63c"] }),
  s("tint", "Tint", "Left is greener, right is pinker", { ends: ["#4fae62", "#c564b8"] }),
  s("vibrance", "Vibrance", "Strengthens pale colours first and leaves skin alone"),
  s("saturation", "Saturation", "Every colour stronger or weaker"),
];
export const DETAIL: SliderDef[] = [
  s("clarity", "Clarity", "Contrast in textures and edges"),
  s("dehaze", "Dehaze", "Cuts through mist, or adds some"),
  s("sharpen", "Sharpen", "Crisper edges. Look at 100 %", { min: 0 }),
  s("noise", "Noise", "Smooths the speckle of dark photos. Look at 100 %", { min: 0 }),
  s("grain", "Grain", "The texture of film", { min: 0 }),
  s("vignette", "Vignette", "Left darkens the corners, right lightens them"),
];
/** Turns a photo until its horizon is level. */
export const STRAIGHTEN: SliderDef = { key: "exposure", label: "Straighten", min: -15, max: 15, step: 0.1, hint: "Tilts the photo until the horizon is level" };
/** What Auto decides. */
const AUTO_KEYS = [...LIGHT, ...COLOUR].map((d) => d.key);
const ALL_KEYS = [...LIGHT, ...COLOUR, ...DETAIL].map((d) => d.key);

/** Without everything that does nothing; null when nothing is left. */
export function tidy(d: Develop | null | undefined): Develop | null {
  if (!d) return null;
  const out: Develop = {};
  for (const k of ALL_KEYS) if (d[k]) out[k] = d[k];
  if (d.look) {
    out.look = d.look;
    if (d.amount !== undefined && d.amount !== 1) out.amount = d.amount;
  }
  const frame = tidyFrame(d.frame);
  if (frame) out.frame = frame;
  if (!Object.keys(out).length) return null;
  if (d.auto) out.auto = true;
  return out;
}

export function same(a: Develop | null | undefined, b: Develop | null | undefined): boolean {
  const x = tidy(a) ?? {};
  const y = tidy(b) ?? {};
  return ALL_KEYS.every((k) => Math.abs((x[k] ?? 0) - (y[k] ?? 0)) < 1e-4) && (x.look ?? null) === (y.look ?? null) && Math.abs((x.amount ?? 1) - (y.amount ?? 1)) < 1e-4 && !!x.auto === !!y.auto && sameFrame(x.frame, y.frame);
}
/** Settings `d` in the frame `f`: a crop belongs to its photo, so it stays when
 *  settings move between photos. */
const inFrame = (d: Develop | null | undefined, f: Frame | undefined): Develop | null => tidy({ ...(d ?? {}), frame: f });

export const isPhoto = (i: MediaItem | null | undefined): i is MediaItem => !!i && (i.kind === "image" || i.kind === "raw");

/** Settings of some photos, to go back to. */
export type Snapshot = Record<string, Develop | null>;
export interface DevelopUndo {
  label: string;
  before: Snapshot;
  after: Snapshot;
}

/** A save follows the last change after this long, or at once on leaving the photo. */
const SAVE_MS = 450;

const photos = (n: number) => `${n} photo${n === 1 ? "" : "s"}`;
/** Errors come as a string from the backend. */
const words = (e: unknown) => String(e instanceof Error ? e.message : e);

interface Left {
  path: string;
  d: Develop | null;
}

class DevelopSession {
  /** The panel is showing. */
  open = $state(false);
  /** The photo it is about; null for a video or nothing. */
  item = $state.raw<MediaItem | null>(null);
  /** That photo's settings as they are on screen. */
  d = $state.raw<Develop>({});
  /** A look the pointer rests on: shown on the photo, not chosen. */
  hover = $state<string | null>(null);
  /** The photo as it came, while a key or button is held. */
  before = $state(false);
  /** What the engine says about the open photo. */
  info = $state.raw<DevelopOpened | null>(null);
  /** The photo can't be read. */
  failed = $state<string | null>(null);
  /** Why the last settings weren't saved; they are taken back then. */
  saveError = $derived(saves.trouble && !saves.trouble.trying && saves.trouble.what === "edits" ? saves.trouble.why : null);
  /** Auto is working on this photo. */
  thinking = $state(false);
  looks = $state.raw<LookInfo[]>([]);
  /** This photo in every look, in the order of `looks`. */
  strip = $state.raw<DevelopPicture[]>([]);
  /** Copied settings; with a crop only when that was asked for. */
  clip = $state.raw<Develop | null>(null);
  /** The crop box is on the photo, to be dragged. */
  cropping = $state(false);
  /** The photo worked on before this one, and how it was left: its folder may not
   *  be open any more, and `saved` only knows the open ones. */
  previous = $state.raw<Left | null>(null);

  /** Every photo of the open folder that has settings. */
  readonly saved = new SvelteMap<string, Develop>();

  /** The library's undo list and its note at the bottom of the window. */
  onundo: (e: DevelopUndo) => void = () => {};
  say: (message: string) => void = () => {};

  /** Settings at the last save: what an undo goes back to. */
  private base = $state.raw<Develop | null>(null);
  private label = "";
  /** The last photo that was open here, also when a video came after it. */
  private last: Left | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private held = false;
  /** Photos with a save on its way, and how many. */
  private saving = new Map<string, number>();
  /** Light and colour before Auto, to give back when it's switched off. */
  private beforeAuto = new Map<string, Develop>();
  private listening = false;
  private jobs = 0;

  path = $derived(this.item?.path ?? null);
  /** What the picture should show right now; null for the photo as it came. The
   *  frame stays for "before": the same picture, so that the light can be compared. */
  shown = $derived.by<Develop | null>(() => {
    if (this.before) return inFrame(null, this.d.frame);
    if (this.hover !== null) return { ...this.d, look: this.hover, amount: this.hover === this.d.look ? (this.d.amount ?? 1) : 1 };
    return tidy(this.d);
  });
  changed = $derived(tidy(this.d) !== null);
  autoOn = $derived(!!this.d.auto);
  /** Changed since the last save. */
  dirty = $derived(!same(this.d, this.base));

  /** Follow changes from Auto, undo and other windows. */
  start() {
    if (this.listening) return;
    this.listening = true;
    saves.on("develop", (to) => {
      for (const { path, value } of to) {
        const d = value as Develop | null;
        const had = this.saved.get(path) ?? null;
        this.remember(path, d);
        if (path !== this.path) continue;
        // Worked on since: what he sees stays, and is saved with the next change.
        if (same(this.d, had)) this.adopt(d);
        else this.base = tidy(d);
      }
    });
    api
      .onDevelopChanged((c) => {
        // A photo whose own save is still on its way: this is the news of the one
        // before it, and would put the older settings back.
        const news = c.paths.filter((p) => !this.saving.has(p));
        for (const p of news) this.remember(p, c.develop);
        const p = this.path;
        if (!p || !news.includes(p) || same(c.develop, this.base)) return;
        // Being worked on: what is on screen stays, and is saved over this.
        if (this.dirty) this.base = tidy(c.develop);
        else this.adopt(c.develop);
      })
      .catch(() => (this.listening = false));
    api.looksList().then((l) => (this.looks = l)).catch(() => {});
  }

  private remember(path: string, d: Develop | null) {
    const t = tidy(d);
    if (t) this.saved.set(path, t);
    else this.saved.delete(path);
    if (this.previous?.path === path) this.previous = { path, d: t };
    if (this.last?.path === path) this.last = { path, d: t };
  }
  private adopt(d: Develop | null) {
    clearTimeout(this.timer);
    this.base = tidy(d);
    this.d = this.base ?? {};
  }

  /** Which photos of a folder have settings: for the marks on the tiles. */
  async learn(paths: string[]) {
    this.start();
    const got = await api.developGet(paths).catch(() => null);
    if (!got) return;
    // (One whose save is still on its way is newer here than there.)
    const here = new Set(paths);
    for (const p of [...this.saved.keys()]) {
      if (p in got || p === this.path || this.saving.has(p)) continue;
      if (here.has(p)) this.remember(p, null);
      else this.saved.delete(p); // another folder's
    }
    for (const [p, d] of Object.entries(got)) if (!this.saving.has(p) && !same(this.saved.get(p), d)) this.remember(p, d);
    if (this.path && !this.dirty) this.adopt(got[this.path] ?? this.saved.get(this.path) ?? null);
  }

  /** Go to another photo. The one being left is saved first. */
  show(item: MediaItem | null) {
    const next = isPhoto(item) ? item : null;
    if (next?.path === this.item?.path) {
      if (next !== this.item) this.item = next;
      return;
    }
    this.save();
    if (next) {
      if (this.last && this.last.path !== next.path) this.previous = this.last;
      this.last = { path: next.path, d: this.saved.get(next.path) ?? null };
    }
    this.item = next;
    this.hover = null;
    this.before = false;
    this.info = null;
    this.failed = null;
    this.thinking = false;
    this.held = false;
    this.cropping = false;
    this.adopt(next ? (this.saved.get(next.path) ?? null) : null);
  }

  // ── changing this photo ───────────────────────────────────────────────────

  private change(d: Develop, label: string) {
    if (!this.item) return;
    // Another kind of change than the one still waiting: that one is its own
    // step for undo.
    if (this.label !== label) this.save();
    this.label = label;
    this.d = d;
    clearTimeout(this.timer);
    if (!this.held) this.timer = setTimeout(() => this.save(), SAVE_MS);
  }
  slide(def: SliderDef, value: number) {
    const v = Math.min(def.max, Math.max(def.min, Math.round(value / def.step) * def.step));
    const { auto, ...rest } = this.d;
    const keep = auto && !(AUTO_KEYS as string[]).includes(def.key);
    this.change({ ...rest, ...(keep ? { auto } : {}), [def.key]: Number(v.toFixed(2)) }, def.label);
  }
  setAmount(v: number) {
    this.change({ ...this.d, amount: Math.min(1, Math.max(0, v)) }, "Look strength");
  }
  /** Choosing the look that is on takes it off. */
  setLook(id: string | null) {
    this.hover = null;
    const look = id === this.d.look ? null : id;
    this.change({ ...this.d, look, amount: 1 }, look ? `Look: ${this.lookName(look)}` : "No look");
  }
  lookName = (id: string | null | undefined) => this.looks.find((l) => l.id === id)?.name ?? "";

  // ── the frame ─────────────────────────────────────────────────────────────

  /** Width over height of the open photo, after its quarter turns. */
  ratio = $derived(turnedRatio(this.info ? this.info.width / this.info.height : 1.5, this.d.frame));

  private setFrame(f: Frame, label: string) {
    this.change({ ...this.d, frame: tidyFrame(f) }, label);
  }
  turn(right: boolean) {
    const f = turnFrame({ ...this.d.frame, ratio: this.cropping ? this.shape : this.d.frame?.ratio }, right);
    this.shape = f.ratio ?? "free";
    this.setFrame(f, right ? "Turn right" : "Turn left");
  }
  straighten(v: number) {
    const angle = Math.round(Math.min(STRAIGHTEN.max, Math.max(STRAIGHTEN.min, v)) * 10) / 10;
    this.setFrame({ ...this.d.frame, angle }, "Straighten");
  }
  crop(box: Box) {
    this.setFrame({ ...this.d.frame, crop: box, ratio: this.shape }, "Crop");
  }
  /** The shape the box is held to. Kept here too: without a box there is nothing
   *  to save it with. */
  shape = $state("free");
  setShape(id: string) {
    this.shape = id;
    const angle = this.d.frame?.angle ?? 0;
    const box = largest(id, this.ratio, angle);
    this.setFrame({ ...this.d.frame, crop: box ?? this.d.frame?.crop ?? null, ratio: id }, "Crop");
  }
  startCrop(on = !this.cropping) {
    if (on && (!this.path || this.failed)) return;
    if (on) this.shape = this.d.frame?.ratio ?? "free";
    this.cropping = on;
    if (!on) this.save();
  }
  uncrop() {
    this.shape = "free";
    this.setFrame({}, "Whole photo");
  }

  /** A slider is being dragged: one drag is one step for undo, and one save. */
  hold() {
    this.held = true;
    clearTimeout(this.timer);
  }
  release() {
    if (!this.held) return;
    this.held = false;
    if (this.dirty) this.timer = setTimeout(() => this.save(), SAVE_MS);
  }
  reset() {
    if (!this.changed) return;
    this.change({}, "Reset");
    this.save();
  }

  /** Save now, if there is anything to save. */
  save() {
    clearTimeout(this.timer);
    const p = this.path;
    if (!p || !this.dirty) return;
    const before = this.base;
    const after = tidy(this.d);
    this.base = after;
    this.onundo({ label: this.label || "Develop", before: { [p]: before }, after: { [p]: after } });
    void this.write({ [p]: after });
  }

  /** Give photos these settings (null: none), without a step for undo. Settings
   *  that can't be saved are taken back (saves.svelte.ts). */
  async write(to: Snapshot): Promise<boolean> {
    this.start();
    const groups: { d: Develop | null; paths: string[]; was: (Develop | null)[] }[] = [];
    for (const [p, d] of Object.entries(to)) {
      const was = this.saved.get(p) ?? null;
      this.remember(p, d);
      const g = groups.find((g) => same(g.d, d));
      if (g) (g.paths.push(p), g.was.push(was));
      else groups.push({ d: tidy(d), paths: [p], was: [was] });
    }
    if (this.path && this.path in to && !same(to[this.path], this.d)) this.adopt(to[this.path]);
    const paths = Object.keys(to);
    for (const p of paths) this.saving.set(p, (this.saving.get(p) ?? 0) + 1);
    try {
      const done = groups.map((g) => saves.put("develop", g.paths, g.paths.map(() => g.d), g.was, (all) => api.developSet(all, g.d)));
      return (await Promise.all(done)).every(Boolean);
    } finally {
      for (const p of paths) {
        const n = (this.saving.get(p) ?? 1) - 1;
        if (n) this.saving.set(p, n);
        else this.saving.delete(p);
      }
    }
  }

  // ── several photos ────────────────────────────────────────────────────────

  private snapshot(paths: string[]): Snapshot {
    return Object.fromEntries(paths.map((p) => [p, this.saved.get(p) ?? null]));
  }
  private async apply(paths: string[], make: (p: string) => Develop | null, label: string, said?: string) {
    this.save();
    const before = this.snapshot(paths);
    const after: Snapshot = Object.fromEntries(paths.map((p) => [p, tidy(make(p))]));
    if (!paths.some((p) => !same(before[p], after[p]))) return;
    this.onundo({ label, before, after });
    if (said) this.say(said);
    await this.write(after);
  }

  copy(from: string | null = this.path, crop = false) {
    if (!from) return;
    this.save();
    const d = this.saved.get(from) ?? {};
    this.clip = inFrame(d, crop ? d.frame : undefined) ?? {};
    this.say(crop ? "Settings and crop copied" : tidy(this.clip) ? "Settings copied" : "Copied: this photo has no settings, so pasting resets");
  }
  paste(paths: string[]) {
    const clip = this.clip;
    if (!clip) return this.say("Copy the settings of a photo first");
    if (paths.length) void this.apply(paths, (p) => inFrame(clip, clip.frame ?? this.saved.get(p)?.frame), `Paste settings to ${photos(paths.length)}`, `Settings pasted to ${photos(paths.length)}`);
  }
  /** The settings of the photo worked on before this one. */
  asPrevious(paths: string[]) {
    this.save();
    if (!this.previous) return this.say("There is no photo before this one yet");
    const { d } = this.previous;
    if (paths.length) void this.apply(paths, (p) => inFrame(d, this.saved.get(p)?.frame), "Same as previous", "Same settings as the photo before");
  }
  /** The open photo's settings for all of `paths`. */
  spread(paths: string[]) {
    this.save();
    const d = tidy(this.d);
    void this.apply(paths, (p) => inFrame(d, this.saved.get(p)?.frame), `Same settings for ${photos(paths.length)}`, `${photos(paths.length)} now have this photo's settings`);
  }
  look(paths: string[], look: string | null, amount = 1) {
    void this.apply(paths, (p) => ({ ...(this.saved.get(p) ?? {}), look, amount }), look ? `Look: ${this.lookName(look)}` : "No look", look ? `${this.lookName(look)} on ${photos(paths.length)}` : `Look removed from ${photos(paths.length)}`);
  }
  resetMany(paths: string[]) {
    void this.apply(paths, () => null, `Reset ${photos(paths.length)}`, `${photos(paths.length)} back to how they came`);
  }

  // ── this photo in every look ──────────────────────────────────────────────

  private stripFor = "";
  private stripAsk = 0;
  /** Ask for the thumbnails again if the photo or anything but the look changed. */
  async makeStrip(edge: number) {
    const p = this.path;
    if (!p) return;
    const { look: _l, amount: _a, auto: _o, ...rest } = this.d;
    const key = JSON.stringify([p, edge, this.info?.raw ?? null, rest]);
    if (key === this.stripFor) return;
    const mine = ++this.stripAsk;
    try {
      const got = await api.lookStrip(p, edge, rest);
      if (mine !== this.stripAsk) return;
      this.stripFor = key;
      this.strip = got;
    } catch {
      // The photo itself says why. The looks must not go on showing the last one.
      if (mine !== this.stripAsk) return;
      this.stripFor = "";
      this.strip = [];
    }
  }

  // ── Auto ──────────────────────────────────────────────────────────────────

  /** Auto for the open photo; a second press takes it back. */
  async autoHere() {
    const p = this.path;
    if (!p || this.thinking) return;
    this.save();
    if (this.autoOn) {
      const { auto: _, ...d } = this.d;
      const old = this.beforeAuto.get(p);
      for (const k of AUTO_KEYS) d[k] = old?.[k] ?? 0;
      this.change(d, "Auto off");
      return this.save();
    }
    this.thinking = true;
    try {
      await this.autoMany([p], `auto-one:${p}`);
    } finally {
      if (this.path === p) this.thinking = false;
    }
  }

  /** Auto for many, as a job in the job centre: each photo is saved when it's ready. */
  async autoMany(paths: string[], job = `auto-many-${++this.jobs}`): Promise<void> {
    if (!paths.length) return;
    this.save();
    await saves.settled();
    try {
      const { changed, ...r } = await api.developAuto(paths, job);
      for (const c of changed) if (!c.before?.auto) this.beforeAuto.set(c.path, c.before ?? {});
      // As it is saved now: a photo may have been worked on since Auto was there.
      // Another drive may be open by now, which knows nothing of these.
      const root = saves.root().toLowerCase();
      const near = (p: string) => !root || p.toLowerCase().startsWith(root);
      const got = await api.developGet(paths.filter(near));
      for (const p of paths) {
        if (!near(p) || this.saving.has(p)) continue;
        this.remember(p, got[p] ?? null);
        if (p === this.path && !this.dirty && !same(got[p], this.base)) this.adopt(got[p] ?? null);
      }
      const moved = changed.filter((c) => !same(c.before, c.after));
      // Undo takes back what Auto did, not what was done after it.
      const back = moved.filter((c) => !near(c.path) || same(this.saved.get(c.path), c.after));
      if (back.length) {
        const pick = (which: "before" | "after"): Snapshot => Object.fromEntries(back.map((c) => [c.path, tidy(c[which])]));
        this.onundo({ label: `Auto for ${photos(back.length)}`, before: pick("before"), after: pick("after") });
      }
      if (r.failed.length) this.say(r.failed.length === 1 ? `Auto couldn't read ${name(r.failed[0].path)}: ${r.failed[0].reason}` : `Auto couldn't read ${r.failed.length} of ${paths.length} photos`);
      else if (!moved.length && !r.cancelled) this.say("Auto changed nothing: already as good as it can make it");
    } catch (e) {
      this.say(`Auto didn't work: ${words(e)}`);
    }
  }
}

export const name = (path: string) => path.split(/[\\/]/).pop() ?? path;

export const develop = new DevelopSession();
