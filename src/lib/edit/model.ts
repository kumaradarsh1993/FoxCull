// An edit, and everything that can be done to one. No Svelte and no Tauri in
// here: every change is a function `Edit -> Edit`, which is what makes undo a
// list of edits and lets scripts/check-edit-model.mjs run thousands of random
// sessions against the rules. See docs/design/edit-from-the-ground-up.md.
//
// The film has no holes: clips sit end to end, so a clip's start is the sum of
// the lengths before it and is never stored. Two things lie over it: covers (a
// clip shown over the ones below while their sound goes on) and songs.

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

export type Clip = {
  id: string;
  path: string;
  name: string;
  inS: number;
  outS: number;
  /** Length of the whole file. */
  duration: number;
  /** Where the crop sits: 0 left/top, 0.5 centre, 1 right/bottom. */
  cropX: number;
  cropY: number;
  zoom: number;
  look: Look;
  /** 0..1 */
  volume: number;
  /** A photo. Its "file" is `STILL_FILE` seconds of the same picture and it sits
   *  in the middle of that, so both ends pull in and out like any clip's. */
  still?: boolean;
  /** A photo that zooms in slowly while it shows. */
  drift?: boolean;
};

export const STILL_FILE = 3600;
/** How long a photo shows when it comes in. */
export const STILL_S = 3;
/** Zoom gained per second by a photo that drifts. Counted in the "file's" time,
 *  so splitting one doesn't change what is seen. */
export const DRIFT = 0.02;
export const driftAt = (c: Clip, fileTime: number) => (c.still && c.drift ? Math.max(1, 1 + DRIFT * (fileTime - STILL_FILE / 2)) : 1);

/** A clip shown over the ones below. It belongs to the clip it starts on, `at`
 *  seconds in, so a clip added earlier in the film doesn't pull it off its
 *  moment. */
export type Cover = Clip & { anchor: string; at: number };

export type Song = {
  id: string;
  path: string;
  name: string;
  /** Where it starts in the film. */
  start: number;
  inS: number;
  outS: number;
  duration: number;
  volume: number;
  /** Seconds. */
  fadeOut: number;
};

export type Edit = {
  clips: Clip[];
  covers: Cover[];
  songs: Song[];
  shape: ShapeId;
  /** The clips' own sound, all together: 0..1. */
  clipSound: number;
};

export const EMPTY: Edit = { clips: [], covers: [], songs: [], shape: "portrait", clipSound: 1 };

/** Nothing gets shorter than this (about three frames at 30 fps). */
export const MIN_S = 0.1;
const EPS = 1e-6;

let counter = 0;
export const newId = () => `${Date.now().toString(36)}-${(++counter).toString(36)}-${Math.random().toString(36).slice(2, 6)}`;

export const lengthOf = (c: { inS: number; outS: number }) => Math.max(0, c.outS - c.inS);
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));

export const isPlain = (l: Look) =>
  Math.abs(l.adj.brightness) < 0.001 &&
  Math.abs(l.adj.contrast - 1) < 0.001 &&
  Math.abs(l.adj.saturation - 1) < 0.001 &&
  Math.abs(l.adj.warmth) < 0.001 &&
  l.adj.sharpen < 0.001 &&
  l.adj.splitTone < 0.001;

export const sameLook = (a: Look, b: Look) =>
  a === b || (Object.keys(NEUTRAL) as (keyof EditAdjustments)[]).every((k) => Math.abs(a.adj[k] - b.adj[k]) < 1e-6);

// ── where things are ───────────────────────────────────────────────────────

export type Placed<T> = { item: T; start: number; end: number };

export function placeClips(e: Edit): Placed<Clip>[] {
  let t = 0;
  return e.clips.map((item) => {
    const start = t;
    t += lengthOf(item);
    return { item, start, end: t };
  });
}

/** Length of the film: its clips. Nothing over them makes it longer. */
export const filmLength = (e: Edit) => e.clips.reduce((t, c) => t + lengthOf(c), 0);

export function placeCovers(e: Edit): Placed<Cover>[] {
  const starts = new Map(placeClips(e).map((p) => [p.item.id, p.start]));
  return e.covers
    .map((item) => {
      const start = (starts.get(item.anchor) ?? 0) + item.at;
      return { item, start, end: start + lengthOf(item) };
    })
    .sort((a, b) => a.start - b.start);
}

export const placeSongs = (e: Edit): Placed<Song>[] =>
  e.songs.map((item) => ({ item, start: item.start, end: item.start + lengthOf(item) })).sort((a, b) => a.start - b.start);

