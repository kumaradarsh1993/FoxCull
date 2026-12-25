// Where the files being viewed came from: their camera, and whether they are
// copies out of Google Photos. One store, so the filters, the groups, the
// badges and the info panel all say the same thing.
//
// Nothing here delays opening a folder. What the drive's catalog remembers
// arrives just after the grid; the rest is read from the files' headers a few
// hundred at a time, and at once when the camera filter is asked for.
import { api } from "$lib/api";
import { cameraName, NO_CAMERA } from "$lib/camera-names";
import {
  googleFolder,
  hasOriginal,
  matchCopies,
  reasonText,
  type CopyMatch,
  type GoogleSign,
  type ShotInfo,
} from "$lib/google-copies";
import { settings } from "$lib/settings.svelte";
import type { MediaItem } from "$lib/types";

/** "safe" = Google copies whose original is among the open files. */
export type GoogleFilter = "all" | "only" | "hide" | "safe";

/** What the info panel says about one file. */
export interface OriginInfo {
  lines: string[];
  /** The other file to jump to, and what the button is called. */
  other: { path: string; label: string } | null;
}

const READ_AT_ONCE = 240;
/** The first pictures get the disk to themselves for this long. */
const HEAD_START_MS = 1500;
/** Re-sorting a big folder for every few hundred cameras would make it jump. */
const PUBLISH_MS = 900;

