// A film as the file the Edit window keeps (Rust: films.rs writes it). Only
// paths, times and settings: every file and every look is written once and
// pointed at, defaults are left out, so sixty clips come to about 9 KB.
// No Svelte and no Tauri: scripts/check-edit-model.mjs opens what it writes.
import type { MediaProbe } from "../types";
import { EMPTY, PLAIN, SHAPES, filmLength, load, newId, pictures, type Clip, type Edit, type Look, type ShapeId, type Song } from "./model";

/** Where you were in it. Kept with the film, but no part of undo. */
export type FilmView = {
  t: number;
  sel: string[];
  /** Pixels a second on the timeline; null = the whole film fits. */
  zoom: number | null;
  scroll: number;
};
/** What is known about a file, so opening a film doesn't read them all again. */
export type FileFacts = { size: number; mtime: number; probe: MediaProbe | null };

export type Film = {
  id: string;
  name: string;
  /** Typed by hand; else it follows the first clip. */
  named: boolean;
  created: number;
  edited: number;
  edit: Edit;
  view: FilmView;
  files: Record<string, FileFacts>;
};

const START: FilmView = { t: 0, sel: [], zoom: null, scroll: 0 };
export function newFilm(edit: Edit = EMPTY, now = Date.now()): Film {
  return { id: newId(), name: "New film", named: false, created: now, edited: now, edit, view: START, files: {} };
}

type FileRow = { p: string; n: string; d: number; s?: number; m?: number; i?: Partial<MediaProbe> };
type ClipRow = { i: string; f: number; a: number; b: number; x?: number; y?: number; z?: number; l?: number; v?: number; still?: 1; drift?: 1 };
type CoverRow = ClipRow & { on: string; at: number };
type SongRow = { i: string; f: number; at: number; a: number; b: number; v?: number; o?: number };

const r = (n: number) => Math.round(n * 1e5) / 1e5;
/** Leave out what is what it would be anyway. */
const but = (n: number, usual: number) => (Math.abs(n - usual) < 1e-6 ? undefined : r(n));

export function pack(f: Film): string {
  const e = f.edit;
  const files: FileRow[] = [];
  const at = new Map<string, number>();
  const file = (x: { path: string; name: string; duration: number }) => {
    const had = at.get(x.path);
    if (had != null) return had;
    const k = f.files[x.path];
    const p = k?.probe;
    files.push({ p: x.path, n: x.name, d: r(x.duration), s: k?.size, m: k?.mtime, i: p?.width ? { width: p.width, height: p.height, fps: r(p.fps), codec: p.codec, hdr: p.hdr, audio: p.audio, captured: p.captured } : undefined });
    at.set(x.path, files.length - 1);
    return files.length - 1;
  };
  const looks: Look[] = [];
  const look = (l: Look) => {
    if (l === PLAIN || (!l.preset && JSON.stringify(l.adj) === JSON.stringify(PLAIN.adj))) return undefined;
    const key = JSON.stringify(l);
    const i = looks.findIndex((x) => JSON.stringify(x) === key);
    return i >= 0 ? i : looks.push(l) - 1;
  };
  const clip = (c: Clip): ClipRow => ({
    i: c.id,
    f: file(c),
    a: r(c.inS),
    b: r(c.outS),
    x: but(c.cropX, 0.5),
    y: but(c.cropY, 0.5),
    z: but(c.zoom, 1),
    l: look(c.look),
    v: but(c.volume, 1),
    ...(c.still ? { still: 1 as const } : {}),
    ...(c.drift ? { drift: 1 as const } : {}),
  });
  const body = {
    clips: e.clips.map(clip),
    covers: e.covers.map((c): CoverRow => ({ ...clip(c), on: c.anchor, at: r(c.at) })),
    songs: e.songs.map((s): SongRow => ({ i: s.id, f: file(s), at: r(s.start), a: r(s.inS), b: r(s.outS), v: but(s.volume, 1), o: but(s.fadeOut, 1) })),
  };
  return JSON.stringify({
    v: 3,
    id: f.id,
    name: f.name,
    named: f.named,
    created: f.created,
    edited: f.edited,
    // For the list of films, which reads nothing else.
    head: { clips: e.clips.length, seconds: r(filmLength(e)) },
    shape: e.shape,
    sound: but(e.clipSound, 1),
    files,
    looks,
    ...body,
    view: { ...f.view, t: r(f.view.t), scroll: Math.round(f.view.scroll) },
  });
}

/** A film from its file, whatever version wrote it. null = it can't be read
 *  here (broken, or from a newer FoxCull). */
