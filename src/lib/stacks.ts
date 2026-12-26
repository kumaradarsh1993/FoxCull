// Stacks: files that are one photo to the person culling. A RAW and its JPEG, a
// motion photo and its clip, an original with its crops and exports, the frames
// of a burst.
//
// Pure: names, times and cameras in, stacks out. What is folded, and what is on
// screen, is `stack-view.svelte.ts`. scripts/check-stacks.mjs runs the cases.
import type { ShotInfo } from "$lib/google-copies";

export type StackKind = "RAW+JPEG" | "Motion" | "Burst" | "Subclip" | "Edits";
export type StackRole = "raw" | "jpeg" | "photo" | "motion" | "subclip" | "edit";

export interface StackFile {
  readonly path: string;
  readonly name: string;
  readonly kind: string;
  readonly ext: string;
  /** A clip exported from this video, wherever it lies. */
  readonly clip_of?: string;
}

export interface StackEntry {
  path: string;
  kind: string;
  role: StackRole;
  /** The files of one shot share a number; in a burst every frame has its own. */
  shot: number;
}

export interface Stack {
  id: string;
  kinds: StackKind[];
  /** Best cover first; a burst's in the order they were taken. */
  entries: StackEntry[];
  /** Only edits and exports: the original isn't here. */
  orphaned: boolean;
}

// ── names: files of one shot ────────────────────────────────────────────────

type Relation = "original" | "subclip" | "edit" | "burst";

interface Named {
  file: StackFile;
  order: number;
  dir: string;
  stem: string;
  /** The name without what an edit or export added to it. */
  root: string;
  relation: Relation;
}

/** Files that belong to one shot, as far as their names say. Mostly one file. */
export interface Unit {
  dir: string;
  root: string;
  files: Named[];
  /** Taken out of its stack for good: it joins nothing. */
  apart?: boolean;
}

const SUBCLIP = /(?:[_\-. ]sub(?:clip)?[_\-. ]?0*\d+)$/i;
// FoxCull's own export names, and the usual ones of others.
const EDIT = /(?:[_\-. ](?:cut|reel|crop|cropped|square|sq|wide|landscape|mobile|edit|edited|final|export|ig|trim)(?:[_\-. ]?0*\d+)?)$/i;
/** Made of two clips, a mix belongs to neither. */
const MIX = /[_\-. ]mix[_\-. ]?\d*$/i;
const BURST = /^(.+?)(?:[_\-. ](?:burst|bursts|burstshot)[_\-. ]?0*\d+)$/i;

function named(file: StackFile, order: number): Named {
  const cut = Math.max(file.path.lastIndexOf("/"), file.path.lastIndexOf("\\"));
  const stem = file.name.replace(/\.[^.]+$/, "");
  let root = stem;
  let relation: Relation = "original";
  for (let guard = 0; guard < 3; guard++) {
    const before = root;
    if (SUBCLIP.test(root)) {
      root = root.replace(SUBCLIP, "");
      relation = "subclip";
    }
    if (EDIT.test(root)) {
      root = root.replace(EDIT, "");
      if (relation !== "subclip") relation = "edit";
    }
    const burst = root.match(BURST);
    if (burst) {
      root = burst[1];
      if (relation === "original") relation = "burst";
    }
    if (root === before) break;
  }
  return { file, order, dir: file.path.slice(0, Math.max(0, cut)).toLowerCase(), stem: stem.toLowerCase(), root: root.toLowerCase(), relation };
}

const isSep = (c: string) => c === "_" || c === "-" || c === "." || c === " ";
const still = (kind: string) => kind === "image" || kind === "raw";

