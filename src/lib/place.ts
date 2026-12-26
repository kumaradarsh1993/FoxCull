// Your place in a folder, and what is selected: which tile you are on, which are
// selected with it, and so which files a mark, an edit or a delete goes to.
//
// THE rule: an action goes to the tiles that show as selected at that moment, or
// to the one you are on. Never to a file that isn't on screen. It holds because
// - the tile you are on is always one of the selected ones, and
// - what leaves the list (a filter, a delete, another folder) leaves the selection.
//
// Pure: lists in, a choice out. The page keeps the choice; which files a tile
// stands for (a folded stack: all of its files) it says itself.
// scripts/check-targets.mjs plays random sessions against it.

type Has = { readonly path: string };
/** The files a tile stands for: itself, or all of a folded stack. */
type Files<T> = (tile: T) => readonly T[];

export interface Choice {
  /** The tile you are on: a number in the list on screen. */
  at: number;
  /** The files that were selected. A tile is selected when one of its files is. */
  picked: ReadonlySet<string>;
  /** Where Shift+click counts from. */
  anchor: string | null;
}
const NOTHING: Choice = { at: 0, picked: new Set(), anchor: null };

/** Is this tile selected? A stack's cover can change under a selection. */
export function isPicked<T extends Has>(tile: T, picked: ReadonlySet<string>, files: Files<T>): boolean {
  return picked.has(tile.path) || (picked.size > 0 && files(tile).some((f) => picked.has(f.path)));
}

/** The tiles an action goes to. */
export function aimedAt<T extends Has>(view: readonly T[], c: Choice, files: Files<T>): T[] {
  const here = view[Math.min(c.at, view.length - 1)];
  if (!here) return [];
  if (c.picked.size < 2) return [here];
  const all = view.filter((t) => isPicked(t, c.picked, files));
  return all.length ? all : [here];
}

// ── choosing ────────────────────────────────────────────────────────────────

/** This tile alone. */
export function only<T extends Has>(view: readonly T[], at: number): Choice {
  const i = Math.max(0, Math.min(at, view.length - 1));
  return view[i] ? { at: i, picked: new Set([view[i].path]), anchor: view[i].path } : NOTHING;
}

/** Shift+click or Shift+arrow: from the anchor to here; `add`: with what was
 *  selected before. */
export function reach<T extends Has>(view: readonly T[], c: Choice, to: number, files: Files<T>, add = false): Choice {
  const i = Math.max(0, Math.min(to, view.length - 1));
  if (!view[i]) return NOTHING;
  let from = c.anchor === null ? -1 : view.findIndex((t) => t.path === c.anchor || files(t).some((f) => f.path === c.anchor));
  if (from < 0) from = Math.max(0, Math.min(c.at, view.length - 1));
  const picked = new Set(add ? c.picked : []);
  for (const t of view.slice(Math.min(from, i), Math.max(from, i) + 1)) picked.add(t.path);
  return { at: i, picked, anchor: view[from].path };
}

/** Ctrl+click: in, or out again. Taking the tile you are on out of a selection
 *  puts you on the next one that is left in it: the click said "not this one". */
export function toggle<T extends Has>(view: readonly T[], c: Choice, i: number, files: Files<T>): Choice {
  const tile = view[i];
  if (!tile) return c;
  if (isPicked(tile, c.picked, files)) return without(view, c, [tile], files, i);
  return { at: i, picked: new Set(c.picked).add(tile.path), anchor: tile.path };
}

/** Tiles `start` to `start + n` in or out: the tick beside a heading. */
export function section<T extends Has>(view: readonly T[], c: Choice, start: number, n: number, on: boolean, files: Files<T>): Choice {
  const tiles = view.slice(start, start + n);
  if (!tiles.length) return c;
  if (!on) return without(view, c, tiles, files, start);
  // One selected photo is just the one you're on.
  const picked = new Set(c.picked.size < 2 ? [] : c.picked);
  for (const t of tiles) picked.add(t.path);
  return { at: start, picked, anchor: tiles[0].path };
}

/** Exactly these files. You stay where you are if that is one of them. */
export function these<T extends Has>(view: readonly T[], c: Choice, paths: Iterable<string>, files: Files<T>): Choice {
  const wanted = new Set(paths);
  const on = view.flatMap((t, i) => (isPicked(t, wanted, files) ? [i] : []));
  if (!on.length) return c;
  const at = isPicked(view[c.at] ?? view[on[0]], wanted, files) && view[c.at] ? c.at : on[0];
  return { at, picked: wanted, anchor: view[at].path };
}

function without<T extends Has>(view: readonly T[], c: Choice, tiles: readonly T[], files: Files<T>, from: number): Choice {
  const picked = new Set(c.picked);
  for (const t of tiles) for (const f of files(t)) picked.delete(f.path);
  const left = (i: number) => !!view[i] && isPicked(view[i], picked, files);
  let at = left(c.at) ? c.at : -1;
  for (let i = from; at < 0 && i < view.length; i++) if (left(i)) at = i;
  for (let i = from; at < 0 && i >= 0; i--) if (left(i)) at = i;
  // The last one can't be taken out: there is always one you are on.
  return at < 0 ? only(view, from) : { at, picked, anchor: view[at].path };
}

