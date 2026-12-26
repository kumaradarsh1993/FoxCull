// An edit, and everything that can be done to one. No Svelte and no Tauri in
// here: every change is a function `Edit -> Edit`, which is what makes undo a
// list of edits and lets scripts/check-edit-model.mjs run thousands of random
// sessions against the rules. The rules: docs/design/edit-tracks.md.
//
// Pictures and sounds lie on tracks, anywhere, never two on one spot of a track.
// The highest picture is seen, every sound is heard. A clip and the sound it was
// filmed with are two things with the same `link`.

import type { EditAdjustments } from "../types";

export type ShapeId = "original" | "portrait" | "post" | "square" | "wide";

export const SHAPES: Record<ShapeId, { label: string; hint: string; w: number; h: number }> = {
  original: { label: "Original", hint: "As filmed: nothing is cropped", w: 0, h: 0 },
  portrait: { label: "9:16", hint: "Reels, Stories, a phone held upright", w: 9, h: 16 },
  post: { label: "4:5", hint: "The tallest post in Instagram's feed", w: 4, h: 5 },
  square: { label: "1:1", hint: "Square", w: 1, h: 1 },
  wide: { label: "16:9", hint: "YouTube, a TV, a phone on its side", w: 16, h: 9 },
};

export const NEUTRAL: EditAdjustments = { brightness: 0, contrast: 1, saturation: 1, warmth: 0, sharpen: 0, splitTone: 0 };

/** A look: the numbers, and which preset they came from (null once a slider
 *  has been moved by hand). */
export type Look = { preset: string | null; amount: number; adj: EditAdjustments };
export const PLAIN: Look = { preset: null, amount: 1, adj: NEUTRAL };

/** What a clip and a sound have in common: a stretch of a file at a place. */
type Piece = {
  id: string;
  path: string;
  name: string;
  /** Where it starts in the film. */
  start: number;
  inS: number;
  outS: number;
  /** Length of the whole file. */
  duration: number;
  /** Things with the same one belong together. */
  link?: string;
};

export type Clip = Piece & {
  /** Where the crop sits: 0 left/top, 0.5 centre, 1 right/bottom. */
  cropX: number;
  cropY: number;
  zoom: number;
  look: Look;
  /** A photo. Its "file" is `STILL_FILE` seconds of the same picture and it sits
   *  in the middle of that, so both ends pull in and out like any clip's. */
  still?: boolean;
  /** A photo that zooms in slowly while it shows. */
  drift?: boolean;
};

export type Sound = Piece & {
  /** 0..1 */
  volume: number;
  /** Seconds. */
  fadeIn: number;
  fadeOut: number;
  /** Linked by hand this far from where its picture's own sound would be, and
   *  so in step there. */
  apart?: number;
};

export type Track<T> = {
  id: string;
  /** By start, never overlapping. */
  items: T[];
  /** Not seen, or not heard. */
  off?: boolean;
  /** The volume of everything on a sound track: 0..1. */
  gain?: number;
};

export type Edit = {
  /** V1 first: each lies over the one before. */
  video: Track<Clip>[];
  audio: Track<Sound>[];
  shape: ShapeId;
  /** The part to export, when marked. */
  markIn?: number;
  markOut?: number;
  /** Only on what `markedPart` gives: the film it is a part of. Its sound is read
   *  from there, or a fade would begin anew where the export does. Never saved. */
  part?: { of: Edit; a: number; b: number };
};
export type Kind = "video" | "audio";

export const STILL_FILE = 3600;
/** How long a photo shows when it comes in. */
export const STILL_S = 3;
/** Zoom gained per second by a photo that drifts. Counted in the "file's" time,
 *  so splitting one doesn't change what is seen. */
export const DRIFT = 0.02;
export const driftAt = (c: Clip, fileTime: number) => (c.still && c.drift ? Math.max(1, 1 + DRIFT * (fileTime - STILL_FILE / 2)) : 1);

/** Nothing gets shorter than this (a frame at 25 fps). */
export const MIN_S = 0.04;
/** Times are kept to the millionth, so two that are the same are equal to far
 *  less than this. */
const EPS = 5e-7;
const q = (n: number) => Math.round(n * 1e6) / 1e6;

let counter = 0;
export const newId = () => `${Date.now().toString(36)}-${(++counter).toString(36)}-${Math.random().toString(36).slice(2, 6)}`;

/** While a drag is shown again and again, what it cuts off keeps the ids it got
 *  the first time (else every move of the mouse would draw new clips). */
let steadyIds: Map<string, string> | null = null;
let steadyN = 0;
export function steady<T>(ids: Map<string, string>, run: () => T): T {
  steadyIds = ids;
  steadyN = 0;
  try {
    return run();
  } finally {
    steadyIds = null;
  }
}
function mint(from: string): string {
  if (!steadyIds) return newId();
  const k = `${from}/${steadyN++}`;
  const had = steadyIds.get(k) ?? newId();
  steadyIds.set(k, had);
  return had;
}

export const lengthOf = (c: { inS: number; outS: number }) => Math.max(0, c.outS - c.inS);
export const endOf = (c: { start: number; inS: number; outS: number }) => q(c.start + c.outS - c.inS);
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
/** The nearest frame of a film at `fps`. */
export const onFrame = (t: number, fps: number) => q(Math.round(t * fps) / fps);

export const isPlain = (l: Look) =>
  Math.abs(l.adj.brightness) < 0.001 &&
  Math.abs(l.adj.contrast - 1) < 0.001 &&
  Math.abs(l.adj.saturation - 1) < 0.001 &&
  Math.abs(l.adj.warmth) < 0.001 &&
  l.adj.sharpen < 0.001 &&
  l.adj.splitTone < 0.001;

export const sameLook = (a: Look, b: Look) =>
  a === b || (Object.keys(NEUTRAL) as (keyof EditAdjustments)[]).every((k) => Math.abs(a.adj[k] - b.adj[k]) < 1e-6);

export const newTrack = <T,>(items: T[] = []): Track<T> => ({ id: newId(), items });
/** A new film: two tracks for pictures, two for sounds. */
export const emptyEdit = (shape: ShapeId = "original"): Edit => ({ video: [newTrack(), newTrack()], audio: [newTrack(), newTrack()], shape });

// ── where things are ───────────────────────────────────────────────────────

export const clipsOf = (e: Edit): Clip[] => e.video.flatMap((t) => t.items);
export const soundsOf = (e: Edit): Sound[] => e.audio.flatMap((t) => t.items);
export const isEmpty = (e: Edit) => e.video.every((t) => !t.items.length) && e.audio.every((t) => !t.items.length);

export type Found = { kind: "video"; track: number; item: Clip } | { kind: "audio"; track: number; item: Sound };
export function everything(e: Edit): Found[] {
  return [
    ...e.video.flatMap((t, track) => t.items.map((item) => ({ kind: "video" as const, track, item }))),
    ...e.audio.flatMap((t, track) => t.items.map((item) => ({ kind: "audio" as const, track, item }))),
  ];
}
export const find = (e: Edit, id: string): Found | null => everything(e).find((f) => f.item.id === id) ?? null;
export const clipById = (e: Edit, id: string): Clip | null => clipsOf(e).find((c) => c.id === id) ?? null;

/** `ids` and everything linked to them. */
export function withLinked(e: Edit, ids: Iterable<string>): Set<string> {
  const out = new Set(ids);
  const all = everything(e);
  const links = new Set(all.filter((f) => f.item.link && out.has(f.item.id)).map((f) => f.item.link));
  for (const f of all) if (f.item.link && links.has(f.item.link)) out.add(f.item.id);
  return out;
}
export const isLinked = (e: Edit, id: string) => withLinked(e, [id]).size > 1;

/** Where the film ends: with its last picture. A film of sounds only is as long
 *  as they are. */
export function filmLength(e: Edit): number {
  const seen = Math.max(0, ...e.video.filter((t) => !t.off).flatMap((t) => t.items.slice(-1).map(endOf)));
  return seen || extent(e);
}
/** Where it starts: with its first picture, for the same reason. Pulling in the
 *  start of the first clip leaves nothing before it, and nobody wants a film that
 *  begins black. (A mark before it says that this one does.) */
export function filmStart(e: Edit): number {
  const first = Math.min(...e.video.filter((t) => !t.off && t.items.length).map((t) => t.items[0].start));
  return Number.isFinite(first) ? Math.min(first, e.markIn ?? first) : 0;
}
/** How far anything reaches, heard after the last picture or not. */
export const extent = (e: Edit) => Math.max(0, ...[...e.video, ...e.audio].flatMap((t) => (t.items as Piece[]).slice(-1).map(endOf)));

/** The picture seen at `t`. */
export function seenAt(e: Edit, t: number): Clip | null {
  for (let i = e.video.length - 1; i >= 0; i--) {
    if (e.video[i].off) continue;
    const c = e.video[i].items.find((x) => t >= x.start - EPS && t < endOf(x) - EPS);
    if (c) return c;
  }
  return null;
}
/** Every moment a picture starts or ends, for going from cut to cut. */
export function cuts(e: Edit): number[] {
  const items: Piece[] = clipsOf(e).length ? clipsOf(e) : soundsOf(e);
  return [...new Set([0, ...items.flatMap((c) => [c.start, endOf(c)])])].sort((a, b) => a - b);
}