/** Group files by name. `apart` = files taken out of their stack for good. */
export function unitsOf(files: readonly StackFile[], apart: ReadonlySet<string>): Unit[] {
  const units = new Map<string, Unit>();
  const alone: Unit[] = [];
  const listed = new Set(files.filter((f) => !f.clip_of).map((f) => f.path));
  const clips: Named[] = [];
  files.forEach((file, order) => {
    const n = named(file, order);
    if (file.clip_of && listed.has(file.clip_of) && !apart.has(file.path) && !apart.has(file.clip_of)) {
      clips.push({ ...n, relation: "subclip" });
      return;
    }
    if (apart.has(file.path)) {
      alone.push({ dir: n.dir, root: n.stem, files: [n], apart: true });
      return;
    }
    const key = `${n.dir}\0${n.root}`;
    const u = units.get(key);
    if (u) u.files.push(n);
    else units.set(key, { dir: n.dir, root: n.root, files: [n] });
  });
  // `DJI_0679_IG_reel_nv.mp4` belongs to `DJI_0679.MP4`: a name that starts with
  // another file's whole name and a separator. Longest first, looked up rather
  // than compared with every other name.
  for (const [key, u] of [...units]) {
    if (u.files.length > 1 || MIX.test(u.root)) continue;
    const own = u.root;
    for (let k = own.length - 1; k >= 4; k--) {
      if (!isSep(own[k])) continue;
      const home = units.get(`${u.dir}\0${own.slice(0, k)}`);
      if (!home || home === u) continue;
      const n = u.files[0];
      if (n.relation !== "subclip") n.relation = "edit";
      home.files.push(n);
      units.delete(key);
      break;
    }
  }
  const all = [...units.values()].flatMap(noAlbums);
  // Exported clips are with their video, whatever they are called and wherever
  // they lie.
  if (clips.length) {
    const home = new Map(all.flatMap((u) => u.files.map((n): [string, Unit] => [n.file.path, u])));
    for (const c of clips) home.get(c.file.clip_of!)?.files.push(c);
  }
  return [...all, ...alone];
}

/** Edits of one photo that differ only in their number, at most. */
const NUMBERED_MAX = 8;
/** "Wedding-Export-1" to "Wedding-Export-300" are three hundred photos, not one:
 *  other programs number an album like that, and rejecting it as a stack would
 *  reject all of it. Names that differ only in a number are versions of one photo
 *  when that photo is there too, and when they are few. */
function noAlbums(u: Unit): Unit[] {
  if (u.files.length < 2) return [u];
  const home = u.files.some((n) => n.relation === "original");
  const rows = new Map<string, Set<string>>();
  for (const n of u.files) {
    // (Parts cut from a video that is there are its parts, however many.)
    if (n.relation !== "edit" && (home || n.relation !== "subclip")) continue;
    const plain = n.stem.replace(/[_\-. (]*\d+\)?/g, "");
    rows.set(plain, (rows.get(plain) ?? new Set()).add(n.stem));
  }
  const own = new Map<string, Unit>();
  for (const names of rows.values()) if (names.size > (home ? NUMBERED_MAX : 1)) for (const s of names) own.set(s, { dir: u.dir, root: s, files: [] });
  if (!own.size) return [u];
  const rest = u.files.filter((n) => {
    own.get(n.stem)?.files.push({ ...n, root: n.stem, relation: "original" });
    return !own.has(n.stem);
  });
  return [...(rest.length ? [{ ...u, files: rest }] : []), ...own.values()];
}

// ── times: bursts, and RAW and JPEG in folders of their own ─────────────────

/** Frames of a burst follow each other faster than this. Measured on some 10,000
 *  phone and DSLR photos: held-down bursts are 50 to 500 ms apart, and at one
 *  second single shots begin (one press after another). */
export const BURST_GAP_MS = 1000;
/** Two quick presses are two photos. */
const BURST_MIN = 3;
/** Longer series are only a burst when they are really fast; otherwise it's a
 *  time-lapse, or somebody pressing away at a party. */
const SLOW_MAX = 12;
const FAST_GAP_MS = 300;
/** Phones stop a held-down burst at 100. */
const BURST_MAX = 120;

const timeOf = (s: ShotInfo | undefined) => (s?.taken == null ? null : s.taken * 1000 + (s.taken_ms ?? 0));

/** Is a run of times (ascending, ms) a burst? */
export function isBurst(times: readonly number[], exact: boolean): boolean {
  const n = new Set(times).size;
  if (times.length < BURST_MIN || times.length > BURST_MAX) return false;
  const span = times[times.length - 1] - times[0];
  // Clocks without milliseconds: several frames must share a second.
  if (!exact) return times.length >= 2 * (span / 1000 + 1) + (span ? 0 : 1);
  if (n < BURST_MIN) return false; // copies of one shot, not frames
  if (n <= SLOW_MAX) return true;
  const gaps = times.slice(1).map((t, i) => t - times[i]).sort((a, b) => a - b);
  return gaps[gaps.length >> 1] <= FAST_GAP_MS;
}

const original = (u: Unit) => u.files.find((n) => n.relation === "original" && still(n.file.kind)) ?? u.files.find((n) => still(n.file.kind));