// ── the list changes under you ──────────────────────────────────────────────

/** Where to be in a new list, having been at number `at` of `was`: on the same
 *  photo; if that one is gone, on the next that is still there; then on the one
 *  before it. `tileOf`: a file's tile in the new list. -1 = nothing in common. */
export function follow(was: readonly Has[], at: number, tileOf: (path: string) => number): number {
  for (let i = at; i < was.length; i++) {
    const j = tileOf(was[i].path);
    if (j >= 0) return j;
  }
  for (let i = Math.min(at, was.length) - 1; i >= 0; i--) {
    const j = tileOf(was[i].path);
    if (j >= 0) return j;
  }
  return -1;
}

export class Place<T extends Has> {
  /** The list the choice was made in. */
  private was: readonly T[] = [];
  /** Somebody chose the place. In a folder just opened the top stays the top while
   *  capture times come in and sort it again. */
  private chosen = false;
  /** Where the culling was when a review of the rejects or picks began. */
  private before: { was: readonly T[]; at: number } | null = null;
  private reviewing = false;
  /** The tiles that showed as selected, by the file that stood for them: not always
   *  the one that was clicked, a stack's cover changes with its marks. */
  private lit: string[] = [];

  constructor(private files: Files<T>) {}

  /** `c` was chosen in `view`, the list as it is now. */
  chose(c: Choice, view: readonly T[]) {
    this.chosen = true;
    this.keep(c, view);
  }
  private keep(c: Choice, view: readonly T[]): Choice {
    this.was = view;
    this.lit = c.picked.size > 1 ? view.filter((t) => isPicked(t, c.picked, this.files)).map((t) => t.path) : [];
    return c;
  }

  /** The list on screen is `now`. `reviewing`: only rejects or picks. The answer's
   *  `show`: bring the place into view. */
  changed(c: Choice, now: readonly T[], reviewing: boolean): { choice: Choice; show: boolean } {
    const was = this.was;
    if (reviewing && !this.reviewing) this.before = { was, at: c.at };
    this.reviewing = reviewing;
    if (!now.length || now === was) return { choice: c, show: false }; // nothing to be on: the old place is still good
    const choice = this.keep(this.chosen || c.picked.size > 1 ? this.go(c, now) : only(now, c.at), now);
    if (!reviewing) this.before = null;
    // Not when only the order changed: capture times come in while you are looking
    // somewhere else.
    return { choice, show: this.chosen && now.length !== was.length };
  }

  /** A folder was read. `again`: the one that is on screen, so you stay where you
   *  are, with what is selected. `path`: the photo to be on instead; `index`: else
   *  this one, in another folder. */
  opened(c: Choice, now: readonly T[], o: { again: boolean; path?: string | null; index?: number; reviewing: boolean }): Choice {
    const asked = o.path ? now.findIndex((t) => t.path === o.path || this.files(t).some((f) => f.path === o.path)) : -1;
    const choice = this.keep(o.again ? this.go(c, now, asked) : only(now, asked >= 0 ? asked : (o.index ?? 0)), now);
    this.chosen = asked >= 0 || (o.again && this.chosen);
    this.reviewing = o.reviewing;
    if (!o.again || !o.reviewing) this.before = null;
    return choice;
  }

  /** The same choice in another list, without what isn't there any more. When
   *  nothing of a selection is left: `instead`, or where you were. */
  private go(c: Choice, now: readonly T[], instead = -1): Choice {
    if (!now.length) return NOTHING;
    const here = this.was[c.at];
    let index: Map<string, number> | null = null;
    const tileOf = (path: string) => {
      if (!index) {
        index = new Map();
        for (let i = 0; i < now.length; i++) for (const f of this.files(now[i])) index.set(f.path, i);
      }
      return index.get(path) ?? -1;
    };
    if (c.picked.size > 1) {
      const picked = new Set([...c.picked, ...this.lit].filter((p) => tileOf(p) >= 0));
      if (picked.size) {
        const tiles = new Set([...picked].map(tileOf));
        let at = follow(this.was, c.at, (p) => (tiles.has(tileOf(p)) ? tileOf(p) : -1));
        if (at < 0) at = Math.min(...tiles);
        return { at, picked, anchor: c.anchor !== null && tiles.has(tileOf(c.anchor)) ? c.anchor : now[at].path };
      }
    }
    if (instead >= 0) return only(now, instead);
    if (here && now[c.at]?.path === here.path) return only(now, c.at);
    let at = follow(this.was, c.at, tileOf);
    if (at < 0 && this.before) at = follow(this.before.was, this.before.at, tileOf);
    return only(now, at < 0 ? c.at : at);
  }
}