export type Gap = { a: number; b: number };
/** The empty stretches of a track, up to its last thing. */
export function gapsOf(t: Track<Piece>): Gap[] {
  const out: Gap[] = [];
  let at = 0;
  for (const c of t.items) {
    if (c.start > at + EPS) out.push({ a: at, b: c.start });
    at = endOf(c);
  }
  return out;
}
export const gapAt = (e: Edit, kind: Kind, track: number, t: number): Gap | null => (e[kind][track] ? (gapsOf(e[kind][track]).find((g) => t > g.a && t < g.b) ?? null) : null);

// ── small tools ────────────────────────────────────────────────────────────

const byStart = <T extends Piece>(items: T[]) => [...items].sort((a, b) => a.start - b.start);
const withTracks = (e: Edit, video: number, audio: number): Edit =>
  e.video.length >= video && e.audio.length >= audio
    ? e
    : {
        ...e,
        video: [...e.video, ...Array.from({ length: Math.max(0, video - e.video.length) }, () => ({ id: mint("v"), items: [] as Clip[] }))],
        audio: [...e.audio, ...Array.from({ length: Math.max(0, audio - e.audio.length) }, () => ({ id: mint("a"), items: [] as Sound[] }))],
      };

function mapTracks(e: Edit, video: (items: Clip[], i: number) => Clip[], audio: (items: Sound[], i: number) => Sound[]): Edit {
  let hit = false;
  const over = <T,>(tracks: Track<T>[], fn: (items: T[], i: number) => T[]) =>
    tracks.map((t, i) => {
      const items = fn(t.items, i);
      if (items === t.items || (items.length === t.items.length && items.every((x, k) => x === t.items[k]))) return t;
      hit = true;
      return { ...t, items };
    });
  const next = { ...e, video: over(e.video, video), audio: over(e.audio, audio) };
  return hit ? next : e;
}
const mapItems = (e: Edit, clip: (c: Clip) => Clip, sound: (s: Sound) => Sound): Edit =>
  mapTracks(
    e,
    (items) => items.map(clip),
    (items) => items.map(sound),
  );
/** Each sound as none, one or several. */
const mapItemsOf = (e: Edit, sound: (s: Sound) => Sound[]): Edit =>
  mapTracks(
    e,
    (items) => items,
    (items) => items.flatMap(sound),
  );
const only = (e: Edit, keep: (id: string) => boolean): Edit =>
  mapTracks(
    e,
    (items) => items.filter((c) => keep(c.id)),
    (items) => items.filter((c) => keep(c.id)),
  );

/** The two halves of a piece cut at `t`. The first keeps its id. */
function halves<T extends Piece>(c: T, t: number): [T, T] {
  const at = q(c.inS + (t - c.start));
  const first = { ...c, outS: at };
  const second = { ...c, id: mint(c.id), start: q(t), inS: at };
  // The fades stay at the ends.
  if ("fadeOut" in c) {
    (first as unknown as Sound).fadeOut = 0;
    (second as unknown as Sound).fadeIn = 0;
  }
  return [first, second];
}
/** Cut in two at `t`, if `t` is in it. A sliver isn't worth a clip: only the
 *  longer half stays then. */
function parted<T extends Piece>(c: T, t: number): T[] {
  if (c.start >= t - EPS || endOf(c) <= t + EPS) return [c];
  const [a, b] = halves(c, t);
  const [left, right] = [lengthOf(a) >= MIN_S - EPS, lengthOf(b) >= MIN_S - EPS];
  return left && right ? [a, b] : left ? [a] : right ? [{ ...b, id: c.id }] : [c];
}
/** `items` with everything between `a` and `b` cut away. What is left of one and
 *  shorter than `least` goes too. */
function hole<T extends Piece>(items: T[], a: number, b: number, least = MIN_S): T[] {
  if (b - a < EPS) return items;
  return items.flatMap((c) => {
    const end = endOf(c);
    if (end <= a + EPS || c.start >= b - EPS) return [c];
    const out: T[] = [];
    if (c.start < a - EPS) out.push(halves(c, a)[0]);
    if (end > b + EPS) {
      const right = halves(c, b)[1];
      // Only the front was cut away: it is still the same clip.
      out.push(out.length ? right : { ...right, id: c.id });
    }
    return out.filter((x) => lengthOf(x) >= least - EPS);
  });
}

/** After a cut, what still overlaps stays linked; the rest gets links of its own. */
function regroup(e: Edit, links: Set<string>): Edit {
  if (!links.size) return e;
  const anew = new Map<string, string>();
  for (const link of links) {
    const mine = everything(e)
      .map((f) => f.item)
      .filter((c) => c.link === link)
      .sort((a, b) => a.start - b.start);
    let end = -Infinity;
    let now = link;
    for (const c of mine) {
      if (end !== -Infinity && c.start >= end - EPS) now = mint(link);
      if (now !== link) anew.set(c.id, now);
      end = Math.max(end, endOf(c));
    }
  }
  if (!anew.size) return e;
  const fix = <T extends Piece>(c: T): T => (anew.has(c.id) ? { ...c, link: anew.get(c.id) } : c);
  return mapItems(e, fix, fix);
}
/** A link that joins nothing is no link. */
function tidy(e: Edit): Edit {
  const n = new Map<string, number>();
  for (const f of everything(e)) if (f.item.link) n.set(f.item.link, (n.get(f.item.link) ?? 0) + 1);
  if (![...n.values()].includes(1)) return e;
  const fix = <T extends Piece>(c: T): T => {
    if (!c.link || n.get(c.link)! > 1) return c;
    const { link: _, ...rest } = c;
    return rest as T;
  };
  return mapItems(e, fix, fix);
}

const free = (items: Piece[], a: number, b: number) => items.every((c) => endOf(c) <= a + EPS || c.start >= b - EPS);
/** Put sounds where nothing is in their way: the track they ask for, else the
 *  next one free there that sounds the same, else a new one. */
function giveRoom(e: Edit, sounds: { item: Sound; track: number }[]): Edit {
  let next = e;
  for (const { item, track } of [...sounds].sort((a, b) => a.item.start - b.item.start)) {
    next = withTracks(next, 0, track + 1);
    const n = next.audio.length;
    const same = (t: Track<Sound>) => !!t.off === !!next.audio[track].off && (t.gain ?? 1) === (next.audio[track].gain ?? 1);
    let to = -1;
    for (let k = 0; k < n && to < 0; k++) {
      const i = (track + k) % n;
      if ((k === 0 || same(next.audio[i])) && free(next.audio[i].items, item.start, endOf(item))) to = i;
    }
    if (to < 0) {
      to = n;
      const { off, gain } = next.audio[track];
      next = withTracks(next, 0, n + 1);
      next = { ...next, audio: next.audio.map((t, i) => (i === n ? { ...t, ...(off ? { off } : {}), ...(gain != null ? { gain } : {}) } : t)) };
    }
    next = { ...next, audio: next.audio.map((t, i) => (i === to ? { ...t, items: byStart([...t.items, item]) } : t)) };
  }
  return next;
}
/** The picture a linked sound belongs to: its own file's, else the first. */
function pictureOf(e: Edit, s: Sound): Clip | null {
  if (!s.link) return null;
  const all = clipsOf(e).filter((c) => c.link === s.link);
  if (all.length < 2) return all[0] ?? null;
  const same = all.filter((c) => c.path === s.path);
  const from = same.length ? same : all;
  // Of several (one clip with another laid into its middle), the one it's nearest.
  const far = (c: Clip) => Math.abs(gapBetween(c, s));
  return from.reduce((a, b) => (far(b) < far(a) - EPS ? b : a));
}
const gapBetween = (c: Clip, s: Sound) => q(s.start - s.inS - (c.start - c.inS));

/** Shift things by `d`. What a sound has from before the film's first moment is
 *  cut off, and one that would lie on another looks for room. */
function shift(e: Edit, ids: Set<string>, d: number): Edit {
  if (!ids.size || Math.abs(d) < EPS) return e;
  const go = <T extends Piece>(c: T): T => {
    if (!ids.has(c.id)) return c;
    const start = q(c.start + d);
    return start < 0 ? { ...c, start: 0, inS: q(c.inS - start) } : { ...c, start };
  };
  const homeless: { item: Sound; track: number }[] = [];
  const next = mapTracks(
    e,
    (items) => byStart(items.map(go)),
    (items, track) => {
      const moved = items.map(go).filter((c) => c.outS - c.inS >= MIN_S - EPS);
      const stay = moved.filter((c) => !ids.has(c.id));
      const fits = moved.filter((c) => {
        if (!ids.has(c.id) || free(stay, c.start, endOf(c))) return true;
        homeless.push({ item: c, track });
        return false;
      });
      return byStart(fits);
    },
  );
  return tidy(homeless.length ? giveRoom(next, homeless) : next);
}

// ── making room, and closing up ────────────────────────────────────────────

/** The marks of the export stay with the footage they were put on. */
function marksGo(e: Edit, start: (t: number) => number, end: (t: number) => number): Edit {
  if (e.markIn == null && e.markOut == null) return e;
  const next = { ...e };
  if (next.markIn != null) next.markIn = q(start(next.markIn));
  if (next.markOut != null) next.markOut = q(end(next.markOut));
  // They were round a gap, and it's gone.
  if (next.markIn != null && next.markOut != null && next.markOut - next.markIn < MIN_S - EPS) {
    delete next.markIn;
    delete next.markOut;
  }
  return next;
}

/** Open `len` seconds at `at`. On the tracks in `on` a clip lying across it is
 *  cut there; on the others nothing is. Everything later moves on. `still`: tracks
 *  (by id) that don't take part. */
