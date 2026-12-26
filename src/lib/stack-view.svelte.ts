// The stacks among the open files: which are folded, what stands for them, and
// which files an action means. The rules themselves are in stacks.ts.
import { api } from "$lib/api";
import { saves } from "$lib/saves.svelte";
import { origins } from "$lib/origins.svelte";
import { settings } from "$lib/settings.svelte";
import { coverOf, expandTargets, findStacks, ownFiles, partlyRejected, theRest, twins, unitsOf, withVideos, type Stack, type StackEntry } from "$lib/stacks";
import type { MediaItem } from "$lib/types";

/** A stack as far as the filters let it through: two files or more. */
export interface Shown {
  stack: Stack;
  items: MediaItem[];
  burst: boolean;
}

/** What a tile says about its stack. */
export interface StackTile {
  shown: Shown;
  folded: boolean;
  /** Its place in the open row of tiles. */
  first: boolean;
  last: boolean;
}

/** Which file stands for each of some stacks, as text: "3:1,8:4" = the fourth
 *  stack shows its second file. In groups, so that a mark on one photo doesn't
 *  look through every stack; as text, so that nothing is laid out again unless a
 *  cover really changed. */
class Covers {
  constructor(
    private at: number,
    private list: Shown[],
  ) {}
  text = $derived.by(() => {
    let out = "";
    this.list.forEach((s, k) => {
      const j = s.items.indexOf(coverOf(s.items, s.burst));
      if (j > 0) out += `${this.at + k}:${j},`;
    });
    return out;
  });
}

class StackView {
  /** What passes the filters, in its order; the page says. */
  source = $state.raw<() => { items: MediaItem[]; off: boolean }>(() => ({ items: [], off: true }));

  /** The open files as they were listed. */
  private files = $state.raw<MediaItem[]>([]);
  private apart = $state.raw<ReadonlySet<string>>(new Set());
  /** The files of the stacks that are the other way round than the rest. Files,
   *  not stacks: a burst whose first frame is deleted is still the one you opened. */
  private flipped = $state.raw<ReadonlySet<string>>(new Set());

  /** A folder was opened or read again. */
  open(files: MediaItem[], keep: boolean) {
    this.files = files;
    this.apart = new Set(files.filter((f) => f.apart).map((f) => f.path));
    if (!keep) this.flipped = new Set();
  }

  /** Clips that were just exported from videos that are listed. */
  add(more: MediaItem[]) {
    this.files = [...this.files, ...more];
  }

  // ── which files belong together ───────────────────────────────────────────

  private units = $derived(unitsOf(this.files.filter((f) => !f.missing), this.apart));
  /** Camera and time per file. A folder seen for the first time is read for a
   *  while, a few hundred files at a time: bursts join every few seconds then,
   *  not at each of them, or the tiles would keep moving under your hands. */
  private kept: { files: unknown; at: number; shots: typeof origins.shots } | null = null;
  private shots = $derived.by(() => {
    const { shots, reading } = origins;
    const { files } = this;
    const now = performance.now();
    if (!reading || this.kept?.files !== files || now - this.kept.at > 5000) this.kept = { files, at: now, shots };
    return this.kept.shots;
  });
  private stackOf = $derived.by(() => {
    const out = new Map<string, { stack: Stack; at: number }>();
    for (const stack of findStacks(this.units, this.shots)) stack.entries.forEach((e, at) => out.set(e.path, { stack, at }));
    return out;
  });

  /** The stacks those files are in now. In doubt a stack is open: an action on a
   *  folded one goes to all of it. */
  private turned = $derived.by(() => {
    const out = new Set<Stack>();
    for (const p of this.flipped) {
      const stack = this.stackOf.get(p)?.stack;
      if (stack && (this.allFolded || stack.entries.every((e) => this.flipped.has(e.path)))) out.add(stack);
    }
    return out;
  });

  private list = $derived.by(() => {
    const { items, off } = this.source();
    if (off || !this.stackOf.size) return [];
    const by = new Map<Stack, { it: MediaItem; at: number }[]>();
    for (const it of items) {
      const s = this.stackOf.get(it.path);
      if (!s) continue;
      const row = { it, at: s.at };
      const list = by.get(s.stack);
      if (list) list.push(row);
      else by.set(s.stack, [row]);
    }
    const out: Shown[] = [];
    for (const [stack, rows] of by) {
      const shown = withVideos(rows.sort((a, b) => a.at - b.at).map((r) => r.it));
      if (shown.length < 2) continue; // the filters hide the others
      out.push({ stack, items: shown, burst: stack.kinds[0] === "Burst" });
    }
    return out;
  });
  private byPath = $derived.by(() => {
    const out = new Map<string, Shown>();
    for (const s of this.list) for (const it of s.items) out.set(it.path, s);
    return out;
  });
  count = $derived(this.list.length);

  // ── the tiles ─────────────────────────────────────────────────────────────

  private covers = $derived.by(() => {
    const out: Covers[] = [];
    for (let i = 0; i < this.list.length; i += 200) out.push(new Covers(i, this.list.slice(i, i + 200)));
    return out;
  });
  private coverText = $derived(this.covers.map((c) => c.text).join(""));
  private coverAt = $derived.by(() => {
    const out = new Map<Shown, number>();
    for (const pair of this.coverText.split(",")) {
      const [k, j] = pair.split(":").map(Number);
      if (pair && this.list[k]) out.set(this.list[k], j);
    }
    return out;
  });
  cover(s: Shown): MediaItem {
    return s.items[this.coverAt.get(s) ?? 0];
  }