/** The clip playing at `t` (the last one at or past the end). */
export function clipAt(placed: Placed<Clip>[], t: number): Placed<Clip> | null {
  for (const p of placed) if (t < p.end - EPS) return p;
  return placed[placed.length - 1] ?? null;
}

/** Which cut a drop at `t` goes to: before clip 0, 1, … or after the last. */
export function nearestCut(e: Edit, t: number): number {
  let i = 0;
  for (const p of placeClips(e)) {
    if (t < (p.start + p.end) / 2) return i;
    i++;
  }
  return i;
}

// ── keeping the rules ──────────────────────────────────────────────────────

function tie(placed: Placed<Clip>[], t: number): { anchor: string; at: number } | null {
  const p = clipAt(placed, t);
  return p ? { anchor: p.item.id, at: Math.max(0, t - p.start) } : null;
}

/** Lay things out left to right without overlap: each starts at or after its
 *  wish, never on top of the one before. */
function spread<T>(wish: { item: T; start: number; len: number }[]): { item: T; start: number }[] {
  let free = 0;
  return [...wish]
    .sort((a, b) => a.start - b.start)
    .map(({ item, start, len }) => {
      const s = Math.max(0, free, start);
      free = s + len;
      return { item, start: s };
    });
}

/** Put the covers and songs of `next` right again after a change. `before`
 *  says where each cover was, for the ones whose clip has gone. */
function settle(next: Edit, before: Edit): Edit {
  const placed = placeClips(next);
  const film = filmLength(next);
  if (!next.clips.length) {
    if (!next.covers.length) return next;
    // The film is gone and only covers are left: they are the film now.
    return { ...next, clips: placeCovers(before).filter((p) => next.covers.some((c) => c.id === p.item.id)).map((p) => asClip(p.item)), covers: [] };
  }
  if (!next.covers.length) return next;
  const was = new Map(placeCovers(before).map((p) => [p.item.id, p.start]));
  const starts = new Map(placed.map((p) => [p.item.id, p.start]));
  const wish = next.covers.map((item) => {
    const s = starts.has(item.anchor) ? starts.get(item.anchor)! + item.at : (was.get(item.id) ?? 0);
    // Past the end it would never be seen.
    return { item, start: clamp(s, 0, Math.max(0, film - Math.min(MIN_S, film))), len: lengthOf(item) };
  });
  const ends = new Map(placed.map((p) => [p.item.id, p.end]));
  const covers = spread(wish).map(({ item, start }) => {
    // Tied to the clip it starts on, always: trimmed off that clip, it belongs
    // to the one that plays there now.
    const own = starts.get(item.anchor);
    if (own != null && Math.abs(own + item.at - start) < EPS && item.at >= 0 && start < ends.get(item.anchor)! - EPS) return item;
    const t = tie(placed, start);
    return t ? { ...item, ...t } : item;
  });
  return { ...next, covers };
}

const asClip = (c: Clip): Clip => {
  const { id, path, name, inS, outS, duration, cropX, cropY, zoom, look, volume, still, drift } = c;
  return { id, path, name, inS, outS, duration, cropX, cropY, zoom, look, volume, ...(still ? { still } : {}), ...(drift ? { drift } : {}) };
};

// ── changes ────────────────────────────────────────────────────────────────

export function insertClips(e: Edit, clips: Clip[], index = e.clips.length): Edit {
  if (!clips.length) return e;
  const i = clamp(index, 0, e.clips.length);
  return settle({ ...e, clips: [...e.clips.slice(0, i), ...clips.map(asClip), ...e.clips.slice(i)] }, e);
}

/** Put clips over the film from `t`, one after another. With no film yet they
 *  are the film. */
export function addCovers(e: Edit, clips: Clip[], t: number): Edit {
  if (!e.clips.length) return insertClips(e, clips);
  const placed = placeClips(e);
  let at = Math.max(0, t);
  const made: Cover[] = [];
  for (const c of clips) {
    const tied = tie(placed, at)!;
    made.push({ ...asClip(c), ...tied });
    at += lengthOf(c);
  }
  return settle({ ...e, covers: [...e.covers, ...made] }, e);
}

export function addSong(e: Edit, song: Song): Edit {
  const placed = placeSongs(e);
  const end = placed.length ? placed[placed.length - 1].end : 0;
  return { ...e, songs: [...e.songs, { ...song, start: placed.length ? end : Math.max(0, song.start) }] };
}