function open(e: Edit, at: number, len: number, on: Set<number>, still: Set<string> = new Set()): Edit {
  if (len < EPS) return e;
  const across = new Set<string>();
  const links = new Set<string>();
  e.video.forEach((t, i) => {
    if (!on.has(i)) return;
    for (const c of t.items) if (c.start < at - EPS && endOf(c) > at + EPS) (across.add(c.id), c.link && links.add(c.link));
  });
  let next = e;
  if (across.size) {
    const part = <T extends Piece>(items: T[]) => items.flatMap((c) => (across.has(c.id) || (c.link && links.has(c.link)) ? parted(c, at) : [c]));
    next = mapTracks(next, part, part);
  }
  // One sound under two clips of which only the later one moves: it parts where
  // that one begins.
  const partAt = new Map<string, number>();
  for (const link of new Set(soundsOf(next).flatMap((s) => (s.link ? [s.link] : [])))) {
    const own = clipsOf(next).filter((c) => c.link === link);
    const later = own.filter((c) => c.start >= at - EPS);
    if (later.length && later.length < own.length) (links.add(link), partAt.set(link, Math.min(...later.map((c) => c.start))));
  }
  if (partAt.size) next = mapTracks(next, (items) => items, (items) => items.flatMap((s) => (s.link && partAt.has(s.link) ? parted(s, partAt.get(s.link)!) : [s])));
  next = regroup(next, links);
  const ids = new Set<string>();
  next.video.forEach((t) => !still.has(t.id) && t.items.forEach((c) => c.start >= at - EPS && ids.add(c.id)));
  next.audio.forEach((t) =>
    t.items.forEach((s) => {
      const pic = pictureOf(next, s);
      if (pic ? ids.has(pic.id) : s.start >= at - EPS && !still.has(t.id)) ids.add(s.id);
    }),
  );
  return ids.size ? marksGo(shift(next, ids, len), (t) => (t >= at - EPS ? t + len : t), (t) => (t > at + EPS ? t + len : t)) : next;
}

/** Take out the `d` seconds that end at `b`. The tracks in `on` have nothing in
 *  them there; another comes along if nothing on it is in the way. `stayed`: the
 *  ones (ids) where something was. */
function close(e: Edit, b: number, d: number, on: Set<number>): { edit: Edit; stayed: string[] } {
  if (d < EPS) return { edit: e, stayed: [] };
  const ids = new Set<string>();
  const stayed: string[] = [];
  const block = (t: Track<Piece>, later: Piece[], must: boolean) => {
    if (!later.length) return;
    const first = Math.min(...later.map((c) => c.start));
    const before = t.items.filter((c) => !later.includes(c) && c.start < first).map(endOf);
    if (must || first - d >= Math.max(0, ...before) - EPS) later.forEach((c) => ids.add(c.id));
    else stayed.push(t.id);
  };
  e.video.forEach((t, i) => block(t, t.items.filter((c) => c.start >= b - EPS), on.has(i)));
  e.audio.forEach((t) => block(t, t.items.filter((s) => !pictureOf(e, s) && s.start >= b - EPS), false));
  // One sound under two clips with this time between them: it goes there too.
  const links = new Map<string, number>();
  for (const link of new Set(soundsOf(e).flatMap((s) => (s.link ? [s.link] : [])))) {
    const own = clipsOf(e).filter((c) => c.link === link);
    const later = own.filter((c) => ids.has(c.id));
    if (later.length && later.length < own.length) links.set(link, Math.min(...later.map((c) => c.start)));
  }
  let next = e;
  if (links.size) {
    next = mapTracks(
      e,
      (items) => items,
      (items) => items.flatMap((s) => (s.link && links.has(s.link) ? hole([s], b - d, b).flatMap((x) => parted(x, links.get(s.link!)!)) : [s])),
    );
    next = regroup(next, new Set(links.keys()));
  }
  for (const s of soundsOf(next)) {
    const pic = pictureOf(next, s);
    if (pic && ids.has(pic.id)) ids.add(s.id);
  }
  const back = (t: number) => (t > b - d ? Math.max(b - d, t - d) : t);
  return { edit: ids.size ? marksGo(shift(next, ids, -d), back, back) : next, stayed };
}

type Span = { track: number; a: number; b: number };
/** The stretches of time `ids` fill, longest on each moment, first to last. */
function spansOf(e: Edit, ids: Set<string>): Span[] {
  const spans = e.video.flatMap((t, track) => {
    const out: Span[] = [];
    for (const c of t.items) {
      if (!ids.has(c.id)) continue;
      const last = out[out.length - 1];
      if (last && c.start <= last.b + EPS) last.b = endOf(c);
      else out.push({ track, a: c.start, b: endOf(c) });
    }
    return out;
  });
  // With several tracks at once the longest one counts.
  const keep: Span[] = [];
  for (const s of spans.sort((x, y) => y.b - y.a - (x.b - x.a) || x.track - y.track)) if (keep.every((k) => s.b <= k.a + EPS || s.a >= k.b - EPS)) keep.push(s);
  return keep.sort((x, y) => x.a - y.a);
}

export type Changed = { edit: Edit; stayed: string[] };
/** The names of tracks: "V2". */
export function trackNames(e: Edit, ids: string[]): string[] {
  return ids.flatMap((id) => {
    const v = e.video.findIndex((t) => t.id === id);
    const a = e.audio.findIndex((t) => t.id === id);
    return v >= 0 ? [`V${v + 1}`] : a >= 0 ? [`A${a + 1}`] : [];
  });
}

export function remove(e: Edit, ids: Set<string>): Edit {
  return ids.size ? tidy(only(e, (id) => !ids.has(id))) : e;
}

/** Remove things and close the place they leave. */
export function removeAndClose(e: Edit, ids: Set<string>): Changed {
  const spans = spansOf(e, ids);
  let next = remove(e, ids);
  if (!spans.length) {
    // Sounds alone: only their own track closes, and only what isn't linked.
    e.audio.forEach((t, i) => {
      for (const s of [...t.items].reverse()) if (ids.has(s.id)) next = closeSounds(next, i, endOf(s), lengthOf(s));
    });
    return { edit: next, stayed: [] };
  }
  const stayed = new Set<string>();
  for (const s of spans.reverse()) {
    const r = close(next, s.b, s.b - s.a, new Set([s.track]));
    next = r.edit;
    r.stayed.forEach((id) => stayed.add(id));
  }
  return { edit: next, stayed: [...stayed] };
}
function closeSounds(e: Edit, track: number, b: number, d: number): Edit {
  const t = e.audio[track];
  const later = t.items.filter((s) => s.start >= b - EPS && !pictureOf(e, s));
  const stay = t.items.filter((s) => !later.includes(s));
  if (!later.every((s) => free(stay, s.start - d, endOf(s) - d))) return e;
  return shift(e, new Set(later.map((s) => s.id)), -d);
}

export function closeGap(e: Edit, kind: Kind, track: number, g: Gap): Changed {
  if (kind === "audio") return { edit: closeSounds(e, track, g.b, g.b - g.a), stayed: [] };
  return close(e, g.b, g.b - g.a, new Set([track]));
}
export function closeAllGaps(e: Edit, kind: Kind, track: number): Changed {
  let next = e;
  const stayed = new Set<string>();
  for (const g of gapsOf(e[kind][track]).reverse()) {
    const r = closeGap(next, kind, track, g);
    next = r.edit;
    r.stayed.forEach((id) => stayed.add(id));
  }
  return { edit: next, stayed: [...stayed] };
}
/** The stretches of the film where nothing is seen. */
export const blackIn = (e: Edit): Gap[] => pictures(e).flatMap((p) => (p.clip ? [] : [{ a: p.start, b: p.end }]));
export function closeBlack(e: Edit): Changed {
  let next = e;
  const stayed = new Set<string>();
  const on = new Set(e.video.flatMap((t, i) => (t.off ? [] : [i])));
  for (const g of blackIn(e).reverse()) {
    const r = close(next, g.b, g.b - g.a, on);
    next = r.edit;
    r.stayed.forEach((id) => stayed.add(id));
  }
  return { edit: next, stayed: [...stayed] };
}

// ── putting things down ────────────────────────────────────────────────────

/** Something on its way to a track. One past the last track makes a new one.
 *  `over`: a sound that covers what lies there, instead of looking for room. */
export type Put = { kind: "video"; track: number; item: Clip } | { kind: "audio"; track: number; item: Sound; over?: boolean };

/** What putting these down would cut away, to show it before it happens. */
export function covered(e: Edit, puts: Put[]): { kind: Kind; track: number; a: number; b: number; id: string }[] {
  const out: { kind: Kind; track: number; a: number; b: number; id: string }[] = [];
  const brings = new Set(puts.flatMap((p) => (p.kind === "audio" && p.item.link ? [p.item.link] : [])));
  const under = (kind: Kind, track: number, items: Piece[], a: number, b: number) => {
    for (const c of items) {
      const x = Math.max(a, c.start);
      const y = Math.min(b, endOf(c));
      if (y - x > EPS) out.push({ kind, track, a: x, b: y, id: c.id });
    }
  };
  for (const p of puts) {
    const items = e[p.kind][p.track]?.items ?? [];
    const [a, b] = [p.item.start, endOf(p.item)];
    if (p.kind === "video" || p.over) under(p.kind, p.track, items, a, b);
    if (p.kind !== "video" || !p.item.link || !brings.has(p.item.link)) continue;
    // Its sound takes the place of theirs.
    for (const c of items as Clip[]) {
      if (!c.link || endOf(c) <= a + EPS || c.start >= b - EPS) continue;
      const alone = clipsOf(e).filter((x) => x.link === c.link).length === 1;
      const whole = alone && a <= c.start + EPS && b >= endOf(c) - EPS;
      e.audio.forEach((t, i) => {
        const own = t.items.filter((s) => s.link === c.link);
        if (whole) under("audio", i, own, -Infinity, Infinity);
        else under("audio", i, own, Math.max(a, c.start), Math.min(b, endOf(c)));
      });
    }
  }
  return out;
}