/** A RAW in `Trip/RAW` and its JPEG in `Trip`, or the other way round: the same
 *  name and the same second. (The name alone isn't enough: cameras count to 9999
 *  and start again.) */
function joinFolders(units: Unit[], shots: ReadonlyMap<string, ShotInfo>): Unit[] {
  const only = (u: Unit, kind: string) => !u.apart && u.files.every((n) => n.file.kind === kind);
  const raws = units.filter((u) => only(u, "raw"));
  if (!raws.length) return units;
  const jpegs = new Map<string, Unit>();
  for (const u of units) if (only(u, "image")) jpegs.set(`${u.dir}\0${u.root}`, u);
  const up = (dir: string) => dir.slice(0, Math.max(0, dir.lastIndexOf("/"), dir.lastIndexOf("\\")));
  // JPEG folders under each parent, for RAWs that lie above them.
  const under = new Map<string, Set<string>>();
  for (const u of jpegs.values()) {
    const p = up(u.dir);
    const s = under.get(p);
    if (s) s.add(u.dir);
    else under.set(p, new Set([u.dir]));
  }
  const gone = new Set<Unit>();
  for (const raw of raws) {
    const at = timeOf(shots.get(raw.files[0].file.path));
    if (at == null) continue;
    for (const dir of [up(raw.dir), ...(under.get(raw.dir) ?? [])]) {
      const j = jpegs.get(`${dir}\0${raw.root}`);
      if (!j || gone.has(j)) continue;
      const t = timeOf(shots.get(j.files[0].file.path));
      if (t == null || Math.abs(t - at) >= 1000) continue;
      raw.files = [...raw.files, ...j.files];
      gone.add(j);
    }
  }
  return gone.size ? units.filter((u) => !gone.has(u)) : units;
}

/** Names that count up inside one second (`20230101_120000_001`): how a burst is
 *  known before the times of its files have been read. */
function countedName(n: Named): { key: string; n: number } | null {
  if (n.relation !== "original" || !still(n.file.kind)) return null;
  const m = n.stem.match(/^((?:[a-z]+[_\-. ]?)?\d{8}[_\-. ]\d{6}[_\-. ])(\d{2,4})$/);
  return m ? { key: `${n.dir}\0${m[1]}`, n: Number(m[2]) } : null;
}

/** Frames in the order they were taken: by their numbers if those count up one by
 *  one. A Nikon D5200 stamps a whole burst with one second and lets the
 *  milliseconds run on, so by time its third frame came first. */
function inOrder(run: Unit[]): Unit[] {
  const at = run.map((u) => ({ u, m: original(u)!.stem.match(/^(.*?)(\d+)$/) }));
  const n = at.map((x) => Number(x.m?.[2]));
  if (at.some((x) => !x.m || x.m[1] !== at[0].m![1]) || new Set(n).size < n.length || Math.max(...n) - Math.min(...n) !== n.length - 1) return run;
  return at.sort((a, b) => Number(a.m![2]) - Number(b.m![2])).map((x) => x.u);
}