export function remove(e: Edit, ids: Set<string>): Edit {
  if (!ids.size) return e;
  return settle(
    { ...e, clips: e.clips.filter((c) => !ids.has(c.id)), covers: e.covers.filter((c) => !ids.has(c.id)), songs: e.songs.filter((s) => !ids.has(s.id)) },
    e,
  );
}

/** Move clips of the film, together and in order, to the cut `index` (counted
 *  before the move). */
export function moveClips(e: Edit, ids: Set<string>, index: number): Edit {
  const moving = e.clips.filter((c) => ids.has(c.id));
  if (!moving.length) return e;
  const before = e.clips.slice(0, clamp(index, 0, e.clips.length)).filter((c) => !ids.has(c.id));
  const after = e.clips.slice(clamp(index, 0, e.clips.length)).filter((c) => !ids.has(c.id));
  const clips = [...before, ...moving, ...after];
  if (clips.every((c, i) => c === e.clips[i])) return e;
  return settle({ ...e, clips }, e);
}

/** Lift clips off the film and lay them over it from `t`. The last clip can't
 *  be lifted: there would be nothing left to cover. */
export function liftToCover(e: Edit, ids: Set<string>, t: number): Edit {
  const lifted = e.clips.filter((c) => ids.has(c.id));
  if (!lifted.length || lifted.length === e.clips.length) return e;
  const rest = settle({ ...e, clips: e.clips.filter((c) => !ids.has(c.id)) }, e);
  return addCovers(rest, lifted.map((c) => ({ ...c, volume: 0 })), t);
}

/** Put a cover into the film at the cut `index`. Its own sound comes back. */
export function dropIntoFilm(e: Edit, id: string, index: number): Edit {
  const c = e.covers.find((x) => x.id === id);
  if (!c) return e;
  return insertClips({ ...e, covers: e.covers.filter((x) => x.id !== id) }, [{ ...asClip(c), volume: c.volume || 1 }], index);
}

export function moveCover(e: Edit, id: string, t: number): Edit {
  const c = e.covers.find((x) => x.id === id);
  if (!c) return e;
  const tied = tie(placeClips(e), clamp(t, 0, filmLength(e)));
  if (!tied) return e;
  return settle({ ...e, covers: e.covers.map((x) => (x.id === id ? { ...x, ...tied } : x)) }, e);
}

export function moveSong(e: Edit, id: string, t: number): Edit {
  const wish = e.songs.map((item) => ({ item, start: item.id === id ? Math.max(0, t) : item.start, len: lengthOf(item) }));
  return { ...e, songs: spread(wish).map(({ item, start }) => (item.start === start ? item : { ...item, start })) };
}

/** Move one edge of a clip, cover or song to `v`, in the file's own time.
 *  The film closes up; a cover or song keeps its other edge where it is. */
export function trim(e: Edit, id: string, edge: "in" | "out", v: number): Edit {
  const cut = <T extends { inS: number; outS: number; duration: number }>(c: T): T =>
    edge === "in" ? { ...c, inS: clamp(v, 0, c.outS - MIN_S) } : { ...c, outS: clamp(v, c.inS + MIN_S, c.duration) };

  const clip = e.clips.find((c) => c.id === id);
  if (clip) {
    const next = cut(clip);
    const shift = next.inS - clip.inS;
    return settle(
      {
        ...e,
        clips: e.clips.map((c) => (c.id === id ? next : c)),
        // The pictures of this clip slide left by `shift`, and so does what
        // lies over them.
        covers: shift ? e.covers.map((c) => (c.anchor === id ? { ...c, at: Math.max(0, c.at - shift) } : c)) : e.covers,
      },
      e,
    );
  }
  const cover = e.covers.find((c) => c.id === id);
  if (cover) {
    let next = cut(cover);
    const start = placeCovers(e).find((p) => p.item.id === id)!.start;
    const moved = start + (next.inS - cover.inS);
    if (moved < 0) next = { ...next, inS: next.inS - moved };
    const tied = edge === "in" ? tie(placeClips(e), Math.max(0, moved)) : null;
    return settle({ ...e, covers: e.covers.map((c) => (c.id === id ? { ...next, ...(tied ?? {}) } : c)) }, e);
  }
  const song = e.songs.find((s) => s.id === id);
  if (song) {
    let next = cut(song);
    let start = song.start + (next.inS - song.inS);
    if (start < 0) {
      next = { ...next, inS: next.inS - start };
      start = 0;
    }
    return moveSong({ ...e, songs: e.songs.map((s) => (s.id === id ? { ...next, start } : s)) }, id, start);
  }
  return e;
}