export function putDown(e: Edit, things: Put[], aside = false, still: Set<string> = new Set()): Edit {
  if (!things.length) return e;
  const puts = things.map((p) => (p.item.start === q(p.item.start) ? p : ({ ...p, item: { ...p.item, start: q(p.item.start) } } as Put)));
  const top = (k: Kind) => Math.max(0, ...puts.flatMap((p) => (p.kind === k ? [p.track + 1] : [])));
  let next = withTracks(e, top("video"), top("audio"));
  const from = Math.min(...puts.map((p) => p.item.start));
  const to = Math.max(...puts.map((p) => endOf(p.item)));
  const pics = puts.filter((p): p is Put & { kind: "video" } => p.kind === "video");
  const heard = puts.filter((p): p is Put & { kind: "audio" } => p.kind === "audio");
  if (aside) {
    if (pics.length) next = open(next, from, to - from, new Set(pics.map((p) => p.track)), still);
    else {
      // Sounds alone: the later ones on their tracks that aren't linked move on.
      const on = new Set(heard.map((p) => p.track));
      const later = new Set(next.audio.flatMap((t, i) => (on.has(i) ? t.items.filter((s) => s.start >= from - EPS && !pictureOf(next, s)).map((s) => s.id) : [])));
      next = shift(next, later, to - from);
    }
  }
  const links = new Set<string>();
  const gone = covered(next, puts);
  for (const g of gone) {
    const c = find(next, g.id)?.item;
    if (c?.link) links.add(c.link);
  }
  // Two things never share a spot of a track, so the place says which one.
  const cut = <T extends Piece>(kind: Kind) => (items: T[], track: number) => gone.reduce((list, g) => (g.kind === kind && g.track === track ? hole(list, g.a, g.b) : list), items);
  next = mapTracks(next, cut<Clip>("video"), cut<Sound>("audio"));
  next = regroup(next, links);
  next = {
    ...next,
    video: next.video.map((t, i) => {
      const mine = pics.filter((p) => p.track === i);
      return mine.length ? { ...t, items: byStart([...t.items, ...mine.map((p) => p.item)]) } : t;
    }),
  };
  const over = heard.filter((p) => p.over && !aside);
  next = {
    ...next,
    audio: next.audio.map((t, i) => {
      const mine = over.filter((p) => p.track === i);
      return mine.length ? { ...t, items: byStart([...t.items, ...mine.map((p) => p.item)]) } : t;
    }),
  };
  return tidy(giveRoom(next, heard.filter((p) => !over.includes(p))));
}

/** A clip from the library with the sound it was filmed with. */
export type Take = { clip: Clip; sound: Sound | null };
/** Takes one after another from `t` on video track `track`, as things to put down. */
export function inARow(takes: Take[], t: number, track: number): Put[] {
  const out: Put[] = [];
  let at = q(Math.max(0, t));
  for (const { clip, sound } of takes) {
    const link = sound ? newId() : undefined;
    const bare = { ...clip, inS: q(clip.inS), outS: q(clip.outS) };
    delete bare.link;
    out.push({ kind: "video", track, item: { ...bare, start: at, ...(link ? { link } : {}) } });
    if (sound) out.push({ kind: "audio", track, item: { ...sound, inS: q(sound.inS), outS: q(sound.outS), start: q(at + q(sound.inS) - bare.inS), link } });
    at = q(at + lengthOf(bare));
  }
  return out;
}
/** Clips and songs from outside: the clips in a row, the songs in a row beside them. */
export function broughtIn(takes: Take[], songs: Sound[], clip: { t: number; track: number }, song: { t: number; track: number }): Put[] {
  const out = inARow(takes, clip.t, clip.track);
  let from = q(Math.max(0, song.t));
  for (const s of songs) {
    const item = { ...s, start: from };
    from = endOf(item);
    out.push({ kind: "audio", track: song.track, item });
  }
  return out;
}
/** Put them down: what the drop does and what is drawn before it. With clips among
 *  them (`aside`), those make the room; a three-minute song would push the film three
 *  minutes on. */
export function land(e: Edit, puts: Put[], aside = false): Edit {
  const songs = puts.filter((p) => p.kind === "audio" && !p.item.link);
  if (!songs.length || songs.length === puts.length) return putDown(e, puts, aside);
  return putDown(putDown(e, puts.filter((p) => !songs.includes(p)), aside), songs);
}
/** Where a clip added "at the end" goes. */
export const endOfTrack = (e: Edit, track = 0) => {
  const last = e.video[track]?.items.at(-1);
  return last ? endOf(last) : 0;
};
/** Where clips go that come without a place: behind the last picture, on its
 *  track. On V1 they could land under what lies above, unseen but heard. */
export function atTheEnd(e: Edit): { t: number; track: number } {
  let best = { t: 0, track: 0 };
  e.video.forEach((v, track) => {
    const t = endOfTrack(e, track);
    if (!v.off && t > best.t + EPS) best = { t, track };
  });
  return best;
}

export type Move = {
  /** Seconds, and tracks up (video) or down (audio), for the kind held. */
  dt: number;
  tracks: number;
  held: string;
  /** The rest makes room (Ctrl). */
  aside?: boolean;
};
export type Moving = { edit: Edit; rest: Edit; puts: Put[]; dt: number; tracks: number; at: number; stayed: string[]; aside: boolean };

/** Where a move would put things, without doing it. */
export function moving(e: Edit, ids: Set<string>, how: Move): Moving | null {
  const all = everything(e).filter((f) => ids.has(f.item.id));
  const held = all.find((f) => f.item.id === how.held) ?? all[0];
  if (!held) return null;
  const kind = held.kind;
  const same = all.filter((f) => f.kind === kind).map((f) => f.track);
  const dt = q(Math.max(how.dt, -Math.min(...all.map((f) => f.item.start))));
  // At most one track past the last.
  const tracks = clamp(Math.round(how.tracks), -Math.min(...same), e[kind].length - Math.max(...same));
  const rest = only(e, (id) => !ids.has(id));
  const pics = new Map(all.flatMap((f) => (f.kind === "video" ? [[f.item.id, f]] : [])));
  const puts = all.map((f): Put => {
    const start = q(f.item.start + dt);
    if (f.kind === "video") return { kind: "video", track: f.track + (kind === "video" ? tracks : 0), item: { ...f.item, start } };
    const pic = pictureOf(e, f.item);
    const with_ = pic && pics.get(pic.id);
    const item = { ...f.item, start };
    if (kind === "audio") return { kind: "audio", track: f.track + tracks, item, over: true };
    return with_ ? { kind: "audio", track: tracks ? with_.track + tracks : f.track, item } : { kind: "audio", track: f.track, item, over: true };
  });
  return { edit: e, rest, puts, dt, tracks, at: Math.min(...puts.map((p) => p.item.start)), stayed: [], aside: !!how.aside };
}

export function finishMove(m: Moving): Edit {
  if (!m.aside) {
    if (Math.abs(m.dt) < EPS && !m.tracks) return m.edit;
    return putDown(m.rest, m.puts);
  }
  // Along the same track the old place closes first, and the new one is counted
  // from there.
  const ids = new Set(m.puts.map((p) => p.item.id));
  let rest = m.rest;
  let by = 0;
  const still = new Set<string>();
  if (!m.tracks) {
    const spans = spansOf(m.edit, ids);
    for (const s of spans.reverse()) {
      const r = close(rest, s.b, s.b - s.a, new Set([s.track]));
      rest = r.edit;
      r.stayed.forEach((id) => still.add(id));
      const at = m.at - by;
      if (at >= s.b - EPS) by += s.b - s.a;
      else if (at > s.a) by += at - s.a;
    }
    // Where something lands there has to be room, or it would cover what's there.
    for (const p of m.puts) if (p.kind === "video") still.delete(rest.video[p.track]?.id ?? "");
  }
  return putDown(rest, m.puts.map((p) => ({ ...p, item: { ...p.item, start: q(p.item.start - by) } }) as Put), true, still);
}
export function move(e: Edit, ids: Set<string>, how: Move): Edit {
  const m = moving(e, ids, how);
  return m ? finishMove(m) : e;
}

// ── trimming, slipping, cutting ────────────────────────────────────────────

export type Edge = "in" | "out";
/** What an edge ran into. */
export type Stop = "footage" | "clip" | "start" | "short";
export type Trimmed = Changed & { by: number; stop: Stop | null };

/** The things whose `edge` moves when this one's does. */
export function edgeMates(e: Edit, id: string, edge: Edge, alone = false): Found[] {
  const me = find(e, id);
  if (!me) return [];
  if (alone) return [me];
  const at = (c: Piece) => (edge === "in" ? c.start : endOf(c));
  const mine = withLinked(e, [id]);
  return everything(e).filter((f) => f.item.id === id || (mine.has(f.item.id) && Math.abs(at(f.item) - at(me.item)) < 0.0005));
}

