// Saving marks, so that what is on screen is what is saved.
//
// A mark shows at once and is saved right after it. When that save fails (the
// catalog is in use by another program, the drive went away, it is full), it is
// tried again quietly for a few seconds. If it still fails, the mark on screen
// goes back to what is saved, and one line says so until it is dealt with, with
// "Try again" (StatusLine.svelte). It used to stay on screen, unsaved, without
// a word.
//
// Saves go one after another: two marks on one photo must not arrive in the
// wrong order, and a second try must not undo a later mark.
//
// Not only marks: Develop settings, in and out points, stacks taken apart and
// event covers are saved here too. Each kind says with `on` how it goes back.

import { api } from "$lib/api";
import type { MediaItem } from "$lib/types";

export type Mark = "rating" | "label" | "flag" | "tags" | "events";
export type Field = Mark | "develop" | "segments" | "apart" | "cover";
type Value = unknown;

/** What a line about unsaved changes calls them. */
const KINDS: Partial<Record<Field, "edits" | "cuts" | "stacks" | "cover">> = { develop: "edits", segments: "cuts", apart: "stacks", cover: "cover" };
export type Kind = "marks" | "edits" | "cuts" | "stacks" | "cover" | "changes";

/** A photo, as far as saving goes. */
export type Marked = { path: string } & { [F in Mark]?: MediaItem[F] };
export interface Shown {
  path: string;
  field: Field;
  value: Value;
}

interface Op {
  field: Field;
  /** The drive it is for: the same path means another photo elsewhere. */
  root: string;
  paths: string[];
  want: Value[];
  /** Saves them for `paths`: those of its photos that weren't marked anew. */
  run: (paths: string[]) => Promise<unknown>;
  done: (ok: boolean) => void;
}

/** How long a save is tried again without a word. The catalog itself already
 *  waits up to five seconds for another program. */
const QUIET_MS = 5000;
const PAUSES = [300, 700, 1500, 2500];
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const copy = <T>(v: T): T => (Array.isArray(v) ? ([...v] as T) : v);
const shownOf = (o: Op): Shown[] => o.paths.map((path, i) => ({ path, field: o.field, value: copy(o.want[i]) }));

export class Saves {
  /** Marks that couldn't be saved and were taken back: how many files, and why
   *  ("Drive E: isn't connected"). Null when all is well. */
  trouble = $state<{ what: Kind; files: number; why: string; trying: boolean } | null>(null);
  /** Puts marks on the photos on screen, as far as they are there. Set by the
   *  library. */
  show: (to: Shown[]) => void = () => {};
  /** Called after something was taken back, and is on screen as it was. */
  tookBack: (to: Shown[]) => void = () => {};
  /** The open drive takes nothing (and he has been told). Set by the library. */
  blocked: () => boolean = () => false;
  /** Another folder is being opened: what is still on screen may be another drive's
   *  than the catalog. Set by the library. */
  opening: () => boolean = () => false;
  /** Something is on its way: closing now would lose it. */
  waiting = $state(false);
  /** Called before the first save goes out, not after: with a catalog that is locked
   *  the app hears nothing more until that save has given up. Set by the library. */
  leaves: () => void = () => {};
  /** How the other kinds go back on screen. */
  private shows = new Map<Field, (to: Shown[]) => void>();
  /** The drive that is open. */
  root: () => string = () => "";

  private queue: Op[] = [];
  private busy: Promise<void> | null = null;
  private failed: Op[] = [];
  private lastError = "";
  /** What the catalog has, for every mark on its way there. */
  private saved = new Map<string, Value>();

  /** Save what was just changed on `items`. `was`: what they had before. Answers
   *  whether it was saved; if not, it has been taken back on screen. */
  add(field: Mark, items: Marked[], was: Value[], run: (paths: string[]) => Promise<unknown>): Promise<boolean> {
    return this.put(field, items.map((i) => i.path), items.map((i) => i[field]), was, run);
  }

  /** The same for any kind of change: `want` and `was` go with `paths`. */
  put(field: Field, paths: string[], want: Value[], was: Value[], run: (paths: string[]) => Promise<unknown>): Promise<boolean> {
    if (!paths.length) return Promise.resolve(true);
    if (this.blocked()) {
      this.takeBack(paths.map((path, i) => ({ path, field, value: copy(was[i]) })));
      return Promise.resolve(false);
    }
    return new Promise((done) => {
      paths.forEach((p, i) => {
        const k = this.key(field, p);
        if (!this.saved.has(k)) this.saved.set(k, copy(was[i]));
      });
      const op = { field, root: this.root(), paths: [...paths], want: want.map(copy), run, done };
      this.queue.push(op);
      for (const news of this.ears) news.push(...shownOf(op));
      this.go();
    });
  }

  /** How changes of this kind are put back on screen (null: nobody shows them). */
  on(field: Field, show: ((to: Shown[]) => void) | null) {
    if (show) this.shows.set(field, show);
    else this.shows.delete(field);
  }
  private ears = new Set<Shown[]>();
  /** While a folder is read again: `news` is everything changed since, and what was
   *  still on its way. The list that comes back can be older than that. */
  hear(): { news: Shown[]; stop: () => void } {
    const news = this.queue.flatMap(shownOf);
    this.ears.add(news);
    return { news, stop: () => void this.ears.delete(news) };
  }
  private tell(all: Shown[]) {
    for (const news of this.ears) news.push(...all.map((s) => ({ ...s, value: copy(s.value) })));
    const marks = all.filter((s) => !(s.field in KINDS));
    if (marks.length) this.show(marks);
    for (const [field, show] of this.shows) {
      const mine = all.filter((s) => s.field === field);
      if (mine.length) show(mine);
    }
  }
  private takeBack(all: Shown[]) {
    this.tell(all);
    this.tookBack(all);
  }