/** Every stack among the files. `shots`: camera and time of those read so far. */
export function findStacks(named: readonly Unit[], shots: ReadonlyMap<string, ShotInfo>): Stack[] {
  const units = joinFolders(named.map((u) => ({ ...u })), shots);
  const out: Stack[] = [];
  const used = new Set<Unit>();

  const burst = (run: Unit[]) => {
    for (const u of run) used.add(u);
    const entries = inOrder(run).flatMap((u, shot) => entriesOf(u, shot));
    const kinds: StackKind[] = ["Burst"];
    if (run.some((u) => pairOf(u))) kinds.push("RAW+JPEG");
    out.push({ id: `burst:${entries[0].path}`, kinds, entries, orphaned: false });
  };

  // By time: same folder, same camera.
  const rolls = new Map<string, { u: Unit; t: number }[]>();
  const exact = new Map<string, boolean>();
  const counted = new Map<string, { u: Unit; n: number }[]>();
  for (const u of units) {
    const o = u.apart ? undefined : original(u);
    if (!o) continue;
    const s = shots.get(o.file.path);
    const t = timeOf(s);
    if (s && t != null) {
      const key = `${u.dir}\0${s.make}\0${s.model}\0${s.taken_ms != null}`;
      exact.set(key, s.taken_ms != null);
      const roll = rolls.get(key);
      if (roll) roll.push({ u, t });
      else rolls.set(key, [{ u, t }]);
    } else if (!s) {
      const c = countedName(o);
      if (!c) continue;
      const list = counted.get(c.key);
      if (list) list.push({ u, n: c.n });
      else counted.set(c.key, [{ u, n: c.n }]);
    }
  }
  for (const [key, roll] of rolls) {
    if (roll.length < BURST_MIN) continue;
    const ms = exact.get(key)!;
    roll.sort((a, b) => a.t - b.t || a.u.files[0].order - b.u.files[0].order);
    // `<` with milliseconds: a camera set to one photo a second isn't a burst.
    const near = (gap: number) => (ms ? gap < BURST_GAP_MS : gap <= 1000);
    for (let from = 0, i = 1; i <= roll.length; i++) {
      if (i < roll.length && near(roll[i].t - roll[i - 1].t)) continue;
      const run = roll.slice(from, i);
      if (isBurst(run.map((r) => r.t), ms)) burst(run.map((r) => r.u));
      from = i;
    }
  }
  for (const list of counted.values()) {
    list.sort((a, b) => a.n - b.n);
    for (let from = 0, i = 1; i <= list.length; i++) {
      if (i < list.length && list[i].n === list[i - 1].n + 1) continue;
      if (i - from >= BURST_MIN && i - from <= BURST_MAX) burst(list.slice(from, i).map((r) => r.u));
      from = i;
    }
  }

  // What is left: one shot with more than one file.
  for (const u of units) {
    if (used.has(u) || u.files.length < 2) continue;
    const kinds: StackKind[] = [];
    if (pairOf(u)) kinds.push("RAW+JPEG");
    if (u.files.some((n) => still(n.file.kind)) && u.files.some((n) => n.file.kind === "video")) kinds.push("Motion");
    if (u.files.some((n) => n.relation === "burst")) kinds.push("Burst");
    if (u.files.some((n) => n.relation === "subclip")) kinds.push("Subclip");
    if (u.files.some((n) => n.relation === "edit")) kinds.push("Edits");
    if (!kinds.length && new Set(u.files.map((n) => n.file.ext.toLowerCase())).size < 2) continue;
    out.push({
      id: `shot:${u.dir}\0${u.root}`,
      kinds,
      entries: entriesOf(u, 0, kinds.includes("Burst")),
      orphaned: !u.files.some((n) => n.relation === "original"),
    });
  }
  return out;
}

const pairOf = (u: Unit) => u.files.some((n) => n.file.kind === "raw") && u.files.some((n) => n.file.kind === "image");

/** The files of one shot, best cover first. `frames`: named `…_BURST001`, so
 *  each is a shot of its own. */
function entriesOf(u: Unit, shot: number, frames = false): StackEntry[] {
  const pair = pairOf(u);
  const role = (n: Named): StackRole =>
    n.relation === "subclip"
      ? "subclip"
      : n.relation === "edit"
        ? "edit"
        : n.file.kind === "raw"
          ? "raw"
          : n.file.kind === "video"
            ? u.files.some((o) => still(o.file.kind) && o.relation === "original")
              ? "motion"
              : "photo"
            : pair
              ? "jpeg"
              : "photo";
  const rank: Record<StackRole, number> = { raw: 0, photo: 1, jpeg: 2, motion: 3, edit: 4, subclip: 5 };
  return u.files
    .map((n) => ({ n, role: role(n) }))
    .sort((a, b) => rank[a.role] - rank[b.role] || a.n.order - b.n.order)
    .map(({ n, role }, i) => ({ path: n.file.path, kind: n.file.kind, role, shot: shot + (frames ? i : 0) }));
}

// ── a stack as it is shown ──────────────────────────────────────────────────

/** The marks a stack looks at. */
export interface Marked {
  readonly path: string;
  readonly kind: string;
  readonly flag: string | null;
  readonly rating: number;
  readonly clip_of?: string;
}

/** Without the clips that were made of a video that is among them: they are
 *  files of their own, the good seconds, and no action on the video or on its
 *  folded stack may take them along. (Rejecting a video rejected its clips once,
 *  and "Also 1 rejected video" would have deleted all of them.) */
export const ownFiles = <T extends { readonly path: string; readonly clip_of?: string }>(files: readonly T[]): T[] => {
  if (!files.some((f) => f.clip_of)) return [...files];
  const all = new Set(files.map((f) => f.path));
  return files.filter((f) => !f.clip_of || !all.has(f.clip_of));
};