/** Move an edge by `by` seconds (later = more). `aside`: everything after it
 *  moves along, so it leaves no gap and nothing is in its way. */
export function trim(e: Edit, id: string, edge: Edge, by: number, o: { alone?: boolean; aside?: boolean } = {}): Trimmed {
  const mates = edgeMates(e, id, edge, o.alone);
  if (!mates.length) return { edit: e, stayed: [], by: 0, stop: null };
  let lo = -Infinity;
  let hi = Infinity;
  let low: Stop = "footage";
  let high: Stop = "footage";
  const least = (v: number, why: Stop) => v > lo + EPS && ((lo = v), (low = why));
  const most = (v: number, why: Stop) => v < hi - EPS && ((hi = v), (high = why));
  for (const f of mates) {
    const c = f.item;
    const items = e[f.kind][f.track].items as Piece[];
    const i = items.findIndex((x) => x.id === c.id);
    if (edge === "in") {
      least(-c.inS, "footage");
      most(Math.max(0, lengthOf(c) - MIN_S), "short");
      if (!o.aside) i > 0 ? least(endOf(items[i - 1]) - c.start, "clip") : least(-c.start, "start");
    } else {
      least(Math.min(0, MIN_S - lengthOf(c)), "short");
      most(Math.max(0, c.duration - c.outS), "footage");
      if (!o.aside && items[i + 1]) most(items[i + 1].start - endOf(c), "clip");
    }
  }
  const d = q(clamp(by, lo, Math.max(lo, hi)));
  const stop = by < lo - EPS ? low : by > hi + EPS ? high : null;
  if (Math.abs(d) < EPS) return { edit: e, stayed: [], by: 0, stop };
  const ids = new Set(mates.map((f) => f.item.id));
  const cut = <T extends Piece>(c: T): T =>
    !ids.has(c.id) ? c : edge === "in" ? { ...c, start: Math.max(0, q(c.start + d)), inS: Math.max(0, q(c.inS + d)) } : { ...c, outS: Math.min(c.duration, q(c.outS + d)) };
  const pic = mates.find((f) => f.kind === "video") ?? null;
  if (!o.aside || !pic) {
    if (o.aside) {
      // A sound alone: its track isn't the film, so only it changes.
      return trim(e, id, edge, by, { ...o, aside: false });
    }
    return { edit: mapItems(e, cut, cut), stayed: [], by: d, stop };
  }
  const on = new Set([pic.track]);
  const { start } = pic.item;
  const end = endOf(pic.item);
  /** Sounds that grew into something look for room. */
  const settle = (x: Edit) => {
    const lost: { item: Sound; track: number }[] = [];
    const next = mapTracks(
      x,
      (items) => items,
      (items, track) =>
        items.filter((s) => {
          if (!ids.has(s.id) || free(items.filter((o) => o !== s), s.start, endOf(s))) return true;
          lost.push({ item: s, track });
          return false;
        }),
    );
    return lost.length ? giveRoom(next, lost) : next;
  };
  if (edge === "out") {
    if (d > 0) return { edit: settle(mapItems(open(e, end, d, on), cut, cut)), stayed: [], by: d, stop };
    return { ...close(mapItems(e, cut, cut), end, -d, on), by: d, stop };
  }
  if (d > 0) return { ...close(mapItems(e, cut, cut), q(start + d), d, on), by: d, stop };
  return { edit: settle(mapItems(open(e, start, -d, on), cut, cut)), stayed: [], by: d, stop };
}

/** Show other footage at the same place, as long as before. `by` = how much
 *  later in the file. */
export function slip(e: Edit, ids: Set<string>, by: number): { edit: Edit; by: number; stop: Stop | null } {
  const all = everything(e)
    .filter((f) => ids.has(f.item.id) && !(f.item as Clip).still)
    .map((f) => f.item);
  if (!all.length) return { edit: e, by: 0, stop: null };
  const lo = Math.max(...all.map((c) => -c.inS));
  const hi = Math.min(...all.map((c) => c.duration - c.outS));
  const d = q(clamp(by, Math.min(0, lo), Math.max(0, hi)));
  const stop = by < lo - EPS || by > hi + EPS ? "footage" : null;
  if (Math.abs(d) < EPS) return { edit: e, by: 0, stop };
  const go = new Set(all.map((c) => c.id));
  const fix = <T extends Piece>(c: T): T => (go.has(c.id) ? { ...c, inS: Math.max(0, q(c.inS + d)), outS: Math.min(c.duration, q(c.outS + d)) } : c);
  // A song can't be out of step with a photo.
  const song = (s: Sound): Sound => (go.has(s.id) && s.apart != null && pictureOf(e, s)?.still ? { ...fix(s), apart: q(s.apart - d) } : fix(s));
  return { edit: mapItems(e, fix, song), by: d, stop };
}

const across = (c: Piece, t: number) => t > c.start + MIN_S - EPS && t < endOf(c) - MIN_S + EPS;
/** What a key works on at `t`: what is selected there, else the picture you see
 *  (with its sound), else the sounds. */
export function under(e: Edit, t: number, sel: Set<string>): Set<string> {
  const there = everything(e).filter((f) => across(f.item, t));
  const picked = there.filter((f) => sel.has(f.item.id));
  if (picked.length) return new Set(picked.map((f) => f.item.id));
  const seen = seenAt(e, t);
  if (seen) return across(seen, t) ? withLinked(e, [seen.id]) : new Set();
  return new Set(there.filter((f) => f.kind === "audio").map((f) => f.item.id));
}
export const allAt = (e: Edit, t: number): Set<string> => new Set(everything(e).filter((f) => across(f.item, t)).map((f) => f.item.id));

/** Cut these at `t`. */
export function cutAt(e: Edit, t: number, ids: Set<string>): Edit {
  const links = new Set<string>();
  const part = <T extends Piece>(items: T[]) =>
    items.flatMap((c) => {
      if (!ids.has(c.id) || !across(c, t)) return [c];
      if (c.link) links.add(c.link);
      return halves(c, t);
    });
  const next = mapTracks(e, part, part);
  return next === e ? e : tidy(regroup(next, links));
}

/** Q and W: cut away from the start of the clip to `t`, or from `t` to its end,
 *  and close up. `t` = where the playhead belongs then. */
export function cutAway(e: Edit, t: number, sel: Set<string>, edge: Edge): (Changed & { t: number }) | null {
  const ids = under(e, t, sel);
  const f = everything(e).find((x) => ids.has(x.item.id));
  if (!f) return null;
  const by = edge === "in" ? t - f.item.start : t - endOf(f.item);
  const alone = !withLinked(e, [f.item.id]).size || ![...withLinked(e, [f.item.id])].every((id) => ids.has(id));
  const r = trim(e, f.item.id, edge, by, { alone, aside: f.kind === "video" });
  return { ...r, t: edge === "in" && f.kind === "video" ? f.item.start : t };
}

// ── picture and sound ──────────────────────────────────────────────────────

/** Is any of these linked to something? Then Ctrl+L parts them. */
export const anyLinked = (e: Edit, ids: Set<string>) => everything(e).some((f) => ids.has(f.item.id) && f.item.link);
export function unlink(e: Edit, ids: Set<string>): Edit {
  const all = withLinked(e, ids);
  const fix = <T extends Piece>(c: T): T => {
    if (!c.link || !all.has(c.id)) return c;
    const { link: _, apart: __, ...rest } = c as T & { apart?: number };
    return rest as unknown as T;
  };
  return mapItems(e, fix, fix);
}
export function link(e: Edit, ids: Set<string>): Edit {
  const all = everything(e).filter((f) => ids.has(f.item.id));
  const pics = all.flatMap((f) => (f.kind === "video" ? [f.item] : []));
  const heard = all.flatMap((f) => (f.kind === "audio" ? [f.item] : []));
  const pairs = new Map<string, { link: string; apart?: number }>();
  const join = (c: Clip, s: Sound) => {
    const l = newId();
    const apart = gapBetween(c, s);
    pairs.set(c.id, { link: l });
    pairs.set(s.id, { link: l, apart: Math.abs(apart) < EPS ? undefined : apart });
  };
  if (pics.length === 1 && heard.length === 1) join(pics[0], heard[0]);
  else
    for (const c of pics) {
      const mine = heard.filter((s) => s.path === c.path && !pairs.has(s.id)).sort((a, b) => Math.abs(gapBetween(c, a)) - Math.abs(gapBetween(c, b)) || Math.abs(a.start - c.start) - Math.abs(b.start - c.start));
      if (mine.length) join(c, mine[0]);
    }
  if (!pairs.size) return e;
  const fix = <T extends Piece>(c: T): T => {
    const p = pairs.get(c.id);
    if (!p) return c;
    const next = { ...c, link: p.link } as T & { apart?: number };
    if (p.apart == null) delete next.apart;
    else next.apart = p.apart;
    return next;
  };
  return tidy(mapItems(e, fix, fix));
}