export function unpack(raw: unknown): Film | null {
  const o = raw as Record<string, unknown> | null;
  if (!o || typeof o !== "object") return null;
  if (o.v === 1 || o.v === 2) {
    const edit = load(o);
    return edit && newFilm(edit);
  }
  if (o.v !== 3 || !Array.isArray(o.files) || !Array.isArray(o.clips)) return null;
  const files = o.files as FileRow[];
  const looks = ((o.looks as Look[]) ?? []).map((l) => (l?.adj ? l : PLAIN));
  const num = (n: unknown, usual: number) => (typeof n === "number" && Number.isFinite(n) ? n : usual);
  const clip = (c: ClipRow): Clip => ({
    id: c.i,
    path: files[c.f]?.p,
    name: files[c.f]?.n,
    inS: c.a,
    outS: c.b,
    duration: Math.max(num(files[c.f]?.d, 0), c.b),
    cropX: num(c.x, 0.5),
    cropY: num(c.y, 0.5),
    zoom: num(c.z, 1),
    look: looks[c.l ?? -1] ?? PLAIN,
    volume: num(c.v, 1),
    ...(c.still ? { still: true } : {}),
    ...(c.drift ? { drift: true } : {}),
  });
  const edit = load({
    v: 2,
    edit: {
      clips: (o.clips as ClipRow[]).map(clip),
      covers: ((o.covers as CoverRow[]) ?? []).map((c) => ({ ...clip(c), anchor: c.on, at: num(c.at, 0) })),
      songs: ((o.songs as SongRow[]) ?? []).map((s): Song => ({ id: s.i, path: files[s.f]?.p, name: files[s.f]?.n, start: num(s.at, 0), inS: s.a, outS: s.b, duration: Math.max(num(files[s.f]?.d, 0), s.b), volume: num(s.v, 1), fadeOut: num(s.o, 1) })),
      shape: (o.shape as string) in SHAPES ? (o.shape as ShapeId) : "portrait",
      clipSound: num(o.sound, 1),
    },
  });
  if (!edit) return null;
  const view = (o.view ?? {}) as Partial<FilmView>;
  return {
    id: String(o.id),
    name: String(o.name ?? "Film"),
    named: !!o.named,
    created: num(o.created, 0),
    edited: num(o.edited, 0),
    edit,
    view: { t: num(view.t, 0), sel: Array.isArray(view.sel) ? view.sel.map(String) : [], zoom: typeof view.zoom === "number" ? view.zoom : null, scroll: num(view.scroll, 0) },
    files: Object.fromEntries(
      files.map((x) => [x.p, { size: num(x.s, 0), mtime: num(x.m, 0), probe: x.i?.width ? ({ duration: x.d, camera: null, captured: null, codec: null, hdr: false, fps: 0, ...x.i } as MediaProbe) : null }]),
    ),
  };
}

/** The same film with other files: paths moved, or found again. */
export function repath(e: Edit, pairs: [string, string][], same: (a: string, b: string) => boolean): Edit {
  let hit = false;
  const fix = <T extends { path: string; name: string }>(x: T): T => {
    const to = pairs.find(([from]) => same(from, x.path))?.[1];
    if (!to) return x;
    hit = true;
    return { ...x, path: to, name: to.split(/[\\/]/).pop() ?? to };
  };
  const next = { ...e, clips: e.clips.map(fix), covers: e.covers.map(fix), songs: e.songs.map(fix) };
  return hit ? next : e;
}

// ── its name ───────────────────────────────────────────────────────────────

/** Folder names that say nothing about what was filmed. */
const DULL = /^(dcim|\d{3}[a-z_]{2,6}|dji_?\d+|camera( ?\d+)?|camera uploads?|video(s| clips)?|clips?|photos?|pictures|images|movies|media|downloads?|desktop|raw|exports?|new folder.*|untitled.*|misc|\d{1,3}|[a-z]:)$/i;
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** "Goa 2025" from the folder of the first clip, or the day it was filmed.
 *  A second film of the same name gets a number. */
export function filmName(path: string, when: number | null, taken: string[] = []): string {
  const parts = path.split(/[\\/]/).filter(Boolean).slice(0, -1);
  const folder = parts.reverse().slice(0, 3).find((p) => !DULL.test(p.trim()) && !/^volumes$/i.test(p));
  const day = when ? new Date(when * 1000) : null;
  const base = folder?.trim() || (day ? `${day.getDate()} ${MONTHS[day.getMonth()]} ${day.getFullYear()}` : "New film");
  const used = new Set(taken.map((t) => t.toLowerCase()));
  if (!used.has(base.toLowerCase())) return base;
  for (let n = 2; ; n++) if (!used.has(`${base} ${n}`.toLowerCase())) return `${base} ${n}`;
}

export const firstPath = (e: Edit) => pictures(e)[0]?.clip.path ?? e.songs[0]?.path ?? "";