/** Files that can stand as one stack: a clip whose video isn't among them (a
 *  filter hides it) is on its own. */
export const withVideos = <T extends { readonly path: string; readonly clip_of?: string }>(files: readonly T[]): T[] => {
  if (!files.some((f) => f.clip_of)) return [...files];
  const all = new Set(files.map((f) => f.path));
  return files.filter((f) => !f.clip_of || all.has(f.clip_of));
};

/** What a move takes: a clip that lies in another folder stays there when it is
 *  chosen together with its video. */
export const toMove = <T extends { readonly path: string; readonly clip_of?: string }>(files: readonly T[], elsewhere: (f: T) => boolean): T[] => {
  const own = new Set(ownFiles(files));
  return files.filter((f) => own.has(f) || !elsewhere(f));
};

/** The file that stands for a folded stack: one that is kept, and never a clip
 *  made of its video, because a mark on the tile is for the video. In a burst
 *  the picked one, then the one with the most stars. */
export function coverOf<T extends Marked>(files: readonly T[], burst: boolean): T {
  let best: T | null = null;
  const score = (f: T) => (f.flag === "reject" ? -100 : 0) + (f.flag === "pick" ? 10 : 0) + (burst ? f.rating : 0);
  for (const f of ownFiles(files)) if (!best || score(f) > score(best)) best = f;
  return best!;
}

/** What a folded stack hides about its rejects: "RAW rejected", "7 of 8
 *  rejected"; null when all or none are. */
export function partlyRejected(all: readonly Marked[]): { short: string; long: string } | null {
  const files = ownFiles(all);
  const out = files.filter((f) => f.flag === "reject");
  if (!out.length || out.length === files.length) return null;
  const only = (kind: string) => files.filter((f) => f.kind === kind).length === out.length && out.every((f) => f.kind === kind);
  if (only("raw")) return { short: "RAW", long: "The RAW is rejected, the rest is kept" };
  if (only("image") && files.some((f) => f.kind === "raw")) return { short: "JPEG", long: "The JPEG is rejected, the RAW is kept" };
  return { short: `${out.length}`, long: `${out.length} of the ${files.length} files in this stack are rejected` };
}

/** THE rule for every action (marks, tags, events, moving, deleting, exporting,
 *  Edit, copying): a folded stack is one thing, so all its own files are meant,
 *  not the clips made of them; open, each file is on its own. */
export function expandTargets<T extends { readonly path: string; readonly clip_of?: string }>(
  chosen: readonly T[],
  stackOf: (path: string) => { folded: boolean; items: readonly T[] } | undefined,
): T[] {
  const out: T[] = [];
  const seen = new Set<string>();
  for (const it of chosen) {
    const s = stackOf(it.path);
    for (const x of s?.folded ? ownFiles(s.items) : [it]) {
      if (seen.has(x.path)) continue;
      seen.add(x.path);
      out.push(x);
    }
  }
  return out;
}

/** What an export leaves out of a folded stack: a RAW and its JPEG are one photo,
 *  so it is saved once. From the RAW, unless the RAW is rejected and the JPEG kept.
 *  `files`: those that are exported. One whose other half isn't among them (a
 *  filter hides it) stays. */
export function twins(stack: Stack, files: readonly Marked[]): string[] {
  const flag = new Map(files.map((f) => [f.path, f.flag]));
  const here = stack.entries.filter((e) => flag.has(e.path));
  const out: string[] = [];
  for (const raw of here.filter((e) => e.role === "raw")) {
    const jpegs = here.filter((e) => e.role === "jpeg" && e.shot === raw.shot);
    const kept = jpegs.some((e) => flag.get(e.path) !== "reject");
    if (flag.get(raw.path) === "reject" && kept) out.push(raw.path);
    else out.push(...jpegs.map((e) => e.path));
  }
  return out;
}

/** "Keep this one, reject the rest": the files of `stack` to reject. In a burst
 *  a frame is kept whole, its RAW with its JPEG. */
export function theRest(stack: Stack, keep: string): string[] {
  const me = stack.entries.find((e) => e.path === keep);
  if (!me) return [];
  const frames = new Set(stack.entries.map((e) => e.shot)).size > 1;
  return stack.entries.filter((e) => (frames ? e.shot !== me.shot : e !== me)).map((e) => e.path);
}