/** How far a sound has slipped from its picture (+ = it comes too late). */
export function slipped(e: Edit, s: Sound): number {
  const c = pictureOf(e, s);
  // Of another file and never told what is right: it can't be wrong.
  if (!c || (c.path !== s.path && s.apart == null)) return 0;
  const d = q(gapBetween(c, s) - (s.apart ?? 0));
  return Math.abs(d) < 0.0005 ? 0 : d;
}
/** Every slipped sound and by how much, by the ids of both. */
export function slips(e: Edit): Map<string, { by: number; sound: string }> {
  const out = new Map<string, { by: number; sound: string }>();
  for (const s of soundsOf(e)) {
    const by = s.link ? slipped(e, s) : 0;
    if (!by) continue;
    out.set(s.id, { by, sound: s.id });
    const c = pictureOf(e, s)!;
    if (!out.has(c.id)) out.set(c.id, { by: -by, sound: s.id });
  }
  return out;
}
/** Put a slipped sound back in step. */
export function inStep(e: Edit, id: string): Edit {
  const f = find(e, id);
  if (f?.kind !== "audio") return e;
  const by = slipped(e, f.item);
  if (!by) return e;
  let item = { ...f.item, start: q(f.item.start - by) };
  // What would lie before the film begins is cut off.
  if (item.start < 0) item = { ...item, inS: q(item.inS - item.start), start: 0 };
  if (lengthOf(item) < MIN_S) return e;
  return giveRoom(only(e, (x) => x !== id), [{ item, track: f.track }]);
}

/** The sound a clip was filmed with, for one that has none any more. */
export function bringSound(e: Edit, id: string): Edit {
  const f = find(e, id);
  if (f?.kind !== "video" || f.item.still) return e;
  const l = f.item.link ?? newId();
  const { path, name, start, inS, outS, duration } = f.item;
  const next = mapItems(e, (c) => (c.id === id && !c.link ? { ...c, link: l } : c), (s) => s);
  return giveRoom(next, [{ item: { id: newId(), path, name, start, inS, outS, duration, volume: 1, fadeIn: 0, fadeOut: 0, link: l }, track: f.track }]);
}
/** The clip turned out to have been filmed without sound. */
export function dropSilent(e: Edit, path: string): Edit {
  const pics = new Set(clipsOf(e).filter((c) => c.path === path).map((c) => c.link));
  const next = only(e, (id) => {
    const s = soundsOf(e).find((x) => x.id === id);
    return !(s && s.path === path && (!s.link || pics.has(s.link)));
  });
  return next === e ? e : tidy(next);
}

// ── copy and paste ─────────────────────────────────────────────────────────

/** Things lifted out of a film with everything done to them: cuts, framing,
 *  look, volume. Starts count from the first of them, tracks from the lowest. */
export type Pieces = { items: Put[] };
export function copyOf(e: Edit, ids: Set<string>): Pieces | null {
  const all = everything(e).filter((f) => ids.has(f.item.id));
  if (!all.length) return null;
  const from = Math.min(...all.map((f) => f.item.start));
  const low = { video: Math.min(...all.filter((f) => f.kind === "video").map((f) => f.track)), audio: Math.min(...all.filter((f) => f.kind === "audio").map((f) => f.track)) };
  return { items: all.map((f) => ({ kind: f.kind, track: f.track - low[f.kind], item: { ...f.item, start: q(f.item.start - from) } }) as Put) };
}
export const piecesLength = (p: Pieces) => Math.max(0, ...p.items.map((x) => endOf(x.item)));
/** Put copied things into the film from `t`: pictures from video track `track` up,
 *  each linked sound with the number of its picture, others from A2 or where there
 *  is room. */
export function pastePuts(e: Edit, p: Pieces, t: number, track: { video: number; audio: number }): Put[] {
  const links = new Map<string, string>();
  const at = q(Math.max(0, t));
  const up = new Map(p.items.flatMap((x) => (x.kind === "video" && x.item.link ? [[x.item.link, x.track]] : [])));
  return p.items.map((x): Put => {
    const item = { ...x.item, id: newId(), start: q(x.item.start + at) };
    if (item.link) {
      if (!links.has(item.link)) links.set(item.link, newId());
      item.link = links.get(item.link);
    }
    if (x.kind === "video") return { kind: "video", track: Math.min(e.video.length, track.video) + x.track, item: item as Clip };
    const pic = x.item.link ? up.get(x.item.link) : undefined;
    return { kind: "audio", track: pic != null ? Math.min(e.video.length, track.video) + pic : Math.min(e.audio.length, track.audio) + x.track, item: item as Sound };
  });
}
export function pasteInto(e: Edit, p: Pieces, t: number, track: { video: number; audio: number }, aside = false): { edit: Edit; ids: string[] } {
  const puts = pastePuts(e, p, t, track);
  return { edit: putDown(e, puts, aside), ids: puts.map((x) => x.item.id) };
}
/** The same things again, right after themselves; the rest moves aside. */
export function duplicate(e: Edit, ids: Set<string>): { edit: Edit; ids: string[] } {
  const p = copyOf(e, ids);
  if (!p) return { edit: e, ids: [] };
  const all = everything(e).filter((f) => ids.has(f.item.id));
  const low = (k: Kind, other: number) => {
    const on = all.filter((f) => f.kind === k).map((f) => f.track);
    return on.length ? Math.min(...on) : other;
  };
  return pasteInto(e, p, Math.max(...all.map((f) => endOf(f.item))), { video: low("video", 0), audio: low("audio", 1) }, true);
}

// ── changes that move nothing ──────────────────────────────────────────────

export function patch(e: Edit, ids: Set<string> | "all", p: Partial<Pick<Clip, "cropX" | "cropY" | "zoom" | "look" | "drift">>): Edit {
  return mapItems(e, (c) => (ids === "all" || ids.has(c.id) ? { ...c, ...p } : c), (s) => s);
}
export function patchSound(e: Edit, ids: Set<string>, p: Partial<Pick<Sound, "volume" | "fadeIn" | "fadeOut">>): Edit {
  return mapItems(e, (c) => c, (s) => (ids.has(s.id) ? { ...s, ...p } : s));
}
export function patchTrack(e: Edit, id: string, p: { off?: boolean; gain?: number }): Edit {
  const fix = <T,>(t: Track<T>) => {
    if (t.id !== id) return t;
    const next = { ...t, ...p };
    if (!next.off) delete next.off;
    if (next.gain === 1) delete next.gain;
    return next;
  };
  return { ...e, video: e.video.map(fix), audio: e.audio.map(fix) };
}
export function addTrack(e: Edit, kind: Kind): Edit {
  return withTracks(e, e.video.length + (kind === "video" ? 1 : 0), e.audio.length + (kind === "audio" ? 1 : 0));
}
/** Takes a track away with what is on it, and the sounds of its clips. A sound that
 *  a clip on another track has too keeps what lies under that one. */
export function dropTrack(e: Edit, id: string): Edit {
  const kind: Kind = e.video.some((t) => t.id === id) ? "video" : "audio";
  if (e[kind].length < 2) return e;
  const t = (e[kind] as Track<Piece>[]).find((x) => x.id === id);
  if (!t) return e;
  const ids = new Set(t.items.map((c) => c.id));
  let next = remove(e, ids);
  if (kind === "video") {
    const links = new Set(t.items.flatMap((c) => (c.link ? [c.link] : [])));
    const left = clipsOf(e).filter((c) => !ids.has(c.id));
    // Where one of its clips lay and no other with that sound does.
    const bare = (link: string) => left.filter((c) => c.link === link).reduce((gaps, c) => hole(gaps, c.start, endOf(c)), t.items.filter((c) => c.link === link) as Piece[]);
    next = mapItemsOf(remove(e, ids), (s) =>
      !s.link || !links.has(s.link) ? [s] : left.some((c) => c.link === s.link) ? bare(s.link).reduce((parts, g) => hole(parts, g.start, endOf(g)), [s]) : [],
    );
    next = tidy(regroup(next, links));
  }
  return kind === "video" ? { ...next, video: next.video.filter((x) => x.id !== id) } : { ...next, audio: next.audio.filter((x) => x.id !== id) };
}
export function dropEmptyTracks(e: Edit): Edit {
  const keep = <T,>(ts: Track<T>[]) => {
    const full = ts.filter((t) => t.items.length);
    return full.length ? full : ts.slice(0, 1);
  };
  return { ...e, video: keep(e.video), audio: keep(e.audio) };
}
export function setMark(e: Edit, edge: Edge, t: number | null): Edit {
  const next = { ...e };
  if (t == null) {
    delete next.markIn;
    delete next.markOut;
  } else if (edge === "in") {
    next.markIn = q(t);
    if (next.markOut != null && next.markOut <= t + EPS) delete next.markOut;
  } else {
    next.markOut = q(t);
    if (next.markIn != null && next.markIn >= t - EPS) delete next.markIn;
  }
  return next;
}

/** The file turned out some frames shorter than its header said. A clip with nothing
 *  right behind it ends sooner. One that another picture follows keeps its end and
 *  its last frame stands there (the player and the export both do that): cut short,
 *  it would leave a flash of black, and pulling the rest up would move other tracks. */