  /** What is on screen, stacks still whole. One stands where its first file (the
   *  RAW, the original) sorts: going by whichever came first put a RAW pair in
   *  the middle of the photos, and an old shot under today because its export
   *  was new. Kept apart from `view`, so that folding one stack among 20,000
   *  files doesn't look at every file again. */
  private rows = $derived.by(() => {
    const { items } = this.source();
    if (!this.list.length) return null;
    const out: { it: MediaItem; s?: Shown }[] = [];
    for (const it of items) {
      const path = it.path;
      const s = this.byPath.get(path);
      if (!s) out.push({ it });
      else if (s.items[0].path === path) out.push({ it, s });
    }
    return out;
  });
  /** The files on screen: a folded stack is its cover, an open one its files
   *  side by side. */
  view = $derived.by(() => {
    if (!this.rows) return this.source().items;
    const { allFolded, turned } = this;
    const out: MediaItem[] = [];
    for (const { it, s } of this.rows) {
      if (!s) out.push(it);
      else if (allFolded !== turned.has(s.stack)) out.push(this.cover(s));
      else out.push(...s.items);
    }
    return out;
  });
  /** Files that folding hides. */
  hidden = $derived.by(() => this.source().items.length - this.view.length);

  /** The stack a file is in, if it is in one. */
  of(path: string | null | undefined): Shown | undefined {
    return path ? this.byPath.get(path) : undefined;
  }
  tile(path: string): StackTile | undefined {
    const shown = this.byPath.get(path);
    if (!shown) return undefined;
    const folded = this.folded(shown);
    return { shown, folded, first: folded || shown.items[0].path === path, last: folded || shown.items[shown.items.length - 1].path === path };
  }
  entry(path: string): StackEntry | undefined {
    const s = this.stackOf.get(path);
    return s?.stack.entries[s.at];
  }

  /** THE rule: a folded stack is one thing, so an action on it means all of it,
   *  except the clips made of its video. */
  expand(chosen: readonly MediaItem[]): MediaItem[] {
    return expandTargets(chosen, this.stateOf);
  }
  private stateOf = (path: string) => {
    const s = this.byPath.get(path);
    return s && { folded: this.folded(s), items: s.items };
  };
  /** The files a tile stands for: itself, or all of a folded stack, clips too. Not
   *  for actions: for a selection. */
  filesOf = (tile: MediaItem): readonly MediaItem[] => {
    const s = this.byPath.get(tile.path);
    return s && this.folded(s) ? s.items : [tile];
  };

  // ── folding ───────────────────────────────────────────────────────────────

  get allFolded(): boolean {
    return settings.s.relatedMode === "collapsed";
  }
  folded(s: Shown): boolean {
    return this.allFolded !== this.turned.has(s.stack);
  }
  toggle(s: Shown) {
    const next = new Set(this.flipped);
    const back = this.turned.has(s.stack);
    for (const { path } of s.stack.entries) {
      if (back) next.delete(path);
      else next.add(path);
    }
    this.flipped = next;
  }
  fold(all: boolean) {
    this.flipped = new Set();
    settings.set({ relatedMode: all ? "collapsed" : "expanded" });
  }

  // ── the rest of a burst; taken apart for good ─────────────────────────────

  /** The files for an export: each photo once, not its RAW and its JPEG. */
  once(files: readonly MediaItem[]): MediaItem[] {
    const all = new Set(files.map((i) => i.path));
    const out = new Set<string>();
    for (const s of new Set(files.map((i) => this.byPath.get(i.path)))) if (s && this.folded(s)) for (const p of twins(s.stack, s.items.filter((i) => all.has(i.path)))) out.add(p);
    return files.filter((i) => !out.has(i.path));
  }

  /** The shown files to reject when `path` is the one to keep. Never clips made
   *  of a video, and none at all when `path` is such a clip. */
  rest(path: string): MediaItem[] {
    const s = this.byPath.get(path);
    const own = s ? ownFiles(s.items) : [];
    if (!s || !own.some((i) => i.path === path)) return [];
    const out = new Set(theRest(s.stack, path));
    return own.filter((i) => out.has(i.path));
  }

  isApart(path: string): boolean {
    return this.apart.has(path);
  }
  /** With its whole stack, or back into it with the files it would stack with. */
  async setApart(path: string, apart: boolean): Promise<boolean> {
    let paths = [path];
    if (apart) paths = this.stackOf.get(path)?.stack.entries.map((e) => e.path) ?? paths;
    else {
      const all = findStacks(unitsOf(this.files.filter((f) => !f.missing), new Set()), this.shots);
      paths = all.find((s) => s.entries.some((e) => e.path === path))?.entries.map((e) => e.path) ?? paths;
    }
    const was = paths.map((p) => this.apart.has(p));
    const show = (to: { path: string; value: unknown }[]) => {
      const next = new Set(this.apart);
      for (const t of to) {
        if (t.value) next.add(t.path);
        else next.delete(t.path);
      }
      this.apart = next;
    };
    saves.on("apart", show);
    show(paths.map((path) => ({ path, value: apart })));
    return saves.put("apart", paths, paths.map(() => apart), was, (all) => api.setApart(all, apart));
  }
}

export const stacks = new StackView();
export { partlyRejected };