/** Cut at `t`: the things in `ids` that are playing then, or, with none of
 *  them there, the clip of the film. */
export function split(e: Edit, t: number, ids: Set<string> = new Set()): Edit {
  const inside = (p: { start: number; end: number }) => t > p.start + MIN_S - EPS && t < p.end - MIN_S + EPS;
  const cover = placeCovers(e).find((p) => ids.has(p.item.id) && inside(p));
  if (cover) {
    const cut = cover.item.inS + (t - cover.start);
    const tied = tie(placeClips(e), t)!;
    return settle(
      {
        ...e,
        covers: e.covers.flatMap((c) => (c.id === cover.item.id ? [{ ...c, outS: cut }, { ...c, ...tied, id: newId(), inS: cut }] : [c])),
      },
      e,
    );
  }
  const song = placeSongs(e).find((p) => ids.has(p.item.id) && inside(p));
  if (song) {
    const cut = song.item.inS + (t - song.start);
    return {
      ...e,
      songs: e.songs.flatMap((s) => (s.id === song.item.id ? [{ ...s, outS: cut, fadeOut: 0 }, { ...s, id: newId(), inS: cut, start: t }] : [s])),
    };
  }
  const clip = placeClips(e).find(inside);
  if (!clip) return e;
  const off = t - clip.start;
  const cut = clip.item.inS + off;
  const second = { ...clip.item, id: newId(), inS: cut };
  return settle(
    {
      ...e,
      clips: e.clips.flatMap((c) => (c.id === clip.item.id ? [{ ...c, outS: cut }, second] : [c])),
      covers: e.covers.map((c) => (c.anchor === clip.item.id && c.at >= off - EPS ? { ...c, anchor: second.id, at: Math.max(0, c.at - off) } : c)),
    },
    e,
  );
}

// ── copy and paste ─────────────────────────────────────────────────────────

/** Where a copied cover or song stood: `after` seconds into the copied clip
 *  number `on`, or after the first thing copied when it lay on none of them. */
type Stood = { on: number | null; after: number };
/** Things lifted out of a film with everything done to them: cuts, framing,
 *  look, volume. Can be put into any film. */
export type Pieces = { clips: Clip[]; covers: { item: Clip; at: Stood }[]; songs: { item: Song; at: Stood }[] };

export function copyOf(e: Edit, ids: Set<string>): Pieces | null {
  const clips = placeClips(e).filter((p) => ids.has(p.item.id));
  const covers = placeCovers(e).filter((p) => ids.has(p.item.id));
  const songs = placeSongs(e).filter((p) => ids.has(p.item.id));
  const first = Math.min(...[...clips, ...covers, ...songs].map((p) => p.start));
  if (!Number.isFinite(first)) return null;
  const stood = (t: number): Stood => {
    const on = clips.findIndex((p) => t >= p.start - EPS && t < p.end - EPS);
    return on >= 0 ? { on, after: Math.max(0, t - clips[on].start) } : { on: null, after: t - first };
  };
  return {
    clips: clips.map((p) => asClip(p.item)),
    covers: covers.map((p) => ({ item: asClip(p.item), at: stood(p.start) })),
    songs: songs.map((p) => ({ item: { ...p.item }, at: stood(p.start) })),
  };
}

/** Put copied things into the film: clips at the cut `index`, covers and songs
 *  where they stood relative to them. With no clips among them, from `t`. */
export function pasteInto(e: Edit, p: Pieces, index: number, t: number): { edit: Edit; ids: string[] } {
  const fresh = <T extends { id: string }>(x: T): T => ({ ...x, id: newId() });
  // Covers with no film to lie over are the film.
  const loose = !p.clips.length && !e.clips.length;
  const clips = (loose ? p.covers.map((c) => c.item) : p.clips).map(fresh);
  let next = insertClips(e, clips, index);
  const placed = placeClips(next);
  const starts = clips.map((c) => placed.find((x) => x.item.id === c.id)!.start);
  const from = starts[0] ?? Math.max(0, t);
  const time = (at: Stood) => (at.on != null && at.on in starts ? starts[at.on] : from) + at.after;
  const covers: Cover[] = [];
  if (!loose)
    for (const c of p.covers) {
      const tied = tie(placed, time(c.at));
      if (tied) covers.push({ ...fresh(c.item), ...tied });
    }
  if (covers.length) next = settle({ ...next, covers: [...next.covers, ...covers] }, next);
  const songs = p.songs.map((s) => ({ ...fresh(s.item), start: Math.max(0, time(s.at)) }));
  // One that would lie on another starts when that one ends.
  if (songs.length) next = moveSong({ ...next, songs: [...next.songs, ...songs] }, "", 0);
  return { edit: next, ids: [...clips, ...covers, ...songs].map((x) => x.id) };
}