export function setDuration(e: Edit, path: string, duration: number): Edit {
  const wrong = (c: Piece) => c.path === path && !(c as Clip).still && Math.abs(c.duration - duration) >= 0.005;
  if (!everything(e).some((f) => wrong(f.item))) return e;
  const fix = <T extends Piece>(c: T): T => {
    if (!wrong(c)) return c;
    return { ...c, duration, outS: q(Math.min(c.outS, duration)) };
  };
  const tiny = (c: Piece) => Math.min(c.outS, duration) - c.inS < MIN_S - EPS;
  const cut = mapItems(e, fix, (s) => s);
  const keep = new Set<string>();
  e.video.forEach((t, track) =>
    t.items.forEach((c, i) => {
      const [was, now] = [endOf(c), endOf(cut.video[track].items[i])];
      if (now > was - EPS) return;
      const next = t.items[i + 1];
      // On its own track, or another one takes over just there. (Or next to nothing
      // would be left of it.)
      if (tiny(c) || (next && next.start < was + EPS) || (!t.off && !seenAt(cut, (was + now) / 2) && seenAt(cut, was))) [c.id, c.link].forEach((k) => k && keep.add(k));
    }),
  );
  const held = <T extends Piece>(c: T) => wrong(c) && (keep.has(c.id) || (!!c.link && keep.has(c.link)));
  const end = <T extends Piece>(c: T): T => (held(c) ? { ...c, duration: Math.max(duration, c.outS) } : fix(c));
  const heard = (s: Sound) => (wrong(s) && !held(s) && tiny(s) ? [] : [end(s)]);
  return tidy(mapTracks(e, (items) => items.map(end), (items) => items.flatMap(heard)));
}

// ── the film, as the player and the export read it ─────────────────────────

/** One stretch of the film: `clip` from `inS` to `outS`, or black. */
export type Picture = { clip: Clip | null; track: number; start: number; end: number; inS: number; outS: number };

export function pictures(e: Edit): Picture[] {
  const film = clipsOf(e).length ? filmLength(e) : 0;
  let gaps: Gap[] = film > EPS ? [{ a: 0, b: film }] : [];
  const seen: Picture[] = [];
  // From the highest down: each fills what is still open.
  for (let i = e.video.length - 1; i >= 0; i--) {
    const { items, off } = e.video[i];
    if (off || !items.length) continue;
    const left: Gap[] = [];
    let k = 0;
    for (const g of gaps) {
      let a = g.a;
      while (k > 0 && endOf(items[k - 1]) > a + EPS) k--;
      while (k < items.length && endOf(items[k]) <= a + EPS) k++;
      for (; k < items.length && items[k].start < g.b - EPS; k++) {
        const c = items[k];
        const from = Math.max(a, c.start);
        const to = Math.min(g.b, endOf(c));
        if (from > a + EPS) left.push({ a, b: from });
        const inS = q(c.inS + from - c.start);
        seen.push({ clip: c, track: i, start: from, end: to, inS, outS: q(inS + to - from) });
        a = to;
      }
      if (g.b > a + EPS) left.push({ a, b: g.b });
    }
    gaps = left;
  }
  for (const g of gaps) seen.push({ clip: null, track: -1, start: g.a, end: g.b, inS: 0, outS: q(g.b - g.a) });
  seen.sort((x, y) => x.start - y.start);
  const out: Picture[] = [];
  for (const p of seen) {
    const last = out[out.length - 1];
    const [a, b] = [last?.clip, p.clip];
    // Two that simply go on (a cut nobody used) are one.
    if (last && a && b && a.path === b.path && Math.abs(last.outS - p.inS) < 1e-5 && a.cropX === b.cropX && a.cropY === b.cropY && a.zoom === b.zoom && !a.drift === !b.drift && sameLook(a.look, b.look)) {
      last.end = p.end;
      last.outS = q(last.inS + last.end - last.start);
    } else out.push(p);
  }
  return out;
}

/** One piece of what is heard. `volume` has its track's in it. */
export type Voice = {
  path: string;
  inS: number;
  outS: number;
  at: number;
  volume: number;
  fadeIn: number;
  /** Seconds of the fade in that are over where it begins: an export can start in
   *  the middle of one. */
  faded: number;
  /** Up to its end. Longer than the piece when part of it is over already. */
  fadeOut: number;
  linked: boolean;
};
/** How loud a piece is at `t`. The window sets this; the export does the same
 *  sums (build_sound_filter in commands.rs). */
export function gainOf(v: Voice, t: number): number {
  const into = t - v.at;
  const left = v.at + v.outS - v.inS - t;
  if (into < -0.002 || left <= 0.002) return 0;
  return v.volume * (v.fadeIn > 0.01 ? clamp((into + v.faded) / v.fadeIn, 0, 1) : 1) * (v.fadeOut > 0.01 ? Math.min(1, left / v.fadeOut) : 1);
}

/** Every sound of the film, up to its last picture (or `until`). Silent ones are
 *  left out. */
export function voices(e: Edit, until = filmLength(e)): Voice[] {
  if (e.part) return within(voices(e.part.of), e.part.a, e.part.b);
  const out: Voice[] = [];
  for (const t of e.audio) {
    if (t.off) continue;
    let last: Voice | null = null;
    for (const s of t.items) {
      const volume = s.volume * (t.gain ?? 1);
      const end = Math.min(until, endOf(s));
      if (volume < 0.001 || end - s.start < 0.01) {
        last = null;
        continue;
      }
      const v: Voice = { path: s.path, inS: s.inS, outS: q(s.inS + end - s.start), at: s.start, volume, fadeIn: s.fadeIn, faded: 0, fadeOut: s.fadeOut, linked: !!s.link };
      // A cut nobody used isn't heard.
      if (last && last.path === v.path && last.volume === v.volume && !last.fadeOut && !v.fadeIn && Math.abs(last.outS - v.inS) < 1e-5 && Math.abs(last.at + last.outS - last.inS - v.at) < 1e-5) {
        last.outS = q(last.inS + end - last.at);
        last.fadeOut = v.fadeOut;
        last.linked &&= v.linked;
      } else out.push((last = v));
    }
  }
  // Decided here and nowhere else: a fade never takes more than half of a piece, or
  // a short one with both would never get loud.
  for (const v of out) {
    const half = (v.outS - v.inS) / 2;
    v.fadeIn = Math.min(v.fadeIn, half);
    v.fadeOut = Math.min(v.fadeOut, half);
  }
  return out.sort((a, b) => a.at - b.at);
}
/** What is heard from `a` to `b`, as loud as it is there in the whole film. One that
 *  goes on past `b` fades out at it, the way it does at the end of a film. */
function within(all: Voice[], a: number, b: number): Voice[] {
  return all.flatMap((v) => {
    const end = v.at + v.outS - v.inS;
    const from = Math.max(a, v.at);
    const to = Math.min(b, end);
    if (to - from < 0.01) return [];
    const skipped = from - v.at;
    const rising = v.faded + skipped < v.fadeIn;
    const fading = end - from < v.fadeOut;
    return [
      {
        ...v,
        at: q(from - a),
        inS: q(v.inS + skipped),
        outS: q(v.inS + to - v.at),
        fadeIn: rising ? v.fadeIn : 0,
        faded: rising ? v.faded + skipped : 0,
        fadeOut: end > b + EPS && !fading ? Math.min(v.fadeOut, (to - from) / 2) : v.fadeOut,
      },
    ];
  });
}

/** What sounds on after the last picture. It isn't in the film: only the window
 *  plays it, with the playhead there. The film itself is `voices()` in both, or a
 *  song would fade out at its end in one and stop dead in the other. */
export function afterwards(e: Edit): Voice[] {
  const film = filmLength(e);
  return voices(e, Infinity).flatMap((v) => {
    if (v.at + v.outS - v.inS < film + 0.01) return [];
    const heard = q(film - v.at);
    return [heard > EPS ? { ...v, at: film, inS: q(v.inS + heard), fadeIn: 0 } : v];
  });
}

/** Is every stretch a clip with exactly its own sound, and nothing else heard?
 *  Then the film can be copied out of its files. `silent`: filmed without sound. */
export function untouched(e: Edit, silent: (path: string) => boolean): boolean {
  const seen = pictures(e);
  const heard = voices(e);
  let k = 0;
  for (const p of seen) {
    if (!p.clip || p.clip.still) return false;
    if (silent(p.clip.path)) continue;
    const v = heard[k++];
    if (!v || v.path !== p.clip.path || v.volume !== 1 || v.fadeIn || v.fadeOut || Math.abs(v.at - p.start) > 1e-4 || Math.abs(v.inS - p.inS) > 1e-4 || Math.abs(v.outS - p.outS) > 1e-4) return false;
  }
  return k === heard.length;
}

/** What is exported: the film from its start to its end, as one that starts at 0. */
export const wholeFilm = (e: Edit): Edit => markedPart({ ...e, markIn: filmStart(e), markOut: undefined });
/** The marked part as a film of its own. */
export function markedPart(e: Edit): Edit {
  const a = clamp(e.markIn ?? filmStart(e), 0, filmLength(e));
  const b = clamp(e.markOut ?? filmLength(e), 0, filmLength(e));
  if (b - a < MIN_S - EPS || (a < EPS && b > filmLength(e) - EPS)) return { ...e, markIn: undefined, markOut: undefined };
  const crop = <T extends Piece>(items: T[]) => hole(hole(items, b, Infinity, 0.001), -Infinity, a, 0.001).map((c) => ({ ...c, start: q(c.start - a) }));
  const next = { ...tidy(mapTracks(e, crop, crop)), markIn: undefined, markOut: undefined };
  // It ends with its last picture, also when the mark is in the black after it.
  return { ...next, part: { of: e, a, b: q(a + filmLength(next)) } };
}

// ── what was saved before ──────────────────────────────────────────────────

/** A film from 25 December 2026 or before: clips end to end, covers over them
 *  (each `at` seconds into the clip `anchor`), songs. */
export type OldClip = Omit<Clip, "start" | "link"> & { volume: number };
export type OldFilm = {
  clips: OldClip[];
  covers: (OldClip & { anchor: string; at: number })[];
  songs: Omit<Sound, "link" | "apart" | "fadeIn">[];
  shape: ShapeId;
  clipSound: number;
};
/** The same film on tracks: V1 and its sounds on A1, covers on V2, songs on A2.
 *  `silent`: files known to have no sound. */