const parentOf = (p: string) => p.slice(0, Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\")));
const folderAndName = (p: string) => p.split(/[\\/]/).slice(-2).join("/");
/** Counted the way the panel's own size line does (1 MB = 1024 KB). */
const mb = (n: number) =>
  n >= 2 ** 30 ? `${(n / 2 ** 30).toFixed(2)} GB` : n >= 2 ** 20 ? `${(n / 2 ** 20).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;

class Origins {
  /** The open files, as they were listed (not the page's reactive copies). */
  private files = $state.raw<MediaItem[]>([]);
  /** Camera and time of every file read so far. */
  shots = $state.raw<ReadonlyMap<string, ShotInfo>>(new Map());
  /** Files with a note from Google's Takeout beside them. */
  private noted = $state.raw<ReadonlySet<string>>(new Set());
  /** While cameras are still being read. */
  reading = $state.raw<{ done: number; total: number } | null>(null);

  /** Filters. Cameras by the name shown; empty = every camera. */
  cameras = $state.raw<ReadonlySet<string>>(new Set());
  google = $state<GoogleFilter>("all");

  private gen = 0;
  private hurry: (() => void) | null = null;

  // ── cameras ───────────────────────────────────────────────────────────────

  /** Tags → the name shown, each worked out once. */
  private named = $derived.by(() => {
    const own = { ...settings.s.cameraNames };
    const memo = new Map<string, string>();
    return (s: ShotInfo): string => {
      const code = `${s.make}|${s.model}`;
      let n = memo.get(code);
      if (n === undefined) {
        const base = cameraName(s.make, s.model);
        n = (base && own[base]) || base || NO_CAMERA;
        memo.set(code, n);
      }
      return n;
    };
  });

  /** The camera's name; "Not recorded" when the file doesn't say, "" while it
   *  hasn't been read yet. */
  camera(path: string): string {
    const s = this.shots.get(path);
    return s ? this.named(s) : "";
  }

  /** Every camera among the open files, most used first; "Not recorded" last. */
  list = $derived.by(() => {
    const n = new Map<string, number>();
    for (const f of this.files) {
      const c = this.camera(f.path);
      if (c) n.set(c, (n.get(c) ?? 0) + 1);
    }
    // A camera filtered on stays listed, or it couldn't be switched off here.
    for (const c of this.cameras) if (!n.has(c)) n.set(c, 0);
    return [...n]
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => Number(a.name === NO_CAMERA) - Number(b.name === NO_CAMERA) || b.count - a.count || a.name.localeCompare(b.name));
  });

  toggleCamera(name: string) {
    const next = new Set(this.cameras);
    if (!next.delete(name)) next.add(name);
    this.cameras = next;
  }

  /** The names files give themselves behind a name shown (two after merging). */
  private basesOf(shown: string): string[] {
    const own = settings.s.cameraNames;
    const out = new Set<string>();
    for (const s of this.shots.values()) if (this.named(s) === shown) out.add(cameraName(s.make, s.model));
    for (const [base, name] of Object.entries(own)) if (name === shown) out.add(base);
    out.delete("");
    return [...out];
  }

  /** Its own name, when he has given it another ("Galaxy S23"). */
  ownName(shown: string): string {
    return this.basesOf(shown).filter((b) => b !== shown).join(", ");
  }

  async rename(shown: string, to: string) {
    const names = { ...settings.s.cameraNames };
    for (const base of this.basesOf(shown)) {
      if (!to || to === base) delete names[base];
      else names[base] = to;
    }
    const after = new Set([...this.cameras].map((c) => (c === shown ? to || this.basesOf(shown)[0] || c : c)));
    await settings.set({ cameraNames: names });
    this.cameras = after;
  }

  // ── Google copies ─────────────────────────────────────────────────────────

  private folderSign = new Map<string, string>();
  private folderOf(path: string): string {
    const dir = parentOf(path);
    let folder = this.folderSign.get(dir);
    if (folder === undefined) this.folderSign.set(dir, (folder = googleFolder(path)));
    return folder;
  }
  sign(path: string): GoogleSign | null {
    const folder = this.folderOf(path);
    if (folder) return { folder };
    return this.noted.has(path) ? { note: true } : null;
  }

  googleCount = $derived.by(() => this.files.reduce((n, f) => n + (this.sign(f.path) ? 1 : 0), 0));

  /** Only worked out while something shows it: about 50 ms for 20,000 files. */
  private matches = $derived.by(() =>
    matchCopies(
      this.files.filter((f) => !f.missing),
      (f) => !!this.sign(f.path),
      (f) => this.shots.get(f.path),
      (s) => cameraName(s.make, s.model),
    ),
  );
  safeCount = $derived.by(() => {
    let n = 0;
    for (const m of this.matches.values()) if (hasOriginal(m)) n++;
    return n;
  });
  /** Original → its Google copy, to go back and forth between the two. */
  private copyOf = $derived.by(() => {
    const out = new Map<string, string>();
    for (const [copy, m] of this.matches) if (m.state === "original" && !out.has(m.original.file.path)) out.set(m.original.file.path, copy);
    return out;
  });

  /** The camera, and what is known about the original, in words. */
  info(it: MediaItem): OriginInfo {
    const lines: string[] = [];
    const cam = this.camera(it.path);
    if (cam) lines.push(cam === NO_CAMERA ? "Camera not recorded" : cam);
    const sign = this.sign(it.path);
    if (!sign) {
      const copy = this.googleCount ? this.copyOf.get(it.path) : undefined;
      if (copy) lines.push(`Google Photos has a copy, open here too: ${folderAndName(copy)}`);
      return { lines, other: copy ? { path: copy, label: "Show the Google copy" } : null };
    }
    lines.push(`Google Photos copy, usually compressed (${"folder" in sign ? `it's in “${sign.folder}”` : "Takeout's note is beside it"})`);
    const m = this.matches.get(it.path) as CopyMatch<MediaItem> | undefined;
    if (!m || m.state === "none") {
      lines.push(this.reading ? "Looking for the original…" : "No original among the open files");
      return { lines, other: null };
    }
    if (m.state === "original") {
      const { file, reason, smaller } = m.original;
      const sizes = `${mb(file.size)}, this copy ${mb(it.size)}`;
      lines.push(
        smaller
          ? `Also here, but smaller: ${folderAndName(file.path)} (${sizes}). This copy may be the better one`
          : `The original is here: ${folderAndName(file.path)} (${sizes})`,
        `Evidence: ${reasonText(reason)}`,
      );
      return { lines, other: { path: file.path, label: smaller ? "Show the other one" : "Show the original" } };
    }
    lines.push(
      m.state === "edited"
        ? `Another version of this shot is here: ${folderAndName(m.file.path)}. One of the two is edited`
        : m.state === "same-second"
          ? `Taken in the same second: ${folderAndName(m.file.path)}. It may be the next shot of a burst`
          : `Same name here: ${folderAndName(m.file.path)}. Nothing in the files shows it's the same shot`,
    );
    return { lines, other: { path: m.file.path, label: "Show the other one" } };
  }

  // ── filters ───────────────────────────────────────────────────────────────

  active = $derived((this.cameras.size ? 1 : 0) + (this.google !== "all" ? 1 : 0));

  /** The files that pass, or the same array when nothing is filtered. */
  apply<T extends MediaItem>(items: T[]): T[] {
    let out = items;
    if (this.cameras.size) out = out.filter((i) => this.cameras.has(this.camera(i.path)));
    if (this.google === "only") out = out.filter((i) => this.sign(i.path));
    else if (this.google === "hide") out = out.filter((i) => !this.sign(i.path));
    else if (this.google === "safe") out = out.filter((i) => hasOriginal(this.matches.get(i.path)));
    return out;
  }

  chips(): { key: string; label: string; clear: () => void }[] {
    const out = [];
    if (this.cameras.size) {
      const names = [...this.cameras];
      out.push({ key: "camera", label: names.length > 2 ? `${names.length} cameras` : names.join(", "), clear: () => (this.cameras = new Set()) });
    }
    if (this.google !== "all") {
      const label = { only: "Google copies", hide: "No Google copies", safe: "Google copies with their original here" }[this.google];
      out.push({ key: "google", label, clear: () => (this.google = "all") });
    }
    return out;
  }

  clear() {
    this.cameras = new Set();
    this.google = "all";
  }

  // ── reading ───────────────────────────────────────────────────────────────

  /** The camera filter was opened: read the rest now. */
  now() {
    this.hurry?.();
  }

  /** A folder was opened or read again. `dir` holds every file in `files`. */
  async open(dir: string, files: MediaItem[], same: boolean) {
    const gen = ++this.gen;
    const stale = () => gen !== this.gen;
    this.files = files;
    if (!same) {
      this.shots = new Map();
      this.noted = new Set();
      this.folderSign.clear();
    }
    this.reading = null;
    const all = files.filter((f) => !f.missing && !this.shots.has(f.path));
    const ask = (list: MediaItem[], cachedOnly: boolean) =>
      api.mediaCameras(dir, list.map(({ path, mtime, size }) => ({ path, mtime, size })), cachedOnly);
    const known = new Map(this.shots);
    const add = (rows: Awaited<ReturnType<typeof ask>>) => {
      for (const { path, ...s } of rows) known.set(path, s);
    };
    try {
      await new Promise((r) => setTimeout(r, 60)); // the grid first
      if (stale()) return;
      // Every file whose folder doesn't already say it, the noted ones too: a
      // folder read again may have lost its notes.
      const elsewhere = files.filter((f) => !f.missing && !this.folderOf(f.path)).map((f) => f.path);
      void api.googleSidecars(elsewhere).then(
        (paths) => !stale() && (paths.length || this.noted.size) && (this.noted = new Set(paths)),
        () => {},
      );
      if (!all.length) return;
      add(await ask(all, true));
      if (stale()) return;
      this.shots = new Map(known);
      const rest = all.filter((f) => !known.has(f.path));
      if (!rest.length) return;

      this.reading = { done: 0, total: rest.length };
      if (!this.active && settings.s.groupBy !== "camera" && settings.s.subgroupBy !== "camera" && settings.s.sortBy !== "camera") {
        await new Promise<void>((r) => {
          this.hurry = r;
          setTimeout(r, HEAD_START_MS);
        });
        this.hurry = null;
      }
      let published = performance.now();
      for (let k = 0; k < rest.length && !stale(); k += READ_AT_ONCE) {
        add(await ask(rest.slice(k, k + READ_AT_ONCE), false));
        if (stale()) return;
        const last = k + READ_AT_ONCE >= rest.length;
        if (last || performance.now() - published > PUBLISH_MS) {
          this.shots = new Map(known);
          this.reading = last ? null : { done: k + READ_AT_ONCE, total: rest.length };
          published = performance.now();
        }
      }
    } catch (e) {
      console.error("cameras", e); // the next open asks again
    } finally {
      if (!stale()) this.reading = null;
    }
  }
}

export const origins = new Origins();