/** The same things again, right after themselves. */
export function duplicate(e: Edit, ids: Set<string>): { edit: Edit; ids: string[] } {
  const p = copyOf(e, ids);
  if (!p) return { edit: e, ids: [] };
  const last = e.clips.map((c) => ids.has(c.id)).lastIndexOf(true);
  const end = Math.max(...[...placeCovers(e), ...placeSongs(e)].filter((x) => ids.has(x.item.id)).map((x) => x.end), 0);
  return pasteInto(e, p, last + 1, end);
}

/** Change fields that don't move anything: crop, look, volume. */
export function patch(e: Edit, ids: Set<string> | "all", p: Partial<Pick<Clip, "cropX" | "cropY" | "zoom" | "look" | "volume" | "drift">>): Edit {
  const hit = (id: string) => ids === "all" || ids.has(id);
  return {
    ...e,
    clips: e.clips.map((c) => (hit(c.id) ? { ...c, ...p } : c)),
    covers: e.covers.map((c) => (hit(c.id) ? { ...c, ...p } : c)),
  };
}

/** Play another part of a song from the same moment of the film. The last song
 *  runs on to its own end; one with a song after it keeps its length. */
export function slipSong(e: Edit, id: string, inS: number): Edit {
  const last = placeSongs(e).at(-1)?.item.id === id;
  return {
    ...e,
    songs: e.songs.map((s) => {
      if (s.id !== id) return s;
      const from = clamp(inS, 0, Math.max(0, s.duration - MIN_S));
      return { ...s, inS: from, outS: last ? s.duration : Math.min(s.duration, from + lengthOf(s)) };
    }),
  };
}

export function patchSong(e: Edit, id: string, p: Partial<Pick<Song, "volume" | "fadeOut">>): Edit {
  return { ...e, songs: e.songs.map((s) => (s.id === id ? { ...s, ...p } : s)) };
}

/** The file turned out shorter than its header said. */
export function setDuration(e: Edit, path: string, duration: number): Edit {
  const fix = <T extends Clip>(c: T): T => {
    if (c.path !== path || c.still || Math.abs(c.duration - duration) < 0.005) return c;
    const outS = Math.min(c.outS, duration);
    return { ...c, duration, outS: Math.max(outS, Math.min(c.inS + MIN_S, duration)), inS: Math.min(c.inS, Math.max(0, duration - MIN_S)) };
  };
  const clips = e.clips.map(fix);
  const covers = e.covers.map(fix);
  if (clips.every((c, i) => c === e.clips[i]) && covers.every((c, i) => c === e.covers[i])) return e;
  return settle({ ...e, clips, covers }, e);
}

// ── the film, as the player and the export read it ─────────────────────────

/** One stretch of picture: `clip` from `inS` to `outS`, shown from `start`. */
export type Picture = { clip: Clip; cover: boolean; start: number; end: number; inS: number; outS: number };

export function pictures(e: Edit): Picture[] {
  const film = filmLength(e);
  const covers = placeCovers(e);
  const out: Picture[] = [];
  const push = (clip: Clip, cover: boolean, from: number, to: number, itemStart: number) => {
    if (to - from < 1e-4) return;
    const inS = clip.inS + (from - itemStart);
    const last = out[out.length - 1];
    // Two pieces that simply continue (a split nobody used) are one.
    if (
      last &&
      last.clip.path === clip.path &&
      Math.abs(last.outS - inS) < 1e-4 &&
      last.clip.cropX === clip.cropX &&
      last.clip.cropY === clip.cropY &&
      last.clip.zoom === clip.zoom &&
      !last.clip.drift === !clip.drift &&
      sameLook(last.clip.look, clip.look)
    ) {
      last.end = to;
      last.outS = inS + (to - from);
      return;
    }
    out.push({ clip, cover, start: from, end: to, inS, outS: inS + (to - from) });
  };
  for (const p of placeClips(e)) {
    let t = p.start;
    for (const c of covers) {
      const from = Math.max(t, c.start);
      const to = Math.min(p.end, c.end, film);
      if (to <= from) continue;
      push(p.item, false, t, from, p.start);
      push(c.item, true, from, to, c.start);
      t = to;
    }
    push(p.item, false, t, p.end, p.start);
  }
  return out;
}