  /** What this file will have when everything on its way is saved. Undefined:
   *  nothing is, so the catalog has the last word. */
  coming(field: Field, path: string): Value | undefined {
    for (let n = this.queue.length - 1; n >= 0; n--) {
      const o = this.queue[n];
      const at = o.field === field ? o.paths.indexOf(path) : -1;
      if (at >= 0) return copy(o.want[at]);
    }
    return undefined;
  }

  /** Everything on its way is saved, or was given up. Before another drive's
   *  catalog is opened: a save that is late must not land in that one. */
  async settled() {
    while (this.busy) await this.busy;
  }

  /** Is one of these changes lost, as far as we know? It is no longer on screen
   *  then, and the line at the bottom offers to try again. */
  lost(field: Field, paths: string[]): boolean {
    const now = this.root();
    const mine = new Set(paths);
    return this.failed.some((o) => o.field === field && o.root === now && o.paths.some((p) => mine.has(p)));
  }

  async tryAgain() {
    if (!this.trouble || this.trouble.trying) return;
    const now = this.root();
    const mine = this.failed.filter((o) => o.root === now);
    if (!mine.length) {
      this.trouble.why = `open a folder on ${driveOf(this.failed[0].root)} first`;
      return;
    }
    this.trouble.trying = true;
    this.failed = this.failed.filter((o) => o.root !== now);
    // Its drive may be back: opens the catalog again.
    await api.catalogTrouble(this.lastError).catch(() => "");
    const all = mine.map((o) => {
      for (const p of o.paths) {
        const k = this.key(o.field, p);
        if (!this.saved.has(k)) this.saved.set(k, this.before.get(k)!);
      }
      return new Promise<boolean>((done) => this.queue.push({ ...o, done }));
    });
    this.tell(mine.flatMap((o) => o.paths.map((path, i) => ({ path, field: o.field, value: copy(o.want[i]) }))));
    this.go();
    await Promise.all(all);
    if (this.trouble) this.trouble.trying = false;
    if (!this.failed.length) this.forget();
  }

  /** Leave them unsaved. */
  forget() {
    this.failed = [];
    this.before.clear();
    this.trouble = null;
  }

  /** What each mark that failed went back to. */
  private before = new Map<string, Value>();

  private key(field: Field, path: string) {
    return `${field}\n${path}`;
  }
  private count() {
    return new Set(this.failed.flatMap((o) => o.paths)).size;
  }
  private what(): Kind {
    const kinds = new Set(this.failed.map((o) => KINDS[o.field] ?? "marks"));
    return kinds.size === 1 ? [...kinds][0] : "changes";
  }

  private go() {
    if (!this.waiting) this.leaves();
    this.waiting = true;
    this.busy ??= this.work().finally(() => {
      this.busy = null;
      if (this.queue.length) this.go();
      else this.waiting = false;
    });
  }

  private async work() {
    while (this.queue.length) {
      const op = this.queue[0];
      const why = await this.save(op);
      if (why === null) {
        this.queue.shift();
        op.paths.forEach((p, i) => {
          const k = this.key(op.field, p);
          this.saved.set(k, op.want[i]);
          // A newer mark got through: the older one that failed is out of date.
          for (const f of this.failed) {
            const at = f.field === op.field && f.root === op.root ? f.paths.indexOf(p) : -1;
            if (at >= 0) (f.paths.splice(at, 1), f.want.splice(at, 1));
          }
        });
        this.failed = this.failed.filter((f) => f.paths.length);
        if (this.trouble && !this.trouble.trying) {
          if (this.failed.length) Object.assign(this.trouble, { files: this.count(), what: this.what() });
          else this.forget();
        }
        op.done(true);
        continue;
      }
      // What waits behind it would fail the same way: all of it together.
      const lost = this.queue.splice(0);
      const back = new Map<string, Shown>();
      for (const o of lost) {
        for (const path of o.paths) {
          const k = this.key(o.field, path);
          const value = this.saved.get(k)!;
          this.before.set(k, value);
          back.set(k, { path, field: o.field, value: copy(value) });
        }
      }
      this.takeBack([...back.values()]);
      this.failed.push(...lost);
      this.trouble = { what: this.what(), files: this.count(), why, trying: false };
      for (const o of lost) o.done(false);
    }
    this.saved.clear();
  }

  /** Null when saved, else why not. */
  private async save(op: Op): Promise<string | null> {
    const t0 = Date.now();
    for (let n = 0; ; n++) {
      try {
        await op.run(op.paths);
        return null;
      } catch (e) {
        this.lastError = String(e);
        // Opens the catalog again as well, if its drive is back.
        const why = await api.catalogTrouble(String(e)).catch(() => String(e));
        const pause = PAUSES[n];
        if (pause === undefined || Date.now() - t0 + pause > QUIET_MS) return why;
        await wait(pause);
      }
    }
  }
}

/** "drive E:" of "E:\", the name of a Mac's volume, else "that drive". */
function driveOf(root: string): string {
  const win = /^([A-Za-z]):/.exec(root);
  return win ? `drive ${win[1].toUpperCase()}:` : (/^\/Volumes\/([^/]+)/.exec(root)?.[1] ?? "that drive");
}

export const saves = new Saves();