export function fromOld(o: OldFilm, silent: (path: string) => boolean = () => false): Edit {
  const e = emptyEdit(o.shape in SHAPES ? o.shape : "portrait");
  const pair = (c: OldClip, start: number, end: number, always: boolean) => {
    const { volume, ...rest } = c;
    const { id, path, name, inS, duration } = c;
    const outS = q(inS + end - start);
    const sound = !c.still && !silent(path) && (always || volume > 0.001);
    const l = sound ? newId() : undefined;
    const { anchor: _, at: __, ...clean } = rest as typeof rest & { anchor?: string; at?: number };
    return {
      clip: { ...clean, inS, outS, start, ...(l ? { link: l } : {}) } as Clip,
      sound: sound ? ({ id: `${id}-s`, path, name, start, inS, outS, duration, volume, fadeIn: 0, fadeOut: 0, link: l } as Sound) : null,
    };
  };
  let t = 0;
  const starts = new Map<string, number>();
  for (const c of o.clips) {
    starts.set(c.id, t);
    const end = q(t + lengthOf(c));
    const p = pair({ ...c, inS: q(c.inS) }, t, end, true);
    e.video[0].items.push(p.clip);
    if (p.sound) e.audio[0].items.push(p.sound);
    t = end;
  }
  if (o.clipSound !== 1) o.clipSound < 0.001 ? (e.audio[0].off = true) : (e.audio[0].gain = o.clipSound);
  e.audio[1].items = byStart(o.songs.map((s) => ({ ...s, start: q(s.start), inS: q(s.inS), outS: q(s.outS), fadeIn: 0 })));
  const loose: { item: Sound; track: number }[] = [];
  let free = 0;
  for (const c of o.covers.map((x) => ({ x, start: q((starts.get(x.anchor) ?? 0) + x.at) })).sort((a, b) => a.start - b.start)) {
    const start = Math.max(free, c.start);
    // Past the last clip a cover was never seen.
    const end = q(Math.min(t, start + lengthOf(c.x)));
    if (end - start < MIN_S) continue;
    const p = pair({ ...c.x, inS: q(c.x.inS) }, start, end, false);
    // The clips' volume was the covers' too.
    if (p.sound) loose.push({ item: { ...p.sound, volume: q(p.sound.volume * o.clipSound) }, track: 2 });
    e.video[1].items.push(p.clip);
    free = end;
  }
  return mend(tidy(loose.length ? giveRoom(e, loose) : e));
}

/** A timeline as saved before 2026-12-24: free positions on three tracks. */
export type SavedV1 = {
  v: 1;
  clips: { path: string; name: string; inS: number; outS: number; duration: number; start: number; lane: number; cropX: number; cropY: number; zoom: number }[];
  audio: { path: string; name: string; start: number; duration: number; lane: number }[];
  preset: string;
  adjustments: EditAdjustments;
  look: string | null;
  lookIntensity: number;
  keepSourceAudio: boolean;
};

const V1_SHAPES: Record<string, ShapeId> = { original: "original", landscape: "wide", square: "square", reels: "portrait", mobile: "portrait" };

/** An old timeline as the film it would have exported: the lowest track wins
 *  where clips overlap, and holes are gone. */
function fromV1(s: SavedV1): OldFilm {
  const look: Look = { preset: s.look, amount: s.lookIntensity ?? 1, adj: { ...NEUTRAL, ...s.adjustments } };
  const old = (s.clips ?? []).filter((c) => c.outS - c.inS > 0.01);
  const marks = [...new Set(old.flatMap((c) => [c.start, c.start + c.outS - c.inS]))].sort((a, b) => a - b);
  const clips: OldClip[] = [];
  let lastOwner: (typeof old)[number] | null = null;
  for (let i = 0; i < marks.length - 1; i++) {
    const [a, b] = [marks[i], marks[i + 1]];
    const mid = (a + b) / 2;
    const top = old.filter((c) => mid >= c.start && mid < c.start + c.outS - c.inS).sort((x, y) => x.lane - y.lane)[0] ?? null;
    if (top && b - a > 1e-4) {
      const inS = top.inS + a - top.start;
      const last = clips[clips.length - 1];
      if (last && lastOwner === top && Math.abs(last.outS - inS) < 1e-4) last.outS = inS + b - a;
      else clips.push({ id: newId(), path: top.path, name: top.name, inS, outS: inS + b - a, duration: top.duration, cropX: top.cropX, cropY: top.cropY, zoom: top.zoom, look, volume: 1 });
    }
    lastOwner = top;
  }
  let at = 0;
  const songs = [...(s.audio ?? [])]
    .sort((x, y) => x.start - y.start)
    .map((a) => {
      const start = Math.max(at, a.start);
      at = start + a.duration;
      return { id: newId(), path: a.path, name: a.name, start, inS: 0, outS: a.duration, duration: a.duration, volume: 1, fadeOut: 1 };
    });
  return { clips: clips.filter((c) => lengthOf(c) >= MIN_S), covers: [], songs, shape: V1_SHAPES[s.preset] ?? "portrait", clipSound: s.keepSourceAudio === false ? 0 : 1 };
}

/** Whatever was saved, keeping the rules: in order, no two on one spot, nothing
 *  outside its file. */
export function mend(e: Edit): Edit {
  const good = (c: Piece) => typeof c?.path === "string" && typeof c.id === "string" && [c.start, c.inS, c.outS].every(Number.isFinite) && c.outS - c.inS >= MIN_S - EPS;
  const fix = <T extends Piece>(items: T[]): T[] => {
    const out: T[] = [];
    for (const c of byStart(items.filter(good))) {
      const start = Math.max(0, q(c.start));
      const inS = Math.max(0, q(c.inS));
      const next = { ...c, start, inS, outS: q(c.outS), duration: Math.max(Number.isFinite(c.duration) ? c.duration : 0, q(c.outS)) };
      const last = out[out.length - 1];
      if (last && endOf(last) > start + EPS) {
        const cut = { ...last, outS: q(last.inS + start - last.start) };
        out.pop();
        if (lengthOf(cut) >= MIN_S - EPS) out.push(cut);
      }
      out.push(next);
    }
    return out;
  };
  const tracks = <T extends Piece>(ts: Track<T>[]) => (ts.length ? ts : [newTrack<T>()]).map((t) => ({ ...t, id: t.id || newId(), items: fix(t.items ?? []) }));
  return tidy({ ...e, video: tracks(e.video ?? []), audio: tracks(e.audio ?? []), shape: e.shape in SHAPES ? e.shape : "portrait" });
}

/** An edit from before there were films (versions 1 and 2). */
export function loadOld(raw: unknown): Edit | null {
  const s = raw as SavedV1 | { v: 2; edit: OldFilm } | null;
  if (!s || typeof s !== "object") return null;
  if (s.v === 1) return Array.isArray(s.clips) ? fromOld(fromV1(s)) : null;
  if (s.v !== 2 || !Array.isArray(s.edit?.clips)) return null;
  return fromOld(goodOld(s.edit));
}
export function goodOld(o: Partial<OldFilm>): OldFilm {
  const good = (c: { path?: unknown; inS?: unknown; outS?: unknown }) => typeof c?.path === "string" && Number.isFinite(c.inS) && Number.isFinite(c.outS) && (c.outS as number) - (c.inS as number) >= MIN_S;
  const clip = <T extends OldClip>(c: T): T => ({ ...c, look: c.look?.adj ? { ...c.look, adj: { ...NEUTRAL, ...c.look.adj } } : PLAIN });
  return {
    clips: (o.clips ?? []).filter(good).map(clip),
    covers: (o.covers ?? []).filter(good).map(clip),
    songs: (o.songs ?? []).filter(good),
    shape: o.shape && o.shape in SHAPES ? o.shape : "portrait",
    clipSound: Number.isFinite(o.clipSound) ? clamp(o.clipSound!, 0, 1) : 1,
  };
}

// ── undo ───────────────────────────────────────────────────────────────────

/** The edits so far. Changes with the same `key` in quick succession (a slider
 *  being dragged) are one step. */
export class History {
  private past: Edit[] = [];
  private future: Edit[] = [];
  private lastKey = "";
  private lastAt = 0;
  constructor(public now: Edit) {}

  push(next: Edit, key = "", at = Date.now()) {
    if (next === this.now) return;
    const joins = key !== "" && key === this.lastKey && at - this.lastAt < 900;
    if (!joins) {
      this.past.push(this.now);
      if (this.past.length > 200) this.past.shift();
    }
    this.now = next;
    this.future = [];
    this.lastKey = key;
    this.lastAt = at;
  }
  undo(): Edit | null {
    const e = this.past.pop();
    if (!e) return null;
    this.future.push(this.now);
    this.lastKey = "";
    return (this.now = e);
  }
  redo(): Edit | null {
    const e = this.future.pop();
    if (!e) return null;
    this.past.push(this.now);
    this.lastKey = "";
    return (this.now = e);
  }
  /** Change every step alike: a file the film uses has moved. */
  rewrite(fn: (e: Edit) => Edit) {
    this.past = this.past.map(fn);
    this.future = this.future.map(fn);
    this.now = fn(this.now);
  }
  get canUndo() {
    return this.past.length > 0;
  }
  get canRedo() {
    return this.future.length > 0;
  }
}