export type Sound = { path: string; inS: number; outS: number; at: number; volume: number; fadeOut: number; kind: "clip" | "cover" | "song" };

/** Every piece of sound in the film. Silent ones are left out. */
export function sounds(e: Edit): Sound[] {
  const film = filmLength(e);
  const out: Sound[] = [];
  const push = (s: Sound) => {
    if (s.volume < 0.001 || s.outS - s.inS < 0.01) return;
    const last = out[out.length - 1];
    if (last && last.kind === s.kind && last.path === s.path && last.volume === s.volume && Math.abs(last.outS - s.inS) < 1e-4 && Math.abs(last.at + last.outS - last.inS - s.at) < 1e-4) {
      last.outS = s.outS;
      return;
    }
    out.push(s);
  };
  for (const p of placeClips(e)) if (!p.item.still) push({ path: p.item.path, inS: p.item.inS, outS: p.item.outS, at: p.start, volume: p.item.volume * e.clipSound, fadeOut: 0, kind: "clip" });
  for (const p of placeCovers(e)) if (!p.item.still) push({ path: p.item.path, inS: p.item.inS, outS: p.item.inS + Math.min(film, p.end) - p.start, at: p.start, volume: p.item.volume * e.clipSound, fadeOut: 0, kind: "cover" });
  for (const p of placeSongs(e)) {
    if (p.start >= film) continue;
    push({ path: p.item.path, inS: p.item.inS, outS: p.item.inS + Math.min(film, p.end) - p.start, at: p.start, volume: p.item.volume, fadeOut: p.item.fadeOut, kind: "song" });
  }
  return out;
}

/** Does every clip play with its own sound as recorded, and nothing else? */
export const soundUntouched = (e: Edit) => !e.songs.length && !e.covers.length && e.clipSound === 1 && e.clips.every((c) => c.volume === 1 && !c.still);

// ── saving ─────────────────────────────────────────────────────────────────

export type Saved = { v: 2; edit: Edit };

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
export function fromV1(s: SavedV1): Edit {
  const look: Look = { preset: s.look, amount: s.lookIntensity ?? 1, adj: { ...NEUTRAL, ...s.adjustments } };
  const old = (s.clips ?? []).filter((c) => c.outS - c.inS > 0.01);
  const marks = [...new Set(old.flatMap((c) => [c.start, c.start + c.outS - c.inS]))].sort((a, b) => a - b);
  const clips: Clip[] = [];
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
  let edit: Edit = { ...EMPTY, clips: clips.filter((c) => lengthOf(c) >= 0.02), shape: V1_SHAPES[s.preset] ?? "portrait", clipSound: s.keepSourceAudio === false ? 0 : 1 };
  for (const a of [...(s.audio ?? [])].sort((x, y) => x.start - y.start)) {
    edit = { ...edit, songs: [...edit.songs, { id: newId(), path: a.path, name: a.name, start: a.start, inS: 0, outS: a.duration, duration: a.duration, volume: 1, fadeOut: 1 }] };
  }
  return edit.songs.length ? moveSong(edit, "", 0) : edit;
}

/** Whatever was saved, as an edit that keeps the rules; null when it can't be
 *  read. */
export function load(raw: unknown): Edit | null {
  const s = raw as Saved | SavedV1 | null;
  if (!s || typeof s !== "object") return null;
  if (s.v === 1) return Array.isArray(s.clips) ? fromV1(s) : null;
  if (s.v !== 2 || !Array.isArray(s.edit?.clips)) return null;
  const good = (c: { path?: unknown; inS?: unknown; outS?: unknown }) => typeof c?.path === "string" && Number.isFinite(c.inS) && Number.isFinite(c.outS) && (c.outS as number) > (c.inS as number);
  const clip = <T extends Clip>(c: T): T => ({ ...c, look: c.look?.adj ? { ...c.look, adj: { ...NEUTRAL, ...c.look.adj } } : PLAIN });
  const e: Edit = {
    clips: s.edit.clips.filter(good).map(clip),
    covers: (s.edit.covers ?? []).filter(good).map(clip),
    songs: (s.edit.songs ?? []).filter(good),
    shape: s.edit.shape in SHAPES ? s.edit.shape : "portrait",
    clipSound: Number.isFinite(s.edit.clipSound) ? clamp(s.edit.clipSound, 0, 1) : 1,
  };
  return settle(e, e);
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
